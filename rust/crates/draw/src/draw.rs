//! The fragment shader of renderer.js, pixel by pixel. Names follow the shader.
//! Not here: crop and lens (geometry), spots and brush masks.
use crate::look::{Look, Mask, Shape, MASKED};
use crate::maps::{lerp, surroundings, Photo, Sample, Surroundings};
use aureliano_colour::{cos, exp, exp2, pow, sin};
use rayon::prelude::*;

type V3 = [f32; 3];
fn cube(v: f32) -> f32 {
    v * v * v
}
const LUMA: V3 = [0.2126, 0.7152, 0.0722];
const HUES: [f32; 9] = [0.0, 30.0, 60.0, 120.0, 180.0, 240.0, 280.0, 320.0, 360.0];

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn top(c: V3) -> f32 {
    c[0].max(c[1].max(c[2]))
}
fn low(c: V3) -> f32 {
    c[0].min(c[1].min(c[2]))
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mix(a: V3, b: V3, t: f32) -> V3 {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}
fn smoothstep(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn modulo(x: f32, y: f32) -> f32 {
    x - y * (x / y).floor()
}

fn mixer(mut c: V3, table: &[V3; 8]) -> V3 {
    let (hi, lo) = (top(c), low(c));
    let chroma = hi - lo;
    if chroma < 1e-4 {
        return c;
    }
    let h = if hi == c[0] {
        (c[1] - c[2]) / chroma
    } else if hi == c[1] {
        (c[2] - c[0]) / chroma + 2.0
    } else {
        (c[0] - c[1]) / chroma + 4.0
    };
    let h = modulo(h * 60.0 + 360.0, 360.0);
    let mut m = [0.0; 3];
    for i in 0..8 {
        if h >= HUES[i] && h <= HUES[i + 1] {
            m = mix(table[i], table[(i + 1) % 8], smoothstep(0.0, 1.0, (h - HUES[i]) / (HUES[i + 1] - HUES[i])));
            break;
        }
    }
    let l = dot(c, LUMA);
    if m[0] != 0.0 {
        let k = modulo(h + m[0] * 40.0 + 360.0, 360.0) / 60.0;
        c = [(k - 3.0).abs() - 1.0, 2.0 - (k - 2.0).abs(), 2.0 - (k - 4.0).abs()].map(|v| lo + chroma * v.clamp(0.0, 1.0));
        let d = l - dot(c, LUMA);
        c = c.map(|v| v + d);
    }
    c = mix([l; 3], c, 1.0 + m[1]).map(|v| v.max(0.0));
    let g = exp2(m[2].abs() * 1.2 * smoothstep(0.0, 0.35, chroma / hi));
    c.map(|v| if m[2] < 0.0 { v / g } else { 1.0 - pow(1.0 - v.min(1.0), g) })
}

fn hue_rotate(c: V3, a: f32) -> V3 {
    let k = 0.57735;
    let (s, ca) = (sin(a), cos(a));
    let cross = [k * c[2] - k * c[1], k * c[0] - k * c[2], k * c[1] - k * c[0]];
    let d = k * (c[0] + c[1] + c[2]) * k * (1.0 - ca);
    [0, 1, 2].map(|i| c[i] * ca + cross[i] * s + d)
}

fn hash(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(1664525).wrapping_add(y.wrapping_mul(1013904223));
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846ca68b);
    h ^= h >> 16;
    h as f32 / 4294967295.0
}

fn grain_noise(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let f = |v: f32| v * v * (3.0 - 2.0 * v);
    let (fx, fy) = (f(x - ix), f(y - iy));
    let (u, v) = ((ix as i32 + 65536) as u32, (iy as i32 + 65536) as u32);
    lerp(lerp(hash(u, v), hash(u + 1, v), fx), lerp(hash(u, v + 1), hash(u + 1, v + 1), fx), fy)
}

struct Draw<'a, T> {
    photo: &'a Photo<T>,
    look: &'a Look,
    around: Option<Surroundings>,
    side: [f32; 2],
}

