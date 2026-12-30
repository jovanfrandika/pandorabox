//! Which part of the photo is shown, and how it lies: geometry.js of the app.
//! A point (0..1) of the picture goes through one map to a point of the photo.
use aureliano_colour::{decode, encode, sin_cos};
use rayon::prelude::*;
use serde_json::Value;

/// Perspective at 100; two of them must stay below 1.
const LEAN: f64 = 0.4;
/// How far the corners move at 100.
const BEND: f64 = 0.2;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

#[derive(Debug, Clone, PartialEq)]
enum Way {
    /// Every pixel of the picture is one of the photo: where the first one is, and
    /// the steps to the next one across and down. Nothing is lost.
    Exact { first: [isize; 2], across: [isize; 2], down: [isize; 2] },
    /// (origin + ax u + ay v) / (w0 + w1 u + w2 v)
    Map {
        origin: [f64; 2],
        ax: [f64; 2],
        ay: [f64; 2],
        w: [f64; 3],
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// Pixels, before it is made smaller.
    pub w: usize,
    pub h: usize,
    /// And after.
    pub out: (usize, usize),
    way: Way,
    bend: Bend,
    pub(crate) lens: Lens,
}

/// What the lens did besides bending: 0 when nothing is taken out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Lens {
    pub corners: f32,
    pub purple: f32,
    pub green: f32,
}

/// Straight lines that the lens bent, made straight again.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Bend {
    by: f64,
    /// The photo in a measure that has its corners at distance 1 from the middle.
    side: [f64; 2],
}

impl Bend {
    fn away(&self, [x, y]: [f64; 2]) -> f64 {
        let (x, y) = ((x - 0.5) * self.side[0], (y - 0.5) * self.side[1]);
        x * x + y * y
    }
    /// Moves a place along the line through the middle.
    fn at(&self, p: [f64; 2]) -> [f64; 2] {
        if self.by == 0.0 {
            return p;
        }
        // Past the corners it stops growing, so the picture never folds over itself.
        let k = 1.0 + self.by * self.away(p).min(1.0);
        p.map(|v| 0.5 + (v - 0.5) * k)
    }
}

/// How the photo lies, without the crop.
struct Lie {
    turn: u8,
    flip: [bool; 2],
    sin: f64,
    cos: f64,
    up: f64,
    right: f64,
    /// Width by height, once turned.
    ratio: f64,
    bend: Bend,
}

impl Lie {
    fn source(&self, u: f64, v: f64) -> [f64; 3] {
        let (x, y) = ((u - 0.5) * self.ratio, v - 0.5);
        let (u, v) = if self.sin == 0.0 {
            (u, v)
        } else {
            ((self.cos * x + self.sin * y) / self.ratio + 0.5, self.cos * y - self.sin * x + 0.5)
        };
        let (mut a, mut b) = (if self.flip[0] { 1.0 - u } else { u }, if self.flip[1] { 1.0 - v } else { v });
        for _ in 0..self.turn {
            (a, b) = (b, 1.0 - a);
        }
        let long = self.ratio.max(1.0);
        let w = 1.0 - self.up * (v - 0.5) * 2.0 / long + self.right * (u - 0.5) * 2.0 * self.ratio / long;
        [a + (w - 1.0) / 2.0, b + (w - 1.0) / 2.0, w]
    }
    /// Whether the photo covers all of a crop.
    fn covers(&self, c: Rect) -> bool {
        const E: f64 = 1e-6;
        let inside = |v: f64| (-E..=1.0 + E).contains(&v);
        [c.x, c.y, c.x + c.w, c.y + c.h].into_iter().all(inside)
            // Straight edges are inside when their ends are; bent ones need a closer look.
            && (0..=if self.bend.by == 0.0 { 1 } else { 16 }).all(|i| {
                let t = if self.bend.by == 0.0 { f64::from(i) } else { f64::from(i) / 16.0 };
                [(t, 0.0), (t, 1.0), (0.0, t), (1.0, t)].iter().all(|(i, j)| {
                    let [a, b, w] = self.source(c.x + i * c.w, c.y + j * c.h);
                    self.bend.at([a / w, b / w]).into_iter().all(inside)
                })
            })
    }
    /// The crop, shrunk around its centre until it is covered.
    fn fit(&self, c: Rect) -> Rect {
        let about = |x: f64, y: f64, t: f64| Rect {
            x: x - c.w * t / 2.0,
            y: y - c.h * t / 2.0,
            w: c.w * t,
            h: c.h * t,
        };
        if self.covers(c) {
            return c;
        }
        // A centre outside the photo cannot work: use the middle of the photo.
        let (x, y) = Some((c.x + c.w / 2.0, c.y + c.h / 2.0))
            .filter(|(x, y)| self.covers(about(*x, *y, 0.05)))
            .unwrap_or((0.5, 0.5));
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..30 {
            let t = (lo + hi) / 2.0;
            if self.covers(about(x, y, t)) {
                lo = t;
            } else {
                hi = t;
            }
        }
        about(x, y, lo)
    }
}

