//! Process 2: everything happens to light, in colours wider than any screen has.
//! Only at the end is it fitted to what a file can hold.
//!
//!   the file -> noise, sharpness, fringes -> light -> surroundings, haze -> white balance,
//!   exposure, highlights, shadows, vignette -> tone -> colour -> grain -> the file
use crate::frame::{shrink, Frame};
use crate::look::Shape;
use crate::look2::{Area, Curves, Look2, Mask2, Settings};
use crate::maps::lerp;
use crate::maps2::{around, stops, Around, Deep};
use aureliano_colour::{atan2, bend, between, cos, decode, dot, encode, exp, exp2, log2, pow, sin, smoothstep, times, Space, Tables, LUMA, M3, V3};
use rayon::prelude::*;
use std::f32::consts::PI;

/// Where each colour of the mixer is in Oklab, in degrees; the last is red again.
const HUES: [f32; 9] = [29.2, 56.0, 109.8, 142.5, 194.8, 264.1, 305.0, 328.4, 389.2];
/// Mid grey: contrast turns around it, and lost highlights are eased in above it.
const GREY: f32 = 0.18;
const PIVOT: f32 = 0.461_356;
/// What 100% of temperature and tint do to the eye's three colours, in stops:
/// 120 mired along the colours of a glowing body from D65, and 0.03 (Duv) across
/// them. In stops this is nearly a straight line, so a number in between is right too.
const WARM: V3 = [0.063, -0.053, -0.920];
const PINK: V3 = [0.078, -0.042, 0.375];

/// How the tone of one pixel is changed, after its light is.
struct Tone<'a> {
    white: f32,
    blacks: f32,
    contrast: f32,
    brightness: f32,
    fade: f32,
    /// The curves of the photo and of each mask, with the strength of that mask here.
    curves: &'a [(&'a Curves, f32)],
}

struct Draw<'a> {
    photo: &'a Deep,
    look: &'a Look2,
    frame: &'a Frame,
    around: Option<Around>,
    side: [f32; 2],
    /// Of the picture, in pixels.
    size: (f32, f32),
    /// Brightness weights of the photo's own colours, and the way out of them.
    luma: V3,
    from: M3,
    /// Only for RAW: to the colours it is developed in and back.
    develop: Option<[M3; 2]>,
    to_srgb: M3,
    from_srgb: M3,
    t: Tables,
}

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn top(c: V3) -> f32 {
    c[0].max(c[1]).max(c[2])
}
fn low(c: V3) -> f32 {
    c[0].min(c[1]).min(c[2])
}

