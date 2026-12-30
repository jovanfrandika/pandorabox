//! Process 2: the photo in the colours of its file, and its surroundings maps.
use crate::maps::{box_min, ends, guided, js_round, lerp, shrink, Map};
use aureliano_colour::{between, decode, dot, kept_light, log2, pow, times, Space, LUMA, V3};
use half::f16;

/// Upright pixels, 16 bits per colour with the sRGB curve, in the colours of `space`.
/// Those of a RAW photo have the curve of `keep_light` instead, or gamma 2.2 with
/// `develop` 1, and are darker than it is.
pub struct Deep {
    pub w: usize,
    pub h: usize,
    pub space: Space,
    /// For RAW, how much brighter it starts.
    pub raw: Option<f32>,
    /// And how it is shown: 2 from plain light, 1 as before that. As in a manifest.
    pub develop: u8,
    /// RGBA, one buffer per mip level.
    levels: Vec<(usize, usize, Vec<[u16; 4]>)>,
}

impl Deep {
    pub fn new(w: usize, h: usize, space: Space, px: Vec<[u16; 4]>) -> Self {
        let mut levels = vec![(w, h, px)];
        while let Some((lw, lh, px)) = levels.last() {
            if *lw == 1 && *lh == 1 {
                break;
            }
            let next = halve(*lw, *lh, px);
            levels.push(next);
        }
        Deep {
            w,
            h,
            space,
            raw: None,
            develop: 1,
            levels,
        }
    }
    /// The same photo, with what `open_deep` says about it as RAW.
    pub fn developed(mut self, raw: Option<f32>, develop: u8) -> Self {
        (self.raw, self.develop) = (raw, develop);
        self
    }
    /// The numbers of a pixel -> light.
    #[inline]
    pub(crate) fn light(&self, c: V3) -> V3 {
        match self.raw {
            Some(gain) if self.develop > 1 => c.map(|v| kept_light(v) * gain),
            Some(gain) => c.map(|v| pow(v, 2.2) * gain),
            None => c.map(decode),
        }
    }
    pub fn alpha(&self, x: usize, y: usize) -> u16 {
        self.levels[0].2[y * self.w + x][3]
    }
    #[inline]
    pub fn at(&self, x: isize, y: isize) -> V3 {
        let (w, h, px) = &self.levels[0];
        rgb(px[y.clamp(0, *h as isize - 1) as usize * w + x.clamp(0, *w as isize - 1) as usize])
    }
    /// Between the pixels, from the 16 around it: sharper than from 4. It stays
    /// between the nearest four, so edges get no halos.
    pub(crate) fn between(px: &[[u16; 4]], w: usize, h: usize, x: f64, y: f64) -> [f32; 4] {
        let (x, y) = (x - 0.5, y - 0.5);
        let (ix, iy) = (x.floor(), y.floor());
        let share = |t: f32| {
            let (a, b) = (t * t, t * t * t);
            [-0.5 * b + a - 0.5 * t, 1.5 * b - 2.5 * a + 1.0, -1.5 * b + 2.0 * a + 0.5 * t, 0.5 * b - 0.5 * a]
        };
        let (kx, ky) = (share((x - ix) as f32), share((y - iy) as f32));
        let (mut sum, mut lo, mut hi) = ([0f32; 4], [f32::MAX; 4], [0f32; 4]);
        for (j, ky) in ky.iter().enumerate() {
            let row = (iy as isize + j as isize - 1).clamp(0, h as isize - 1) as usize * w;
            for (i, kx) in kx.iter().enumerate() {
                let p = px[row + (ix as isize + i as isize - 1).clamp(0, w as isize - 1) as usize];
                for c in 0..4 {
                    let v = f32::from(p[c]) / 65535.0;
                    sum[c] += v * kx * ky;
                    if (1..3).contains(&i) && (1..3).contains(&j) {
                        (lo[c], hi[c]) = (lo[c].min(v), hi[c].max(v));
                    }
                }
            }
        }
        [0, 1, 2, 3].map(|c| sum[c].clamp(lo[c], hi[c]))
    }
    /// Bilinear, x and y in pixels.
    pub(crate) fn beside(&self, x: f32, y: f32) -> V3 {
        let (x, y) = (x - 0.5, y - 0.5);
        let (ix, iy) = (x.floor(), y.floor());
        let p = |i: isize, j: isize| self.at(ix as isize + i, iy as isize + j);
        let [a, b, c, d] = [p(0, 0), p(1, 0), p(0, 1), p(1, 1)];
        [0, 1, 2].map(|i| lerp(lerp(a[i], b[i], x - ix), lerp(c[i], d[i], x - ix), y - iy))
    }
    pub(crate) fn pixels(&self) -> &[[u16; 4]] {
        &self.levels[0].2
    }
    /// Bilinear, half the size; u and v in 0..1.
    pub fn half(&self, u: f32, v: f32) -> V3 {
        let (w, h, px) = &self.levels[1.min(self.levels.len() - 1)];
        let ((x0, x1, fx), (y0, y1, fy)) = (ends(u, *w), ends(v, *h));
        let [a, b, c, d] = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| rgb(px[y * w + x]));
        [0, 1, 2].map(|i| lerp(lerp(a[i], b[i], fx), lerp(c[i], d[i], fx), fy))
    }
    fn small(&self, w: usize, h: usize) -> Vec<f32> {
        let mut l = 0;
        while self.w >> (l + 1) >= w && self.h >> (l + 1) >= h {
            l += 1;
        }
        let (lw, lh, px) = &self.levels[l];
        shrink(px.iter().flat_map(|p| rgb(*p)).collect(), *lw, *lh, w, h)
    }
}