impl<T: Sample> Draw<'_, T> {
    fn denoise(&self, x: isize, y: isize, uv: [f32; 2], mut c: V3) -> V3 {
        let (noise, colour) = (self.look.noise, self.look.noise_colour);
        let mut l = dot(c, LUMA);
        if noise > 0.0 {
            let alike = 0.02 + 0.13 * noise;
            let (mut sum, mut weight) = (l, 1.0);
            for j in -3..=3isize {
                for i in -3..=3isize {
                    if i == 0 && j == 0 {
                        continue;
                    }
                    let n = dot(self.photo.at(x + i, y + j), LUMA);
                    let d = (n - l) / alike;
                    let w = exp(-d * d - (i * i + j * j) as f32 / 9.0);
                    sum += n * w;
                    weight += w;
                }
            }
            let d = (sum / weight - l) * (noise * 2.0).min(1.0);
            c = c.map(|v| v + d);
            l = dot(c, LUMA);
        }
        if colour > 0.0 {
            let (mut sum, mut weight) = ([0.0; 3], 0.0);
            let own = c.map(|v| v - l);
            for j in -3..=3 {
                for i in -3..=3 {
                    let n = self
                        .photo
                        .sample(1, uv[0] + i as f32 * 2.5 / self.photo.w as f32, uv[1] + j as f32 * 2.5 / self.photo.h as f32);
                    let nl = dot(n, LUMA);
                    let d = (nl - l) / 0.12;
                    let tint = n.map(|v| v - nl);
                    let e = sub(tint, own).map(|v| v / (0.06 + 0.24 * colour));
                    let w = exp(-d * d - dot(e, e) - (i * i + j * j) as f32 / 9.0);
                    sum = add(sum, tint.map(|v| v * w));
                    weight += w;
                }
            }
            if weight > 0.0 {
                c = mix(own, sum.map(|v| v / weight), (colour * 2.0).min(1.0)).map(|v| v + l);
            }
        }
        c
    }

    fn mask_at(&self, m: &Mask, uv: [f32; 2]) -> f32 {
        let p = [uv[0] * self.side[0], uv[1] * self.side[1]];
        let k = match &m.shape {
            Shape::Linear { from, to } => {
                let d = [to[0] - from[0], to[1] - from[1]];
                1.0 - smoothstep(
                    0.0,
                    1.0,
                    ((p[0] - from[0]) * d[0] + (p[1] - from[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-8),
                )
            }
            Shape::Radial { at, r, turn, feather } => {
                let d = [p[0] - at[0], p[1] - at[1]];
                let (s, c) = (sin(*turn), cos(*turn));
                let q = [(c * d[0] + s * d[1]) / r[0], (c * d[1] - s * d[0]) / r[1]];
                1.0 - smoothstep(1.0 - feather, 1.002, (q[0] * q[0] + q[1] * q[1]).sqrt())
            }
        };
        if m.invert {
            1.0 - k
        } else {
            k
        }
    }

    fn local(&self, s: &Surroundings, uv: [f32; 2], c: V3, texture: f32, clarity: f32, dehaze: f32) -> V3 {
        let (wide, fine) = (s.coarse.sample(uv[0], uv[1]), s.fine.sample(uv[0], uv[1]));
        let gain = self.photo.gain();
        let mut q = c.map(|v| v * gain);
        let i = dot(q, LUMA);
        let r1 = (i + 0.03) / ((fine[0] * i + fine[1]).max(0.0) + 0.03);
        let r2 = (i + 0.03) / ((wide[0] * i + wide[1]).max(0.0) + 0.03);
        if dehaze != 0.0 {
            let haze = (wide[2] * i + wide[3]).clamp(0.0, 1.0);
            if dehaze > 0.0 {
                let t = (1.0 - 0.9 * dehaze * haze).max(0.15);
                q = [0, 1, 2].map(|k| ((q[k] - s.air[k]) / t + s.air[k]).max(0.0));
            } else {
                q = mix(q, s.air, -dehaze * (0.25 + 0.5 * haze));
            }
        }
        let k1 = texture * if texture > 0.0 { 1.6 } else { 0.9 };
        let k2 = clarity * if clarity > 0.0 { 1.1 } else { 0.7 };
        let g = (pow(r1, k1) * pow(r2, k2)).clamp(0.25, 4.0);
        q.map(|v| v * g / gain)
    }

    fn pixel(&self, x: usize, y: usize) -> V3 {
        let (l, p) = (self.look, self.photo);
        let uv = [(x as f32 + 0.5) / p.w as f32, (y as f32 + 0.5) / p.h as f32];
        let (ix, iy) = (x as isize, y as isize);
        let s = p.at(ix, iy);
        let mut c = s;

        let mut a = l.main;
        for m in &l.masks {
            let k = self.mask_at(m, uv);
            for (v, d) in a.iter_mut().zip(&m.delta) {
                *v += d * k;
            }
        }
        for (i, v) in a.iter_mut().enumerate() {
            *v = v.clamp(if MASKED[i] == "sharpen" { 0.0 } else { -1.0 }, 1.0);
        }
        let [exposure, contrast, highlights, shadows, whites, blacks, temperature, tint, saturation, texture, clarity, dehaze, sharpen] = a;

        if l.noise > 0.0 || l.noise_colour > 0.0 {
            c = self.denoise(ix, iy, uv, c);
        }
        if sharpen > 0.0 {
            let blur = add(add(p.at(ix + 1, iy), p.at(ix - 1, iy)), add(p.at(ix, iy + 1), p.at(ix, iy - 1))).map(|v| v * 0.25);
            let mut edge = sub(s, blur);
            if l.noise > 0.0 {
                let k = smoothstep(0.0, 0.1 * l.noise, dot(edge, LUMA).abs());
                edge = edge.map(|v| v * k);
            }
            c = [0, 1, 2].map(|i| (c[i] + edge[i] * sharpen * 3.0).clamp(0.0, 1.0));
        }
        if let Some(around) = &self.around {
            c = self.local(around, uv, c, texture, clarity, dehaze);
        }

        // Exposure and white balance in linear light.
        let base = p.raw.unwrap_or(1.0);
        let gain = base * exp2(exposure * 2.0);
        let balance = [1.0 + temperature * 0.3 + tint * 0.1, 1.0 - tint * 0.2, 1.0 - temperature * 0.3 + tint * 0.1];
        c = [0, 1, 2].map(|i| pow((pow(c[i], 2.2) * gain * balance[i]).max(0.0), 1.0 / 2.2));

        // RAW keeps highlights above white. Less highlights pulls them back.
        if base > 1.0 && highlights < 0.0 {
            let (most, m) = (pow(base, 1.0 / 2.2), top(c));
            if m > 0.6 {
                let k = lerp(1.0, (0.6 + 0.4 * (m.min(most) - 0.6) / (most - 0.6)) / m, -highlights);
                c = c.map(|v| v * k);
            }
        }
        // The numbers of a sensor are flat.
        if p.raw.is_some() {
            c = c.map(|v| {
                let v = pow(v.clamp(0.0, 1.0), 1.75);
                v + 0.35 * v * v * (1.0 - v)
            });
        }

        // Tone.
        c = c.map(|v| pow(v.clamp(0.0, 1.0), 1.0 - l.brightness * 0.5));
        let y = dot(c, LUMA);
        let k = shadows * 0.45 * cube((1.0 - y).max(0.0));
        c = c.map(|v| v + k * if shadows > 0.0 { 1.0 } else { v * 2.0 });
        let k = highlights * 0.45 * cube(y);
        c = c.map(|v| v + k * if highlights < 0.0 { v.max(0.0) * 2.0 } else { 1.0 });
        let (white, black) = (1.0 - whites * 0.25, blacks * -0.15);
        let k = if contrast > 0.0 { 1.0 + contrast * 1.5 } else { 1.0 + contrast };
        c = c.map(|v| {
            let v = ((v - black) / (white - black) - 0.5) * k + 0.5;
            lerp(v, v * 0.82 + 0.12, l.fade).clamp(0.0, 1.0)
        });

        if let Some(t) = &l.curves {
            c = [0, 1, 2].map(|i| {
                let x = c[i] * 1023.0;
                let n = x.floor();
                lerp(t[n as usize][i], t[(n as usize + 1).min(1023)][i], x - n)
            });
        }

        // Colour.
        if let Some(m) = &l.mix {
            c = mixer(c, m);
        }
        let y = dot(c, LUMA);
        c = mix([y; 3], c, 1.0 + saturation);
        let sat = top(c) - low(c);
        c = mix([y; 3], c, 1.0 + l.vibrance * (1.0 - sat.clamp(0.0, 1.0)));
        if l.hue != 0.0 {
            c = hue_rotate(c, l.hue * std::f32::consts::PI);
        }
        if let Some(z) = &l.grade {
            c = c.map(|v| v.clamp(0.0, 1.0));
            let y = pow(dot(c, LUMA).clamp(0.0, 1.0), exp2(-l.balance));
            for (zone, w) in z.iter().zip([(1.0 - y) * (1.0 - y), 3.0 * y * (1.0 - y), y * y, 1.0]) {
                c = add(c, zone.map(|v| v * w));
            }
        }

        // Effects.
        let long = p.w.max(p.h) as f32;
        if l.vignette != 0.0 {
            let q = [(uv[0] - 0.5) * (p.w as f32 / long) * 2.0, (uv[1] - 0.5) * (p.h as f32 / long) * 2.0];
            let m = smoothstep(0.35, 1.25, (q[0] * q[0] + q[1] * q[1]).sqrt());
            c = c.map(|v| {
                if l.vignette > 0.0 {
                    v * (1.0 - m * l.vignette)
                } else {
                    lerp(v, 1.0, m * -l.vignette)
                }
            });
        }
        if l.grain > 0.0 {
            let g = (grain_noise(uv[0] * p.w as f32 / long * 1000.0, uv[1] * p.h as f32 / long * 1000.0) - 0.5) * l.grain * 0.4;
            c = c.map(|v| v + g);
        }
        c
    }
}

/// The finished picture as RGBA bytes.
pub fn draw<T: Sample>(photo: &Photo<T>, look: &Look) -> Vec<u8> {
    // Texture, clarity and dehaze: numbers 9 to 11.
    let local = std::iter::once(&look.main)
        .chain(look.masks.iter().map(|m| &m.delta))
        .any(|d| d[9..12].iter().any(|v| *v != 0.0));
    let aspect = photo.w as f64 / photo.h as f64;
    let d = Draw {
        photo,
        look,
        around: local.then(|| surroundings(photo)),
        side: [aspect.min(1.0) as f32, (1.0 / aspect).min(1.0) as f32],
    };
    let mut out = vec![0; photo.w * photo.h * 4];
    out.par_chunks_mut(photo.w * 4).enumerate().for_each(|(y, row)| {
        for (x, o) in row.chunks_exact_mut(4).enumerate() {
            let c = d.pixel(x, y);
            for i in 0..3 {
                o[i] = (c[i].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
            o[3] = photo.levels[0].2[(y * photo.w + x) * 4 + 3].byte();
        }
    });
    out
}
