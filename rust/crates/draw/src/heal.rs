//! Spots taken out of the photo before anything else: heal.js of the app.
//!
//! Healing copies the pixels of another place and adds a smooth correction, so
//! that they meet the surroundings of the spot without an edge. The correction
//! is the harmonic function in the circle that equals the difference on its rim.
use aureliano_colour::{angle, sin_cos};
use serde_json::Value;
use std::f64::consts::PI;

const BINS: usize = 48;

/// Pixels of the photo: a circle, and how far away its new pixels come from.
struct Spot {
    x: f64,
    y: f64,
    r: f64,
    /// Whole pixels, so the copy stays as sharp as the original.
    dx: isize,
    dy: isize,
    clone: bool,
}

/// The part of the photo that a spot changes or looks at.
struct Window {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

impl Spot {
    /// at and from in % of the width and height, size in % of the longer side.
    fn read(v: &Value, w: usize, h: usize) -> Option<Spot> {
        let part = |v: &Value| v.as_f64().filter(|v| v.is_finite()).map(|v| v / 100.0);
        let (w, h) = (w as f64, h as f64);
        let (x, y) = (part(&v["at"][0])? * w, part(&v["at"][1])? * h);
        let (fx, fy) = (part(&v["from"][0])? * w, part(&v["from"][1])? * h);
        let near = |v: f64| (v + 0.5).floor() as isize;
        Some(Spot {
            x,
            y,
            r: part(&v["size"])?.clamp(0.001, 0.15) * w.max(h),
            dx: near(fx - x),
            dy: near(fy - y),
            clone: v["method"] == "clone",
        })
    }
    /// None when it is outside the photo, or too small to matter.
    fn window(&self, w: usize, h: usize) -> Option<Window> {
        let out = (self.r * 1.25).max(self.r + 1.5) + 1.0;
        let range = |c: f64, most: usize| {
            let from = (c - out).floor().max(0.0) as usize;
            let to = ((c + out).ceil().max(0.0) as usize).min(most);
            (from < to).then(|| (from, to - from))
        };
        if self.r < 0.7 {
            return None;
        }
        let ((x, w), (y, h)) = (range(self.x, w)?, range(self.y, h)?);
        Some(Window { x, y, w, h })
    }

    /// The correction as a sum of waves around the circle. Per wave: cos and sin,
    /// each for red, green and blue.
    fn waves(&self, win: &Window, old: &[[f32; 3]], new: &[[f32; 3]]) -> Vec<[[f64; 3]; 2]> {
        if self.clone {
            return vec![];
        }
        let far = (1.0 + 1.5 / self.r).max(1.25);
        let (mut sum, mut n) = ([[0f64; 3]; BINS], [0u32; BINS]);
        for (i, (a, b)) in old.iter().zip(new).enumerate() {
            let (px, py) = self.away(win, i);
            let d = (px * px + py * py).sqrt() / self.r;
            if !(0.97..=far).contains(&d) {
                continue;
            }
            let bin = (((angle(py, px) / (2.0 * PI) + 0.5) * BINS as f64) as usize).min(BINS - 1);
            (0..3).for_each(|c| sum[bin][c] += f64::from(a[c]) - f64::from(b[c]));
            n[bin] += 1;
        }
        let mut waves = vec![[[0f64; 3]; 2]; if self.r < 6.0 { 3 } else { 7 }];
        if n == [0; BINS] {
            return waves;
        }
        for b in 0..BINS {
            // Directions without pixels (small spots, the photo's edge) come from their neighbours.
            let before = (0..BINS).find(|i| n[(b + BINS - i) % BINS] > 0).unwrap_or(0);
            let after = (0..BINS).find(|i| n[(b + i) % BINS] > 0).unwrap_or(0);
            let (from, to) = ((b + BINS - before) % BINS, (b + after) % BINS);
            let t = if before + after == 0 { 0.0 } else { before as f64 / (before + after) as f64 };
            let turn = ((b as f64 + 0.5) / BINS as f64 - 0.5) * 2.0 * PI;
            for c in 0..3 {
                let v = sum[from][c] / f64::from(n[from]) * (1.0 - t) + sum[to][c] / f64::from(n[to]) * t;
                for (k, wave) in waves.iter_mut().enumerate() {
                    let (sin, cos) = sin_cos(k as f64 * turn);
                    let share = if k > 0 { 2.0 } else { 1.0 } / BINS as f64;
                    wave[0][c] += v * cos * share;
                    wave[1][c] += v * sin * share;
                }
            }
        }
        waves
    }
    fn away(&self, win: &Window, i: usize) -> (f64, f64) {
        let (x, y) = (win.x + i % win.w, win.y + i / win.w);
        (x as f64 + 0.5 - self.x, y as f64 + 0.5 - self.y)
    }

    fn cover(&self, px: &mut [[u16; 4]], w: usize, h: usize) {
        let Some(win) = self.window(w, h) else { return };
        // The other place may reach past the photo: its edge is repeated there.
        let at = |i: usize, dx: isize, dy: isize| {
            let x = (win.x + i % win.w).saturating_add_signed(dx).min(w - 1);
            let y = (win.y + i / win.w).saturating_add_signed(dy).min(h - 1);
            y * w + x
        };
        let copy = |dx, dy| -> Vec<[f32; 3]> {
            let rgb = |i| [0, 1, 2].map(|c| (f64::from(px[at(i, dx, dy)][c]) / 65535.0) as f32);
            (0..win.w * win.h).map(rgb).collect()
        };
        let (old, new) = (copy(0, 0), copy(self.dx, self.dy));
        let waves = self.waves(&win, &old, &new);
        for (i, (old, new)) in old.iter().zip(&new).enumerate() {
            let (x, y) = self.away(&win, i);
            let (x, y) = (x / self.r, y / self.r);
            let d = (x * x + y * y).sqrt();
            if d >= 1.0 {
                continue;
            }
            let t = ((1.0 - d) / 0.25).min(1.0);
            let mix = t * t * (3.0 - 2.0 * t);
            let (mut fix, mut re, mut im) = ([0f64; 3], 1.0, 0.0); // (x + i y)^k
            for [cos, sin] in &waves {
                (0..3).for_each(|c| fix[c] += re * cos[c] + im * sin[c]);
                (re, im) = (re * x - im * y, re * y + im * x);
            }
            let to = &mut px[at(i, 0, 0)];
            for c in 0..3 {
                let (old, new) = (f64::from(old[c]), f64::from(new[c]));
                let v = old + ((new + fix[c]).clamp(0.0, 1.0) - old) * mix;
                to[c] = (v * 65535.0 + 0.5) as u16;
            }
        }
    }
}

/// Take the spots of a manifest out of an upright photo, one after the other: one
/// can copy what another one healed.
pub fn heal(px: &mut [[u16; 4]], w: usize, h: usize, spots: &Value) {
    for spot in spots.as_array().into_iter().flatten().filter_map(|v| Spot::read(v, w, h)) {
        spot.cover(px, w, h);
    }
}