impl Mask2 {
    /// uv: the place in the photo, 0 to 1. side: the photo in a measure that has 1
    /// for its longer side.
    pub(crate) fn strength(&self, uv: [f32; 2], side: [f32; 2]) -> f32 {
        let p = [uv[0] * side[0], uv[1] * side[1]];
        let k = match &self.area {
            Area::Painted(brush) => brush.at(uv),
            Area::Drawn(Shape::Linear { from, to }) => {
                let d = [to[0] - from[0], to[1] - from[1]];
                let t = ((p[0] - from[0]) * d[0] + (p[1] - from[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-8);
                1.0 - smoothstep(0.0, 1.0, t)
            }
            Area::Drawn(Shape::Radial { at, r, turn, feather }) => {
                let d = [p[0] - at[0], p[1] - at[1]];
                let (s, c) = (sin(*turn), sin(*turn + PI / 2.0));
                let q = [(c * d[0] + s * d[1]) / r[0], (c * d[1] - s * d[0]) / r[1]];
                1.0 - smoothstep(1.0 - feather, 1.002, (q[0] * q[0] + q[1] * q[1]).sqrt())
            }
        };
        if self.invert {
            1.0 - k
        } else {
            k
        }
    }
}
/// The change in stops for a place this bright (0 is white) with `head` stops
/// of room above it. Never so steep that light and dark swap places.
fn light_and_shade(x: f32, head: f32, highlights: f32, shadows: f32) -> f32 {
    let near = smoothstep(-1.6, 0.4, x - head);
    let h = smoothstep(-4.0, -0.8, x) * (1.0 - 0.6 * near) * if highlights < 0.0 { 1.5 } else { 0.9 };
    let s = (1.0 - smoothstep(-7.0, -1.2, x)) * if shadows > 0.0 { 2.2 } else { 1.8 };
    highlights * h + shadows * s
}

/// Light from a sensor is flat. This curve was fitted to files from seven cameras: to how
/// macOS shows them, and to the cameras' own JPEGs. Each colour gets its own, as in a camera.
fn develop(v: f32) -> f32 {
    let g = pow(encode(v.clamp(0.0, 1.0)), 1.33);
    decode(g + 0.7 * g * (1.0 - g)) + v.min(0.0)
}
/// The same with `develop` 1: for light that has the curve of video on it. Never to change.
fn develop_before(v: f32) -> f32 {
    let g = pow(encode(v.clamp(0.0, 1.0)), 1.75);
    decode(g + 0.35 * g * g * (1.0 - g)) + v.min(0.0)
}
/// The brightest colour becomes a and the darkest b. The third stays where it was
/// between them, so a colour does not turn into another one.
fn stretch(c: V3, a: f32, b: f32) -> V3 {
    let (hi, lo) = (top(c), low(c));
    if hi - lo < 1e-6 {
        return [a; 3];
    }
    c.map(|v| b + (a - b) * ((v - lo) / (hi - lo)))
}

impl Tone<'_> {
    /// Light above mid grey is eased in below the white.
    fn shoulder(&self, v: f32) -> f32 {
        if v > GREY {
            let s = (self.white - GREY) / (1.0 - GREY);
            GREY + (1.0 - GREY) * bend(((v - GREY) / (self.white - GREY)).min(1.0), s)
        } else {
            v
        }
    }
    /// One amount of light -> 0..1 on a screen.
    fn at(&self, light: f32) -> f32 {
        self.after(self.shoulder(light.max(0.0)))
    }
    /// The same for light that is below the white already.
    fn after(&self, v: f32) -> f32 {
        let mut g = encode(v);
        if self.blacks != 0.0 && g < PIVOT {
            let from = -self.blacks * 0.12;
            g = PIVOT - PIVOT * bend(((PIVOT - g) / (PIVOT - from)).min(1.0), (PIVOT - from) / PIVOT);
        }
        if self.contrast != 0.0 {
            let m = exp2(self.contrast);
            g = if g < PIVOT {
                PIVOT * bend(g / PIVOT, 1.0 / m)
            } else {
                PIVOT + (1.0 - PIVOT) * bend((g - PIVOT) / (1.0 - PIVOT), m)
            };
        }
        if self.brightness != 0.0 {
            g = bend(g, exp2(self.brightness * 1.4));
        }
        g = lerp(g, g * 0.82 + 0.12, self.fade);
        for (c, k) in self.curves {
            if let Some(t) = &c.all {
                g = lerp(g, table(g, |i| t[i]), *k);
            }
        }
        g
    }
    fn colour(&self, c: V3) -> V3 {
        let (hi, lo) = (top(c), low(c));
        // The strongest reds of P3 are just outside the wide colours: a little less
        // than nothing of another colour, which has to come out again.
        stretch(c, decode(self.at(hi)), decode(self.at(lo)) + lo.min(0.0))
    }
    /// The same for RAW, which is developed on the way.
    fn colour_raw(&self, c: V3, [to, back]: &[M3; 2], develop: fn(f32) -> f32) -> V3 {
        let c = stretch(c, self.shoulder(top(c)), self.shoulder(low(c)));
        let c = times(back, times(to, c).map(develop));
        if self.blacks == 0.0 && self.contrast == 0.0 && self.brightness == 0.0 && self.fade == 0.0 && self.curves.is_empty() {
            return c;
        }
        let (hi, lo) = (top(c), low(c));
        stretch(c, decode(self.after(hi.max(0.0))), decode(self.after(lo.max(0.0))) + lo.min(0.0))
    }
}

fn table(v: f32, at: impl Fn(usize) -> f32) -> f32 {
    let x = v.clamp(0.0, 1.0) * 1023.0;
    let n = x.floor();
    lerp(at(n as usize), at((n as usize + 1).min(1023)), x - n)
}

fn hash(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(1_664_525).wrapping_add(y.wrapping_mul(1_013_904_223));
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    h as f32 / 4_294_967_295.0
}
/// Smooth random numbers, -1 to 1. Tied to the photo, so any size has the same grain.
fn cloud(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let f = [x - ix, y - iy].map(|f| f * f * (3.0 - 2.0 * f));
    let (u, v) = ((ix as i32 + 65536) as u32, (iy as i32 + 65536) as u32);
    let (a, b) = (lerp(hash(u, v), hash(u + 1, v), f[0]), lerp(hash(u, v + 1), hash(u + 1, v + 1), f[0]));
    lerp(a, b, f[1]) * 2.0 - 1.0
}

impl Draw<'_> {
    /// Places that look alike are averaged: a place is a pixel and its four neighbours.
    fn denoise(&self, x: isize, y: isize, uv: [f32; 2], mut c: V3, noise: f32, colour: f32) -> V3 {
        let bright = |x: isize, y: isize| dot(self.photo.at(x, y), self.luma);
        let mut l = dot(c, self.luma);
        if noise > 0.0 {
            const PLUS: [(isize, isize); 5] = [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)];
            let own = PLUS.map(|(i, j)| bright(x + i, y + j));
            let alike = 0.012 + 0.085 * noise;
            let (mut sum, mut weight) = (0.0, 0.0);
            for j in -3..=3isize {
                for i in -3..=3isize {
                    let there = PLUS.map(|(a, b)| bright(x + i + a, y + j + b));
                    let d = (0..5).map(|k| (there[k] - own[k]) * (there[k] - own[k])).sum::<f32>() / 5.0;
                    // Two noisy places differ by twice the noise, even when alike.
                    let w = exp(-(d - alike * alike * 0.35).max(0.0) / (alike * alike) - (i * i + j * j) as f32 / 14.0);
                    sum += there[0] * w;
                    weight += w;
                }
            }
            let d = (sum / weight - l) * (noise * 2.0).min(1.0);
            c = c.map(|v| v + d);
            l += d;
        }
        if colour > 0.0 {
            let (mut sum, mut weight) = ([0.0; 3], 0.0);
            let own = c.map(|v| v - l);
            for j in -3..=3 {
                for i in -3..=3 {
                    let n = self
                        .photo
                        .half(uv[0] + i as f32 * 2.5 / self.photo.w as f32, uv[1] + j as f32 * 2.5 / self.photo.h as f32);
                    let nl = dot(n, self.luma);
                    let d = (nl - l) / 0.12;
                    let tint = n.map(|v| v - nl);
                    let e = sub(tint, own).map(|v| v / (0.06 + 0.24 * colour));
                    let w = exp(-d * d - dot(e, e) - (i * i + j * j) as f32 / 9.0);
                    sum = add(sum, tint.map(|v| v * w));
                    weight += w;
                }
            }
            if weight > 1e-6 {
                let k = (colour * 2.0).min(1.0);
                c = [0, 1, 2].map(|i| lerp(own[i], sum[i] / weight, k) + l);
            }
        }
        c
    }

    /// Only brightness, and it stays between its neighbours, or nearly: no halos.
    fn sharpen(&self, x: isize, y: isize, c: V3, amount: f32, noise: f32) -> V3 {
        const W: [f32; 3] = [0.375, 0.25, 0.0625];
        let l = dot(c, self.luma);
        let (mut blur, mut lo, mut hi) = (0.0, l, l);
        for j in -2..=2isize {
            for i in -2..=2isize {
                let n = dot(self.photo.at(x + i, y + j), self.luma);
                blur += n * W[i.unsigned_abs()] * W[j.unsigned_abs()];
                if i.abs() + j.abs() == 1 {
                    (lo, hi) = (lo.min(n), hi.max(n));
                }
            }
        }
        let d = l - blur;
        // Faint differences are noise more often than they are detail.
        let k = smoothstep(0.0, 0.006 + 0.05 * noise, d.abs());
        let room = 0.015 + 0.1 * (hi - lo);
        let to = (l + d * k * amount * 2.4).clamp(lo - room, hi + room);
        c.map(|v| (v + to - l).max(0.0))
    }

    /// Purple and green that a lens leaves beside hard edges.
    fn defringe(&self, x: isize, y: isize, mut c: V3) -> V3 {
        let (mut lo, mut hi) = (1f32, 0f32);
        for i in 0..16u8 {
            let (turn, r) = (f32::from(i) * PI / 4.0, if i < 8 { 2.0 } else { 5.0 });
            let l = self.photo.beside(x as f32 + 0.5 + cos(turn) * r, y as f32 + 0.5 + sin(turn) * r);
            let l = dot(l, self.luma);
            (lo, hi) = (lo.min(l), hi.max(l));
        }
        let edge = smoothstep(0.12, 0.4, hi - lo);
        let purple = (c[0].min(c[2]) - c[1]).max(0.0) * edge * self.frame.lens.purple;
        c[0] -= purple;
        c[2] -= purple;
        c[1] -= (c[1] - c[0].max(c[2])).max(0.0) * edge * self.frame.lens.green;
        c
    }

    /// The settings at a place of the photo, with what the masks add there.
    fn settings(&self, uv: [f32; 2]) -> (Settings, Vec<(&Curves, f32)>) {
        let look = self.look;
        let mut own = look.main.clone();
        let mut curves: Vec<(&Curves, f32)> = look.curves.iter().map(|c| (c, 1.0)).collect();
        for m in &look.masks {
            let k = m.strength(uv, self.side);
            if k > 0.0 {
                own.add(&m.delta, k);
                curves.extend(m.curves.iter().map(|c| (c, k)));
            }
        }
        if !look.masks.is_empty() {
            own.limit();
        }
        (own, curves)
    }

    /// Detail, in the file's own numbers: there noise is about as strong everywhere.
    fn detail(&self, ix: isize, iy: isize, uv: [f32; 2], a: &Settings) -> V3 {
        let mut c = self.photo.at(ix, iy);
        if a.noise > 0.0 || a.noise_colour > 0.0 {
            c = self.denoise(ix, iy, uv, c, a.noise, a.noise_colour);
        }
        if a.sharpen > 0.0 {
            c = self.sharpen(ix, iy, c, a.sharpen, a.noise);
        }
        if self.frame.lens.purple > 0.0 || self.frame.lens.green > 0.0 {
            c = self.defringe(ix, iy, c);
        }
        c
    }

    /// The middle of a pixel of the photo, 0..1.
    fn middle(&self, x: isize, y: isize) -> [f32; 2] {
        [(x as f32 + 0.5) / self.photo.w as f32, (y as f32 + 0.5) / self.photo.h as f32]
    }

    /// uv: the place in the photo, for the masks and what is around it. at: the
    /// place in the picture, for what belongs to that: the vignette and the grain.
    fn finish(&self, c: V3, uv: [f32; 2], at: [f32; 2], a: &Settings, curves: &[(&Curves, f32)]) -> V3 {
        let look = self.look;
        let mut c = times(&self.from, self.photo.light(c.map(|v| v.max(0.0))));

        // Light. A colour can be a little below 0 here, see Tone::colour.
        let gain = a.exposure * 2.0;
        // Stops between the white of a screen and the brightest there is. For RAW that is
        // where the sensor is full, so nothing it saw is cut off. With `develop` 1, a part of it.
        let room = if self.photo.develop > 1 { 1.0 } else { 0.6 };
        let head = gain.max(0.0) + self.photo.raw.map_or(0.0, |base| log2(base) * room);
        let mut ev = gain;
        if let Some(s) = &self.around {
            let (fine, wide) = (s.fine.sample(uv[0], uv[1]), s.coarse.sample(uv[0], uv[1]));
            let own = stops(dot(c, LUMA));
            let base = wide[0] * own + wide[1];
            if a.dehaze != 0.0 {
                let haze = (wide[2] * own + wide[3]).clamp(0.0, 1.0);
                c = if a.dehaze > 0.0 {
                    let t = (1.0 - 0.92 * a.dehaze * haze).max(0.12);
                    [0, 1, 2].map(|k| ((c[k] - s.air[k]) / t + s.air[k]).max(0.0))
                } else {
                    [0, 1, 2].map(|k| lerp(c[k], s.air[k], -a.dehaze * (0.15 + 0.45 * haze)))
                };
            }
            let small = (own - fine[0] * own - fine[1]).clamp(-2.0, 2.0);
            let large = (own - base).clamp(-2.0, 2.0);
            // Less in the deepest shadows, where it is mostly noise.
            let calm = smoothstep(-9.5, -5.0, base);
            ev += calm * (small * a.texture * if a.texture > 0.0 { 1.3 } else { 0.85 } + large * a.clarity * if a.clarity > 0.0 { 0.7 } else { 0.6 });
            ev += light_and_shade(base + gain, head, a.highlights, a.shadows);
        }
        if self.frame.lens.corners != 0.0 {
            ev += self.frame.lens.corners * 1.5 * self.frame.out_there(uv);
        }
        if look.vignette != 0.0 {
            let (w, h) = self.size;
            let long = w.max(h);
            let q = [(at[0] - 0.5) * (w / long) * 2.0, (at[1] - 0.5) * (h / long) * 2.0];
            let m = smoothstep(0.25, 1.35, (q[0] * q[0] + q[1] * q[1]).sqrt());
            ev -= look.vignette * m * if look.vignette > 0.0 { 3.0 } else { 2.0 };
        }
        if a.light != [0.0; 3] {
            let eye = times(&self.t.lamp, c);
            c = times(&self.t.lamp_back, [0, 1, 2].map(|i| eye[i] * exp2(a.light[i])));
        }
        if a.temperature != 0.0 || a.tint != 0.0 {
            let eye = times(&self.t.cones, c);
            c = times(&self.t.cones_back, [0, 1, 2].map(|i| eye[i] * exp2(a.temperature * WARM[i] + a.tint * PINK[i])));
        }
        if ev != 0.0 {
            let k = exp2(ev);
            c = c.map(|v| v * k);
        }

        // Tone: from here on 1 is the white of a screen.
        let tone = Tone {
            white: exp2(head - a.whites),
            blacks: a.blacks,
            contrast: a.contrast,
            brightness: a.brightness,
            fade: a.fade,
            curves,
        };
        c = match &self.develop {
            None => tone.colour(c),
            Some(ways) => tone.colour_raw(c, ways, if self.photo.develop > 1 { develop } else { develop_before }),
        };
        // The red, green and blue that people know, sRGB's: in the wide ones, more
        // green would also take red away. What is outside them stays outside.
        if curves.iter().any(|(own, _)| own.each.is_some()) {
            c = times(&self.to_srgb, c);
            for (own, k) in curves {
                if let Some(t) = &own.each {
                    c = [0, 1, 2].map(|i| {
                        let g = encode(c[i].clamp(0.0, 1.0));
                        c[i] + decode(lerp(g, table(g, |n| t[n][i]), *k)) - decode(g)
                    });
                }
            }
            c = times(&self.from_srgb, c);
        }
        if a.recolours() {
            c = self.colour(c, a, at);
        }
        self.fit(c)
    }

    /// Colour, in steps that look equally large.
    fn colour(&self, c: V3, look: &Settings, uv: [f32; 2]) -> V3 {
        let [mut l, mut a, mut b] = self.t.lab(c);
        let strength = (a * a + b * b).sqrt();
        if strength > 1e-5 {
            let hue = atan2(b, a) * 180.0 / PI;
            let hue = if hue < HUES[0] { hue + 360.0 } else { hue };
            let (mut turn, mut more) = (look.hue * 180.0, 1.0 + look.saturation);
            if look.mix != [[0.0; 3]; 8] {
                let mix = &look.mix;
                let i = (0..7).find(|i| hue < HUES[i + 1]).unwrap_or(7);
                let k = smoothstep(HUES[i], HUES[i + 1], hue);
                let [h, s, v] = [0, 1, 2].map(|n| lerp(mix[i][n], mix[(i + 1) % 8][n], k));
                turn += h * 35.0;
                more *= 1.0 + s;
                l *= exp2(v * 0.7 * smoothstep(0.0, 0.1, strength));
            }
            if look.vibrance != 0.0 {
                // Colours that are strong already, and skin, get less of it.
                let skin = 1.0 - 0.5 * (1.0 - smoothstep(15.0, 40.0, (hue - 55.0).abs()));
                more *= 1.0 + look.vibrance * (1.0 - smoothstep(0.05, 0.3, strength)) * if look.vibrance > 0.0 { skin } else { 1.0 };
            }
            if turn != 0.0 {
                let (s, c) = (sin(turn * PI / 180.0), sin(turn * PI / 180.0 + PI / 2.0));
                (a, b) = (a * c - b * s, a * s + b * c);
            }
            (a, b) = (a * more, b * more);
        }
        if look.zones != [[0.0; 3]; 4] {
            let y = pow(l.clamp(0.0, 1.0), exp2(-look.balance));
            for (z, w) in look.zones.iter().zip([(1.0 - y) * (1.0 - y), 2.6 * y * (1.0 - y), y * y, 1.0]) {
                a += z[0] * w;
                b += z[1] * w;
                l += z[2] * w;
            }
        }
        if look.grain > 0.0 {
            let (w, h) = self.size;
            let at = [uv[0] * w / w.max(h), uv[1] * h / w.max(h)];
            let g = 0.62 * cloud(at[0] * 1100.0, at[1] * 1100.0) + 0.5 * cloud(at[0] * 2300.0 + 17.0, at[1] * 2300.0 + 31.0);
            // As in film: strongest in the middle, none in pure black and white.
            l += g * look.grain * 0.2 * 2.0 * (l.clamp(0.0, 1.0) * (1.0 - l.clamp(0.0, 1.0))).sqrt();
        }
        self.t.light([l.clamp(0.0, 1.0), a, b])
    }

    /// To the colours of the file. One that does not fit gets weaker until it
    /// does, and keeps its brightness and kind.
    fn fit(&self, c: V3) -> V3 {
        const NEAR: f32 = 0.0005;
        let fits = |c: V3| low(c) >= -NEAR && top(c) <= 1.0 + NEAR;
        let mut o = times(&self.t.out, c);
        if !fits(o) {
            let [l, a, b] = self.t.lab(c);
            if l >= 1.0 {
                return [1.0; 3];
            }
            let (mut good, mut bad) = (0.0, 1.0);
            for _ in 0..12 {
                let k = (good + bad) * 0.5;
                if fits(times(&self.t.out, self.t.light([l, a * k, b * k]))) {
                    good = k;
                } else {
                    bad = k;
                }
            }
            o = times(&self.t.out, self.t.light([l, a * good, b * good]));
        }
        o.map(|v| encode(v.clamp(0.0, 1.0)))
    }
}

