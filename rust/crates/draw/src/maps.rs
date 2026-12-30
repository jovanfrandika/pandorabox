//! Smaller copies of the photo and the surroundings maps: local.js and pixels.js.
use half::f16;

const LUMA: [f64; 3] = [0.2126, 0.7152, 0.0722];

/// One number of a pixel: 8 bits, or 16 for RAW.
pub trait Sample: Copy + Default + Send + Sync + Into<f32> {
    const MOST: f32;
    fn near(v: f32) -> Self;
    fn byte(self) -> u8;
}
impl Sample for u8 {
    const MOST: f32 = 255.0;
    fn near(v: f32) -> u8 {
        (v + 0.5) as u8
    }
    fn byte(self) -> u8 {
        self
    }
}
impl Sample for u16 {
    const MOST: f32 = 65535.0;
    fn near(v: f32) -> u16 {
        (v + 0.5) as u16
    }
    fn byte(self) -> u8 {
        (self >> 8) as u8
    }
}

pub struct Photo<T = u8> {
    pub w: usize,
    pub h: usize,
    /// For RAW, how much brighter it starts. Its numbers are gamma 2.2.
    pub raw: Option<f32>,
    /// RGBA, one buffer per mip level.
    pub levels: Vec<(usize, usize, Vec<T>)>,
}

impl Photo<u16> {
    /// The pixels of `open_raw`, in the colours of sRGB.
    pub fn developed(w: usize, h: usize, rgba: Vec<u16>, raw: Option<f32>) -> Self {
        Photo { raw, ..Photo::new(w, h, rgba) }
    }
}

impl<T: Sample> Photo<T> {
    pub fn new(w: usize, h: usize, rgba: Vec<T>) -> Self {
        let mut levels = vec![(w, h, rgba)];
        while let Some((lw, lh, px)) = levels.last() {
            if *lw == 1 && *lh == 1 {
                break;
            }
            let next = halve(*lw, *lh, px);
            levels.push(next);
        }
        Photo { w, h, raw: None, levels }
    }
    /// The photo at w x h as RGB floats, from the next larger mip level.
    pub fn small(&self, w: usize, h: usize) -> Vec<f32> {
        let mut l = 0;
        while self.w >> (l + 1) >= w && self.h >> (l + 1) >= h {
            l += 1;
        }
        let (lw, lh, px) = &self.levels[l];
        let most = f64::from(T::MOST);
        let rgb = px
            .chunks_exact(4)
            .flat_map(|p| [0, 1, 2].map(|c| (f64::from(p[c].into()) / most) as f32))
            .collect();
        let mut out = shrink(rgb, *lw, *lh, w, h);
        let gain = self.gain();
        if gain != 1.0 {
            out.iter_mut().for_each(|v| *v *= gain);
        }
        out
    }
    /// From the kept numbers to those of the photo as it starts.
    pub(crate) fn gain(&self) -> f32 {
        self.raw.map_or(1.0, |base| aureliano_colour::pow(base, 1.0 / 2.2))
    }
    #[inline]
    pub fn at(&self, x: isize, y: isize) -> [f32; 3] {
        let (w, h, px) = &self.levels[0];
        let i = (y.clamp(0, *h as isize - 1) as usize * w + x.clamp(0, *w as isize - 1) as usize) * 4;
        [0, 1, 2].map(|c| px[i + c].into() / T::MOST)
    }
    /// Bilinear, like a texture; u and v in 0..1.
    pub fn sample(&self, level: usize, u: f32, v: f32) -> [f32; 3] {
        let (w, h, px) = &self.levels[level.min(self.levels.len() - 1)];
        let (x0, x1, fx) = ends(u, *w);
        let (y0, y1, fy) = ends(v, *h);
        [0, 1, 2].map(|c| {
            let p = |x: usize, y: usize| px[(y * w + x) * 4 + c].into() / T::MOST;
            lerp(lerp(p(x0, y0), p(x1, y0), fx), lerp(p(x0, y1), p(x1, y1), fx), fy)
        })
    }
}

#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
pub(crate) fn ends(u: f32, n: usize) -> (usize, usize, f32) {
    let x = u * n as f32 - 0.5;
    let f = x.floor();
    let c = |v: f32| v.clamp(0.0, n as f32 - 1.0) as usize;
    (c(f), c(f + 1.0), x - f)
}

