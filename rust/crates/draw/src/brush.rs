//! A mask painted with a brush: paint() in masks.js of the app.
//!
//! The strokes make a small picture of how strong the mask is, in whole steps of
//! 255 as the app has it, and that is stretched over the photo.
use crate::maps::lerp;
use rayon::prelude::*;
use serde_json::Value;

/// The longer side of the small picture.
const SIDE: usize = 1024;
/// How many times a pixel can be looked at, for all brushes of a photo together:
/// seconds, where a file made to do harm could take hours.
pub(crate) const MOST: f64 = 5e10;

/// In pixels of the small picture.
struct Stroke {
    r: f64,
    /// Up to here it has its full strength.
    inner: f64,
    erase: bool,
    path: Vec<[f64; 2]>,
}

pub struct Painted {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

fn smooth(a: f64, b: f64, v: f64) -> f64 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// As a list of bytes in JavaScript rounds: a half goes to the even one.
fn byte(v: f64) -> u8 {
    v.round_ties_even() as u8
}

impl Stroke {
    /// size in % of the longer side of the photo, path in % of its width and height.
    fn read(v: &Value, scale: [f64; 2]) -> Option<Stroke> {
        let part = |v: &Value| v.as_f64().filter(|v| v.is_finite()).map(|v| v / 100.0);
        let r = (part(&v["size"])?.clamp(0.0, 1.0) * SIDE as f64).max(0.7);
        let point = |p: &[Value]| Some([part(&p[0])? * scale[0], part(p.get(1)?)? * scale[1]]);
        Some(Stroke {
            r,
            inner: (r * (1.0 - part(&v["soft"])?.clamp(0.0, 1.0))).min(r - 0.7),
            erase: v["erase"] == true,
            path: v["path"].as_array()?.chunks(2).map(point).collect::<Option<_>>()?,
        })
    }

    fn lines(&self) -> impl Iterator<Item = [[f64; 2]; 2]> + '_ {
        let dot = (self.path.len() == 1).then(|| [self.path[0]; 2]);
        self.path.windows(2).map(|l| [l[0], l[1]]).chain(dot)
    }
    /// How many pixels `cover` looks at, about.
    fn work(&self, size: [f64; 2]) -> f64 {
        let along = |a: f64, b: f64, most: f64| ((a.max(b) + self.r).min(most) - (a.min(b) - self.r).max(0.0)).max(0.0) + 1.0;
        self.lines().map(|[a, b]| along(a[0], b[0], size[0]) * along(a[1], b[1], size[1])).sum()
    }

    /// One row of the stroke, where it is strongest when it crosses itself.
    fn cover(&self, y: usize, out: &mut [u8]) {
        let (r, middle) = (self.r, y as f64 + 0.5);
        for [a, b] in self.lines() {
            if middle <= a[1].min(b[1]) - r || middle >= a[1].max(b[1]) + r {
                continue;
            }
            let d = [b[0] - a[0], b[1] - a[1]];
            let len = d[0] * d[0] + d[1] * d[1];
            let from = (a[0].min(b[0]) - r).floor().max(0.0) as usize;
            let to = ((a[0].max(b[0]) + r).ceil() + 1.0).clamp(0.0, out.len() as f64) as usize;
            for (x, o) in out.iter_mut().enumerate().take(to).skip(from) {
                if *o == 255 {
                    continue;
                }
                let p = [x as f64 + 0.5 - a[0], middle - a[1]];
                let t = if len > 0.0 {
                    ((p[0] * d[0] + p[1] * d[1]) / len).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let e = [p[0] - t * d[0], p[1] - t * d[1]];
                let far = e[0] * e[0] + e[1] * e[1];
                if far >= r * r {
                    continue;
                }
                let v = 255.0 * (1.0 - smooth(self.inner, r, far.sqrt()));
                if v > f64::from(*o) {
                    *o = byte(v);
                }
            }
        }
    }
}

impl Painted {
    /// For a photo of this size: a list of { size, soft, erase, path: [x, y, x, y, ...] }.
    /// left: how much work there can still be, see MOST.
    pub(crate) fn read_some(strokes: &Value, w: usize, h: usize, left: &mut f64) -> Result<Painted, String> {
        let (long, all) = (w.max(h) as f64, SIDE as f64);
        let scale = [w, h].map(|v| v as f64 / long * all);
        let list = strokes
            .as_array()
            .and_then(|l| l.iter().map(|v| Stroke::read(v, scale)).collect::<Option<Vec<_>>>());
        let list = list.filter(|l| l.iter().all(|s| !s.path.is_empty())).ok_or("A brush has a wrong stroke.")?;
        *left -= list.iter().map(|s| s.work(scale)).sum::<f64>();
        if *left < 0.0 {
            return Err("The brushes of this photo have too many big strokes.".into());
        }
        let [w, h] = scale.map(|v| (v.round() as usize).max(1));
        let mut px = vec![0u8; w * h];
        px.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let mut one = vec![0u8; w];
            for s in &list {
                one.fill(0);
                s.cover(y, &mut one);
                for (o, c) in row.iter_mut().zip(&one).filter(|(_, c)| **c > 0) {
                    let (was, c) = (f64::from(*o), f64::from(*c));
                    *o = byte(if s.erase {
                        was * (255.0 - c) / 255.0
                    } else {
                        was + c * (255.0 - was) / 255.0
                    });
                }
            }
        });
        Ok(Painted { w, h, px })
    }

    pub fn read(strokes: &Value, w: usize, h: usize) -> Result<Painted, String> {
        Painted::read_some(strokes, w, h, &mut { MOST })
    }

    /// How strong it is at a place of the photo, 0 to 1 both ways.
    pub(crate) fn at(&self, [u, v]: [f32; 2]) -> f32 {
        let (x, y) = (u * self.w as f32 - 0.5, v * self.h as f32 - 0.5);
        let (ix, iy) = (x.floor(), y.floor());
        let p = |i: f32, j: f32| {
            let x = (ix + i).clamp(0.0, self.w as f32 - 1.0) as usize;
            let y = (iy + j).clamp(0.0, self.h as f32 - 1.0) as usize;
            f32::from(self.px[y * self.w + x])
        };
        lerp(lerp(p(0.0, 0.0), p(1.0, 0.0), x - ix), lerp(p(0.0, 1.0), p(1.0, 1.0), x - ix), y - iy) / 255.0
    }
}