/// The finished picture, RGBA, in the colours of `out`.
pub fn draw(photo: &Deep, look: &Look2, out: Space) -> Vec<[u16; 4]> {
    draw_framed(photo, look, &Frame::whole(photo.w, photo.h), out)
}

/// The same, turned, cropped and made smaller. Its size is `frame.out`.
pub fn draw_framed(photo: &Deep, look: &Look2, frame: &Frame, out: Space) -> Vec<[u16; 4]> {
    let local = std::iter::once(&look.main)
        .chain(look.masks.iter().map(|m| &m.delta))
        .any(Settings::looks_around);
    let aspect = photo.w as f64 / photo.h as f64;
    let d = Draw {
        photo,
        look,
        frame,
        around: local.then(|| around(photo)),
        size: (frame.w as f32, frame.h as f32),
        side: [aspect.min(1.0) as f32, (1.0 / aspect).min(1.0) as f32],
        luma: photo.space.luma(),
        from: between(photo.space, Space::Wide),
        develop: photo.raw.map(|_| [between(Space::Wide, Space::P3), between(Space::P3, Space::Wide)]),
        to_srgb: between(Space::Wide, Space::Srgb),
        from_srgb: between(Space::Srgb, Space::Wide),
        t: Tables::new(out),
    };
    let store = |c: V3, a: u16| {
        let [r, g, b] = c.map(|v| (v * 65535.0 + 0.5) as u16);
        [r, g, b, a]
    };
    // Noise and sharpness are about the pixels of the photo itself: they come first.
    let settings = std::iter::once(&look.main).chain(look.masks.iter().map(|m| &m.delta));
    let fringes = frame.lens.purple > 0.0 || frame.lens.green > 0.0;
    let detail = fringes || settings.into_iter().any(|s| s.noise > 0.0 || s.noise_colour > 0.0 || s.sharpen > 0.0);
    let ready = (detail && !frame.exact()).then(|| {
        let mut px = vec![[0; 4]; photo.w * photo.h];
        px.par_chunks_mut(photo.w).enumerate().for_each(|(y, row)| {
            for (x, o) in row.iter_mut().enumerate() {
                let (ix, iy) = (x as isize, y as isize);
                let uv = d.middle(ix, iy);
                *o = store(d.detail(ix, iy, uv, &d.settings(uv).0).map(|v| v.clamp(0.0, 1.0)), photo.alpha(x, y));
            }
        });
        px
    });
    let from = ready.as_deref().unwrap_or(photo.pixels());

    let mut px = vec![[0; 4]; frame.w * frame.h];
    px.par_chunks_mut(frame.w).enumerate().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            let at = [(x as f32 + 0.5) / frame.w as f32, (y as f32 + 0.5) / frame.h as f32];
            if frame.exact() {
                let [ix, iy] = frame.pixel(x, y);
                let uv = d.middle(ix, iy);
                let (a, curves) = d.settings(uv);
                *o = store(d.finish(d.detail(ix, iy, uv, &a), uv, at, &a, &curves), photo.alpha(ix as usize, iy as usize));
                continue;
            }
            let [u, v] = frame.place(x, y);
            // A hair outside is a rounding error; further out there is nothing.
            if !(-1e-5..=1.0 + 1e-5).contains(&u) || !(-1e-5..=1.0 + 1e-5).contains(&v) {
                continue;
            }
            let [r, g, b, alpha] = Deep::between(from, photo.w, photo.h, u * photo.w as f64, v * photo.h as f64);
            let uv = [u as f32, v as f32];
            let (a, curves) = d.settings(uv);
            *o = store(d.finish([r, g, b], uv, at, &a, &curves), (alpha * 65535.0 + 0.5) as u16);
        }
    });
    if frame.out == (frame.w, frame.h) {
        return px;
    }
    shrink(&px, frame.w, frame.h, frame.out.0, frame.out.1)
}