fn halve<T: Sample>(w: usize, h: usize, px: &[T]) -> (usize, usize, Vec<T>) {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = vec![T::default(); nw * nh * 4];
    for y in 0..nh {
        for x in 0..nw {
            // Halfway between the pixels it covers, as a bilinear lookup would.
            let sx = (x as f32 + 0.5) * w as f32 / nw as f32 - 0.5;
            let sy = (y as f32 + 0.5) * h as f32 / nh as f32 - 0.5;
            let (x0, y0) = (sx.max(0.0) as usize, sy.max(0.0) as usize);
            let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
            let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
            for c in 0..4 {
                let p = |x: usize, y: usize| px[(y * w + x) * 4 + c].into();
                let v = lerp(lerp(p(x0, y0), p(x1, y0), fx), lerp(p(x0, y1), p(x1, y1), fx), fy);
                out[(y * nw + x) * 4 + c] = T::near(v);
            }
        }
    }
    (nw, nh, out)
}

pub(crate) fn shrink(src: Vec<f32>, w: usize, h: usize, nw: usize, nh: usize) -> Vec<f32> {
    if w == nw && h == nh {
        return src;
    }
    let along = |from: &[f32], lines: usize, n: usize, m: usize, read: &dyn Fn(usize, usize) -> usize, write: &dyn Fn(usize, usize) -> usize| {
        let mut out = vec![0f32; lines * m * 3];
        let k = n as f64 / m as f64;
        for i in 0..m {
            let (a, b) = (i as f64 * k, (n as f64).min((i + 1) as f64 * k));
            let mut j = a.floor();
            while j < b {
                let part = ((j + 1.0).min(b) - j.max(a)) / k;
                if part > 0.0 {
                    for l in 0..lines {
                        let (p, q) = (read(l, j as usize), write(l, i));
                        for c in 0..3 {
                            out[q + c] = (out[q + c] as f64 + from[p + c] as f64 * part) as f32;
                        }
                    }
                }
                j += 1.0;
            }
        }
        out
    };
    let wide = along(&src, h, w, nw, &|l, j| (l * w + j) * 3, &|l, i| (l * nw + i) * 3);
    along(&wide, nw, h, nh, &|l, j| (j * nw + l) * 3, &|l, i| (i * nw + l) * 3)
}

fn box_mean(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let line = |from: &[f32], to: &mut [f32], at: usize, step: usize, n: usize| {
        let (mut sum, mut count) = (0f64, 0f64);
        for i in 0..r.min(n) {
            sum += from[at + i * step] as f64;
            count += 1.0;
        }
        for i in 0..n {
            if i + r < n {
                sum += from[at + (i + r) * step] as f64;
                count += 1.0;
            }
            if i > r {
                sum -= from[at + (i - r - 1) * step] as f64;
                count -= 1.0;
            }
            to[at + i * step] = (sum / count) as f32;
        }
    };
    let (mut mid, mut out) = (vec![0f32; w * h], vec![0f32; w * h]);
    for y in 0..h {
        line(src, &mut mid, y * w, 1, w);
    }
    for x in 0..w {
        line(&mid, &mut out, x, w, h);
    }
    out
}

pub(crate) fn guided(guide: &[f32], p: &[f32], w: usize, h: usize, r: usize, eps: f64) -> (Vec<f32>, Vec<f32>) {
    let mul = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| (*x as f64 * *y as f64) as f32).collect::<Vec<_>>();
    let (mg, mp) = (box_mean(guide, w, h, r), box_mean(p, w, h, r));
    let (mgp, mgg) = (box_mean(&mul(guide, p), w, h, r), box_mean(&mul(guide, guide), w, h, r));
    let (mut a, mut b) = (vec![0f32; w * h], vec![0f32; w * h]);
    for i in 0..w * h {
        let (g, q) = (mg[i] as f64, mp[i] as f64);
        a[i] = ((mgp[i] as f64 - g * q) / (mgg[i] as f64 - g * g + eps)) as f32;
        b[i] = (q - a[i] as f64 * g) as f32;
    }
    (box_mean(&a, w, h, r), box_mean(&b, w, h, r))
}

pub(crate) fn box_min(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let (mut mid, mut out) = (vec![0f32; w * h], vec![0f32; w * h]);
    for y in 0..h {
        for x in 0..w {
            mid[y * w + x] = (x.saturating_sub(r)..=(x + r).min(w - 1)).map(|i| src[y * w + i]).fold(f32::INFINITY, f32::min);
        }
    }
    for y in 0..h {
        for x in 0..w {
            out[y * w + x] = (y.saturating_sub(r)..=(y + r).min(h - 1)).map(|j| mid[j * w + x]).fold(f32::INFINITY, f32::min);
        }
    }
    out
}