#[inline]
fn rgb(p: [u16; 4]) -> V3 {
    [0, 1, 2].map(|c| f32::from(p[c]) / 65535.0)
}

fn halve(w: usize, h: usize, px: &[[u16; 4]]) -> (usize, usize, Vec<[u16; 4]>) {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let at = |i: usize, n: usize, m: usize| {
        let s = ((i as f32 + 0.5) * n as f32 / m as f32 - 0.5).max(0.0);
        (s as usize, (s as usize + 1).min(n - 1), s - s.floor())
    };
    let mut out = Vec::with_capacity(nw * nh);
    for y in 0..nh {
        let (y0, y1, fy) = at(y, h, nh);
        for x in 0..nw {
            let (x0, x1, fx) = at(x, w, nw);
            out.push([0, 1, 2, 3].map(|c| {
                let p = |x: usize, y: usize| f32::from(px[y * w + x][c]);
                (lerp(lerp(p(x0, y0), p(x1, y0), fx), lerp(p(x0, y1), p(x1, y1), fx), fy) + 0.5) as u16
            }));
        }
    }
    (nw, nh, out)
}

/// Brightness in stops, 0 for white. Black has to end somewhere.
pub const FLOOR: f32 = 0.001;
pub fn stops(y: f32) -> f32 {
    log2(y.max(0.0) + FLOOR)
}

/// Per pixel two numbers a and b: a * its own stops + b is how bright it is around it.
pub struct Around {
    pub fine: Map,
    /// The same, further around, and then the share of haze.
    pub coarse: Map,
    pub air: V3,
}

pub fn around(photo: &Deep) -> Around {
    let size = |side: f64| {
        let k = (side / photo.w.max(photo.h) as f64).min(1.0);
        (js_round(photo.w as f64 * k), js_round(photo.h as f64 * k))
    };
    let m = between(photo.space, Space::Wide);
    let light = |w, h| -> Vec<V3> {
        photo
            .small(w, h)
            .chunks_exact(3)
            .map(|p| times(&m, photo.light([p[0], p[1], p[2]])).map(|v| v.max(0.0)))
            .collect()
    };
    let half4 = |v: [f32; 4]| v.map(|x| f16::from_f32(x).to_f32());
    let fine = || {
        let (w, h) = size(1024.0);
        let i: Vec<f32> = light(w, h).iter().map(|p| stops(dot(*p, LUMA))).collect();
        let (a, b) = guided(&i, &i, w, h, js_round(w.max(h) as f64 * 0.0025), 0.08);
        let data = a.iter().zip(&b).map(|(a, b)| half4([*a, *b, 0.0, 0.0])).collect();
        Map { w, h, data }
    };
    let coarse = || {
        let (w, h) = size(512.0);
        let (px, n, long) = (light(w, h), w * h, w.max(h) as f64);
        let i: Vec<f32> = px.iter().map(|p| stops(dot(*p, LUMA))).collect();
        let wide = guided(&i, &i, w, h, js_round(long * 0.025), 0.25);
        let dark: Vec<f32> = px.iter().map(|p| p[0].min(p[1]).min(p[2]).min(1.0)).collect();
        let mut low = box_min(&dark, w, h, js_round(long * 0.012));
        let mut order = low.clone();
        order.sort_by(f32::total_cmp);
        let cut = order[((n as f64 * 0.995).floor() as usize).saturating_sub(1)];
        let (mut air, mut count) = ([0f64; 3], 0f64);
        for (p, _) in px.iter().zip(&low).filter(|(_, l)| **l >= cut) {
            (0..3).for_each(|k| air[k] += f64::from(p[k]));
            count += 1.0;
        }
        let grey = (air[0] + air[1] + air[2]) / 3.0;
        let air = air.map(|v| ((grey + (v - grey) * 0.6) / count).clamp(0.3, 1.0) as f32);
        let top = air[0].min(air[1]).min(air[2]);
        low.iter_mut().for_each(|l| *l = (*l / top).min(1.0));
        let haze = guided(&i, &low, w, h, js_round(long * 0.04), 0.02);
        let data = (0..n).map(|i| half4([wide.0[i], wide.1[i], haze.0[i], haze.1[i]])).collect();
        (Map { w, h, data }, air)
    };
    let (fine, (coarse, air)) = rayon::join(fine, coarse);
    Around { fine, coarse, air }
}