impl Frame {
    pub fn whole(w: usize, h: usize) -> Frame {
        Frame::read(&Value::Null, w, h)
    }

    /// geometry: as in a finished look. w and h: of the photo.
    pub fn read(g: &Value, w: usize, h: usize) -> Frame {
        let num = |k: &str, most: f64| g[k].as_f64().filter(|v| v.is_finite()).unwrap_or(0.0).clamp(-most, most);
        let turn = (num("turn", 360.0) / 90.0).round().rem_euclid(4.0) as u8;
        let (tw, th) = if turn % 2 == 1 { (h, w) } else { (w, h) };
        let (sin, cos) = sin_cos(num("straighten", 45.0).to_radians());
        let long = |v: usize| 2.0 * v as f64 / ((w * w + h * h) as f64).sqrt();
        let bend = Bend {
            by: -BEND * num("lensDistortion", 100.0) / 100.0,
            side: [long(w), long(h)],
        };
        let lie = Lie {
            bend,
            turn,
            flip: [g["flipHorizontal"] == true, g["flipVertical"] == true],
            sin,
            cos,
            up: LEAN * num("perspectiveVertical", 100.0) / 100.0,
            right: LEAN * num("perspectiveHorizontal", 100.0) / 100.0,
            ratio: tw as f64 / th as f64,
        };
        let side = |i: usize, other: f64| g["crop"][i].as_f64().map_or(other, |v| (v / 100.0).clamp(0.0, 1.0));
        let (x0, y0, x1, y1) = (side(0, 0.0), side(1, 0.0), side(2, 1.0), side(3, 1.0));
        let mut crop = Rect {
            x: x0,
            y: y0,
            w: (x1 - x0).max(1e-4),
            h: (y1 - y0).max(1e-4),
        };
        let pixels = |part: f64, all: usize| ((part * all as f64).round() as usize).clamp(1, all);
        let straight = lie.sin == 0.0 && lie.up == 0.0 && lie.right == 0.0 && bend.by == 0.0;
        let (cw, ch, way);
        if straight {
            // On whole pixels, or a crop would blur the photo a little.
            (cw, ch) = (pixels(crop.w, tw), pixels(crop.h, th));
            let left = ((crop.x * tw as f64).round() as usize).min(tw - cw);
            let top = ((crop.y * th as f64).round() as usize).min(th - ch);
            let at = |x: usize, y: usize| {
                let [a, b, _] = lie.source((x as f64 + 0.5) / tw as f64, (y as f64 + 0.5) / th as f64);
                [(a * w as f64).floor() as isize, (b * h as f64).floor() as isize]
            };
            let step = |to: [isize; 2], from: [isize; 2]| [to[0] - from[0], to[1] - from[1]];
            let zero = at(0, 0);
            // A photo can be one pixel wide: then there is no next one.
            let across = if tw > 1 { step(at(1, 0), zero) } else { [0, 0] };
            let down = if th > 1 { step(at(0, 1), zero) } else { [0, 0] };
            way = Way::Exact {
                first: at(left, top),
                across,
                down,
            };
        } else {
            if g["emptyEdges"] != true {
                crop = lie.fit(crop);
            }
            (cw, ch) = (pixels(crop.w, tw), pixels(crop.h, th));
            let at = |u: f64, v: f64| lie.source(crop.x + u * crop.w, crop.y + v * crop.h);
            let (o, x, y) = (at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0));
            way = Way::Map {
                origin: [o[0], o[1]],
                ax: [x[0] - o[0], x[1] - o[1]],
                ay: [y[0] - o[0], y[1] - o[1]],
                w: [o[2], x[2] - o[2], y[2] - o[2]],
            };
        }
        let long = num("longSide", 65535.0);
        let k = if long >= 1.0 { (long / cw.max(ch) as f64).min(1.0) } else { 1.0 };
        let small = |n: usize| ((n as f64 * k).round() as usize).max(1);
        Frame {
            w: cw,
            h: ch,
            out: (small(cw), small(ch)),
            way,
            bend,
            lens: Lens {
                corners: (num("lensDarkCorners", 100.0) / 100.0) as f32,
                purple: (num("lensPurpleFringes", 100.0).max(0.0) / 100.0) as f32,
                green: (num("lensGreenFringes", 100.0).max(0.0) / 100.0) as f32,
            },
        }
    }

    pub(crate) fn exact(&self) -> bool {
        matches!(self.way, Way::Exact { .. })
    }
    /// How far a place is from the middle, squared: 1 in the corners.
    pub(crate) fn out_there(&self, [u, v]: [f32; 2]) -> f32 {
        self.bend.away([f64::from(u), f64::from(v)]) as f32
    }
    /// The pixel of the photo at this one of the picture, when it is `exact`.
    pub(crate) fn pixel(&self, x: usize, y: usize) -> [isize; 2] {
        match self.way {
            Way::Exact { first, across, down } => [0, 1].map(|i| first[i] + across[i] * x as isize + down[i] * y as isize),
            Way::Map { .. } => [0, 0],
        }
    }
    /// The place in the photo, 0..1, of the middle of a pixel. Outside it there is nothing.
    pub(crate) fn place(&self, x: usize, y: usize) -> [f64; 2] {
        let (u, v) = ((x as f64 + 0.5) / self.w as f64, (y as f64 + 0.5) / self.h as f64);
        match self.way {
            Way::Map { origin, ax, ay, w } => {
                let d = w[0] + w[1] * u + w[2] * v;
                self.bend.at([0, 1].map(|i| (origin[i] + ax[i] * u + ay[i] * v) / d))
            }
            Way::Exact { .. } => [u, v],
        }
    }
}