fn luma(rgb: &[f32]) -> Vec<f32> {
    rgb.chunks_exact(3)
        .map(|p| (p[0] as f64 * LUMA[0] + p[1] as f64 * LUMA[1] + p[2] as f64 * LUMA[2]) as f32)
        .collect()
}

/// Four numbers per pixel, kept as half floats like the texture they are in the app.
pub struct Map {
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) data: Vec<[f32; 4]>,
}

impl Map {
    pub fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let (x0, x1, fx) = ends(u, self.w);
        let (y0, y1, fy) = ends(v, self.h);
        let (a, b, c, d) = (
            self.data[y0 * self.w + x0],
            self.data[y0 * self.w + x1],
            self.data[y1 * self.w + x0],
            self.data[y1 * self.w + x1],
        );
        [0, 1, 2, 3].map(|i| lerp(lerp(a[i], b[i], fx), lerp(c[i], d[i], fx), fy))
    }
}

pub struct Surroundings {
    pub fine: Map,
    pub coarse: Map,
    pub air: [f32; 3],
}

impl Surroundings {
    /// For a shader: the size of both maps, the colour of the haze, 0, then the
    /// fine and the coarse map with four numbers per pixel.
    pub fn numbers(&self) -> Vec<f32> {
        let (f, c, a) = (&self.fine, &self.coarse, self.air);
        let mut out = vec![f.w as f32, f.h as f32, c.w as f32, c.h as f32, a[0], a[1], a[2], 0.0];
        out.extend(f.data.as_flattened());
        out.extend(c.data.as_flattened());
        out
    }
}

pub(crate) fn js_round(v: f64) -> usize {
    (v + 0.5).floor().max(1.0) as usize
}

pub fn surroundings<T: Sample>(photo: &Photo<T>) -> Surroundings {
    let at = |side: f64| {
        let k = (side / photo.w.max(photo.h) as f64).min(1.0);
        (js_round(photo.w as f64 * k), js_round(photo.h as f64 * k))
    };
    let half4 = |v: [f32; 4]| v.map(|x| f16::from_f32(x).to_f32());
    let ((fw, fh), (cw, ch)) = (at(1024.0), at(512.0));
    let fine = || {
        let i = luma(&photo.small(fw, fh));
        let (a, b) = guided(&i, &i, fw, fh, js_round(fw.max(fh) as f64 * 0.0025), 0.004);
        Map {
            w: fw,
            h: fh,
            data: a.iter().zip(&b).map(|(a, b)| half4([*a, *b, 0.0, 0.0])).collect(),
        }
    };
    let coarse = || {
        let (rgb, n, long) = (photo.small(cw, ch), cw * ch, cw.max(ch) as f64);
        let i = luma(&rgb);
        let wide = guided(&i, &i, cw, ch, js_round(long * 0.025), 0.02);
        let dark: Vec<f32> = rgb.chunks_exact(3).map(|p| p[0].min(p[1]).min(p[2]).min(1.0)).collect();
        let mut low = box_min(&dark, cw, ch, js_round(long * 0.012));
        let mut order = low.clone();
        order.sort_by(f32::total_cmp);
        let cut = order[((n as f64 * 0.995).floor() as usize).saturating_sub(1)];
        let (mut air, mut count) = ([0f64; 3], 0f64);
        for (p, l) in rgb.chunks_exact(3).zip(&low) {
            if *l >= cut {
                for k in 0..3 {
                    air[k] += p[k] as f64;
                }
                count += 1.0;
            }
        }
        let grey = (air[0] + air[1] + air[2]) / 3.0;
        let air = air.map(|v| ((grey + (v - grey) * 0.4) / count).clamp(0.6, 1.0));
        let top = air[0].min(air[1]).min(air[2]);
        for l in &mut low {
            *l = (*l as f64 / top).min(1.0) as f32;
        }
        let haze = guided(&i, &low, cw, ch, js_round(long * 0.04), 0.001);
        let data = (0..n).map(|i| half4([wide.0[i], wide.1[i], haze.0[i], haze.1[i]])).collect();
        (Map { w: cw, h: ch, data }, air.map(|v| v as f32))
    };
    let (fine, (coarse, air)) = rayon::join(fine, coarse);
    Surroundings { fine, coarse, air }
}