/// For each new pixel the old ones under it and how much of each: Lanczos, 3 wide.
fn shares(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let step = from as f64 / to as f64;
    let wave = |x: f64| {
        if x == 0.0 {
            return 1.0;
        }
        let a = x * std::f64::consts::PI;
        sin_cos(a).0 * sin_cos(a / 3.0).0 * 3.0 / (a * a)
    };
    let one = |i: usize| {
        let mid = (i as f64 + 0.5) * step;
        let first = (mid - 3.0 * step).floor().max(0.0) as usize;
        let last = ((mid + 3.0 * step).ceil() as usize).min(from);
        let all: Vec<f64> = (first..last)
            .map(|n| (n as f64 + 0.5 - mid) / step)
            .map(|x| if x.abs() < 3.0 { wave(x) } else { 0.0 })
            .collect();
        let sum: f64 = all.iter().sum();
        (first, all.iter().map(|v| (v / sum) as f32).collect())
    };
    (0..to).map(one).collect()
}

/// A finished picture with a longer side of at most `long`. 0: as it is.
pub fn smaller(px: Vec<[u16; 4]>, w: usize, h: usize, long: usize) -> (usize, usize, Vec<[u16; 4]>) {
    let most = w.max(h);
    if long == 0 || long >= most {
        return (w, h, px);
    }
    let size = |n: usize| ((n as f64 * long as f64 / most as f64).round() as usize).max(1);
    let (nw, nh) = (size(w), size(h));
    let out = shrink(&px, w, h, nw, nh);
    (nw, nh, out)
}

/// Makes a finished picture smaller, with light and not with the numbers of the
/// file: or fine bright lines would get darker.
pub(crate) fn shrink(px: &[[u16; 4]], w: usize, h: usize, nw: usize, nh: usize) -> Vec<[u16; 4]> {
    let light: Vec<f32> = (0..=65535u32).map(|v| decode(v as f32 / 65535.0)).collect();
    // What is see-through has no colour of its own.
    let read = |p: &[u16; 4]| {
        let a = f32::from(p[3]) / 65535.0;
        [light[p[0] as usize] * a, light[p[1] as usize] * a, light[p[2] as usize] * a, a]
    };
    let sum = |list: &[f32], at: &dyn Fn(usize) -> [f32; 4]| {
        let mut out = [0f32; 4];
        for (i, k) in list.iter().enumerate() {
            let p = at(i);
            (0..4).for_each(|c| out[c] += p[c] * k);
        }
        out
    };
    let (across, down) = (shares(w, nw), shares(h, nh));
    let mut rows = vec![[0f32; 4]; nw * h];
    rows.par_chunks_mut(nw).enumerate().for_each(|(y, row)| {
        let from = &px[y * w..(y + 1) * w];
        for (o, (first, list)) in row.iter_mut().zip(&across) {
            *o = sum(list, &|i| read(&from[first + i]));
        }
    });
    let mut out = vec![[0; 4]; nw * nh];
    out.par_chunks_mut(nw).zip(&down).for_each(|(row, (first, list))| {
        for (x, o) in row.iter_mut().enumerate() {
            let p = sum(list, &|i| rows[(first + i) * nw + x]);
            let a = p[3].clamp(0.0, 1.0);
            let c = |v: f32| if a > 0.0 { encode((v / a).clamp(0.0, 1.0)) } else { 0.0 };
            *o = [c(p[0]), c(p[1]), c(p[2]), a].map(|v| (v * 65535.0 + 0.5) as u16);
        }
    });
    out
}
