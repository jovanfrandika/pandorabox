//! A photo file -> upright pixels: in sRGB with 8 bits per colour, as a browser
//! gives them, or with every colour and all 16 bits it has.
use crate::exif::Exif;
use crate::raw::{self, Opened};
use aureliano_colour::{encode, from_d50, Space};
use moxcms::{ColorProfile, DataColorSpace, Layout, ToneReprCurve, TransformOptions};
use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

/// The same limits as the app on a computer.
pub const MAX_BYTES: u64 = 200 * 1024 * 1024;
pub const MAX_PIXELS: usize = 64_000_000;

pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
    pub exif: Option<Exif>,
}

/// 16 bits per colour with the sRGB curve, in the colours of `space`. That one
/// holds every colour of the file.
pub struct DeepPicture {
    pub w: usize,
    pub h: usize,
    pub space: Space,
    pub rgba: Vec<[u16; 4]>,
    pub exif: Option<Exif>,
    /// The size of the photo itself. The largest RAW photos are made smaller.
    pub original: (usize, usize),
    /// For RAW, how much brighter it starts. Its pixels have another curve, which `develop` says.
    pub raw: Option<f32>,
    /// 2 when RAW is kept as plain light, else 1. As in a manifest.
    pub develop: u8,
    /// What someone should know about how it was opened.
    pub note: Option<&'static str>,
}
impl DeepPicture {
    /// What the formulas of a look can use.
    pub fn facts(&self) -> serde_json::Value {
        let mut f = Exif::facts(self.exif.as_ref(), self.original.0, self.original.1);
        f["raw"] = self.raw.is_some().into();
        f
    }
}

pub(crate) const UNKNOWN: &str = "This kind of photo cannot be opened here yet. Use a JPEG, PNG or RAW photo.";
pub(crate) const DAMAGED: &str = "The photo could not be opened. It may be damaged.";

pub(crate) fn check(w: usize, h: usize) -> Result<(), String> {
    match w.checked_mul(h) {
        Some(1..=MAX_PIXELS) => Ok(()),
        _ => Err(format!("The photo is too large. The limit is {} million pixels.", MAX_PIXELS / 1_000_000)),
    }
}

/// For process 1. RAW has too little left in 8 bits: `open_raw` is for that.
pub fn open(bytes: &[u8]) -> Result<Picture, String> {
    if raw::is_raw(bytes) {
        return match raw::open(bytes, Space::Srgb, 1)? {
            Opened::Picture(_) => Err("A RAW photo does not fit in 8 bits.".into()),
            Opened::Preview(jpeg, how) => {
                let p = open(&jpeg)?;
                let (w, h, rgba) = upright(p.w, p.h, p.rgba.as_chunks::<4>().0.to_vec(), how);
                Ok(Picture {
                    w,
                    h,
                    rgba: rgba.into_flattened(),
                    exif: p.exif,
                })
            }
        };
    }
    let (w, h, px, icc, exif) = decode(bytes, false)?;
    let mut rgba: Vec<u8> = px.as_flattened().iter().map(|v| (v >> 8) as u8).collect();
    drop(px);
    if let Some(icc) = icc {
        to_srgb(&mut rgba, &icc);
    }
    let exif = exif.as_deref().and_then(Exif::read);
    let (w, h, rgba) = upright(
        w,
        h,
        rgba.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect(),
        exif.as_ref().map_or(1, Exif::orientation),
    );
    Ok(Picture {
        w,
        h,
        rgba: rgba.into_flattened(),
        exif,
    })
}

/// For process 2. develop: how a RAW photo starts, 1 or 2, as in a manifest.
pub fn open_deep(bytes: &[u8], develop: u8) -> Result<DeepPicture, String> {
    if raw::is_raw(bytes) {
        return open_raw(bytes, Space::Wide, develop);
    }
    let (w, h, mut px, icc, exif) = decode(bytes, true)?;
    let space = icc.map_or(Space::Srgb, |icc| keep_colours(&mut px, &icc));
    let exif = exif.as_deref().and_then(Exif::read);
    let (w, h, rgba) = upright(w, h, px, exif.as_ref().map_or(1, Exif::orientation));
    Ok(DeepPicture {
        w,
        h,
        space,
        rgba,
        exif,
        original: (w, h),
        raw: None,
        develop: 1,
        note: None,
    })
}

/// A RAW photo, in the colours of `space`: Wide for process 2, Srgb for process 1, which
/// has no `develop`.
/// When a camera packs its sensor in an unknown way, the JPEG it put beside it is
/// opened, as in the app.
pub fn open_raw(bytes: &[u8], space: Space, develop: u8) -> Result<DeepPicture, String> {
    match raw::open(bytes, space, develop)? {
        Opened::Picture(p) => Ok(p),
        Opened::Preview(jpeg, how) => {
            let mut p = open_deep(&jpeg, develop)?;
            (p.w, p.h, p.rgba) = upright(p.w, p.h, p.rgba, how);
            p.original = (p.w, p.h);
            p.note = Some("This RAW photo could not be read, so the JPEG inside it was opened instead.");
            Ok(p)
        }
    }
}

type Decoded = (usize, usize, Vec<[u16; 4]>, Option<Vec<u8>>, Option<Vec<u8>>);

/// 8 bits become 16 so that dividing by 257 gives them back.
fn decode(bytes: &[u8], deep: bool) -> Result<Decoded, String> {
    match bytes {
        [0xff, 0xd8, 0xff, ..] => jpeg(bytes),
        [0x89, b'P', b'N', b'G', ..] => png(bytes, deep),
        _ => Err(UNKNOWN.into()),
    }
}
fn widen(px: &[u8]) -> Vec<[u16; 4]> {
    px.chunks_exact(4).map(|p| [0, 1, 2, 3].map(|c| u16::from(p[c]) * 257)).collect()
}

fn options() -> DecoderOptions {
    DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGBA)
        .set_max_width(65_535)
        .set_max_height(65_535)
}

fn jpeg(bytes: &[u8]) -> Result<Decoded, String> {
    let mut d = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options());
    d.decode_headers().map_err(|_| DAMAGED)?;
    let (w, h) = d.dimensions().ok_or(DAMAGED)?;
    check(w, h)?;
    if d.input_colorspace().is_some_and(|c| matches!(c, ColorSpace::CMYK | ColorSpace::YCCK)) {
        return Err("This is a CMYK photo, made for printing. Save it as RGB first.".into());
    }
    let rgba = d.decode().map_err(|_| DAMAGED)?;
    if rgba.len() != w * h * 4 {
        return Err(DAMAGED.into());
    }
    Ok((w, h, widen(&rgba), d.icc_profile(), jpeg_exif(bytes).map(<[u8]>::to_vec)))
}

/// The TIFF block of the first EXIF segment.
pub(crate) fn jpeg_exif(b: &[u8]) -> Option<&[u8]> {
    let mut at = 2;
    loop {
        match b.get(at..at + 4)? {
            [0xff, 0xff, ..] => at += 1,
            [0xff, 0xda | 0xd9, ..] => return None,
            [0xff, kind, hi, lo] => {
                let segment = b.get(at + 4..at + 2 + usize::from(u16::from_be_bytes([*hi, *lo])))?;
                if let Some(x) = segment.strip_prefix(b"Exif\0\0").filter(|_| *kind == 0xe1) {
                    return Some(x);
                }
                at += 4 + segment.len();
            }
            _ => return None,
        }
    }
}

fn png(bytes: &[u8], deep: bool) -> Result<Decoded, String> {
    let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
    d.set_transformations(if deep {
        png::Transformations::EXPAND | png::Transformations::ALPHA
    } else {
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA
    });
    let mut r = d.read_info().map_err(|_| DAMAGED)?;
    let (w, h) = (r.info().width as usize, r.info().height as usize);
    check(w, h)?;
    let mut buf = vec![0; r.output_buffer_size().ok_or(DAMAGED)?];
    let info = r.next_frame(&mut buf).map_err(|_| DAMAGED)?;
    buf.truncate(info.buffer_size());
    let all: Vec<u16> = if info.bit_depth == png::BitDepth::Sixteen {
        buf.chunks_exact(2).map(|b| u16::from_be_bytes([b[0], b[1]])).collect()
    } else {
        buf.iter().map(|v| u16::from(*v) * 257).collect()
    };
    drop(buf);
    let rgba = match info.color_type {
        png::ColorType::Rgba => all.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect(),
        png::ColorType::GrayscaleAlpha => all.chunks_exact(2).map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        _ => return Err(DAMAGED.into()),
    };
    // It can come after the pixels.
    let _ = r.finish();
    let icc = r.info().icc_profile.as_ref().filter(|_| r.info().srgb.is_none()).map(|c| c.to_vec());
    Ok((w, h, rgba, icc, r.info().exif_metadata.as_ref().map(|c| c.to_vec())))
}

/// Phones save in a larger colour space. A profile that cannot be used is left out, as browsers do.
fn to_srgb(rgba: &mut [u8], icc: &[u8]) {
    let Ok(from) = ColorProfile::new_from_slice(icc) else { return };
    let Ok(t) = from.create_transform_8bit(
        Layout::Rgba,
        &ColorProfile::new_srgb(),
        Layout::Rgba,
        TransformOptions {
            prefer_fixed_point: false,
            ..TransformOptions::default()
        },
    ) else {
        return;
    };
    let mut row = vec![];
    for part in rgba.chunks_mut(4 * 65_536) {
        row.clear();
        row.extend_from_slice(part);
        if t.transform(&row, part).is_err() {
            return;
        }
    }
}

/// One curve of a profile, as a table from 16 bits to light.
fn light(t: &ToneReprCurve) -> Option<Vec<f64>> {
    let f: Box<dyn Fn(f64) -> f64> = match t {
        ToneReprCurve::Lut(l) if l.is_empty() => Box::new(|x| x),
        ToneReprCurve::Lut(l) if l.len() == 1 => {
            let g = f64::from(l[0]) / 256.0;
            Box::new(move |x| aureliano_colour::power(x, g))
        }
        ToneReprCurve::Lut(l) => Box::new(move |x| {
            let at = x * (l.len() - 1) as f64;
            let i = (at as usize).min(l.len() - 2);
            (f64::from(l[i]) + (f64::from(l[i + 1]) - f64::from(l[i])) * (at - i as f64)) / 65535.0
        }),
        ToneReprCurve::Parametric(p) => {
            let p: Vec<f64> = p.iter().map(|v| f64::from(*v)).collect();
            // g a b c d e f: (a x + b)^g + e from d on, c x + f before it.
            let [g, a, b, c, d, e, f] = match p[..] {
                [g] => [g, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                [g, a, b] => [g, a, b, 0.0, -b / a, 0.0, 0.0],
                [g, a, b, c] => [g, a, b, 0.0, -b / a, c, c],
                [g, a, b, c, d] => [g, a, b, c, d, 0.0, 0.0],
                [g, a, b, c, d, e, f] => [g, a, b, c, d, e, f],
                _ => return None,
            };
            Box::new(move |x| {
                if x >= d {
                    aureliano_colour::power((a * x + b).max(0.0), g) + e
                } else {
                    c * x + f
                }
            })
        }
    };
    let out: Vec<f64> = (0..=65535).map(|i| f(f64::from(i) / 65535.0).clamp(0.0, 1.0)).collect();
    out.iter().all(|v| v.is_finite()).then_some(out)
}

/// Pixels of a file with this profile, without losing a colour. sRGB and P3 stay
/// as they are, anything else goes to the wide colours. A profile that cannot be
/// used is left out, as browsers do.
fn keep_colours(px: &mut [[u16; 4]], icc: &[u8]) -> Space {
    let Ok(from) = ColorProfile::new_from_slice(icc) else { return Space::Srgb };
    let curves = [&from.red_trc, &from.green_trc, &from.blue_trc].map(|t| t.as_ref().and_then(light));
    let simple = from.color_space == DataColorSpace::Rgb && from.lut_a_to_b_perceptual.is_none() && from.lut_a_to_b_colorimetric.is_none();
    let ([Some(r), Some(g), Some(b)], true) = (curves, simple) else {
        // Rare: a profile that is a big table, or for greys. To sRGB, then.
        let mut rgba: Vec<u8> = px.as_flattened().iter().map(|v| (v >> 8) as u8).collect();
        to_srgb(&mut rgba, icc);
        px.iter_mut().zip(widen(&rgba)).for_each(|(p, q)| *p = q);
        return Space::Srgb;
    };
    let c = [from.red_colorant, from.green_colorant, from.blue_colorant];
    let own = [c.map(|c| c.x), c.map(|c| c.y), c.map(|c| c.z)];
    let usual = [&r, &g, &b]
        .iter()
        .all(|t| (0..=64).map(|i| i * 1023).all(|i| (encode(t[i] as f32) - i as f32 / 65535.0).abs() < 0.002));
    let is = |x: [f64; 3], y: [f64; 3]| {
        let far = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).any(|(a, b)| (a - b).abs() > 0.002);
        usual && !far(own[0], x) && !far(own[1], y)
    };
    if is([0.4361, 0.3851, 0.1431], [0.2225, 0.7169, 0.0606]) {
        return Space::Srgb;
    }
    if is([0.5151, 0.2920, 0.1571], [0.2412, 0.6922, 0.0666]) {
        return Space::P3;
    }
    let to = from_d50();
    let m = [0, 1, 2].map(|i| [0, 1, 2].map(|j| (0..3).map(|k| to[i][k] * own[k][j]).sum::<f64>()));
    for p in px {
        let l = [r[usize::from(p[0])], g[usize::from(p[1])], b[usize::from(p[2])]];
        for i in 0..3 {
            let v = m[i][0] * l[0] + m[i][1] * l[1] + m[i][2] * l[2];
            p[i] = (encode(v.clamp(0.0, 1.0) as f32) * 65535.0 + 0.5) as u16;
        }
    }
    Space::Wide
}

/// EXIF's eight ways to hold a camera.
pub(crate) fn upright<T: Copy>(w: usize, h: usize, px: Vec<T>, how: u8) -> (usize, usize, Vec<T>) {
    if !(2..=8).contains(&how) {
        return (w, h, px);
    }
    let (nw, nh) = if how >= 5 { (h, w) } else { (w, h) };
    let turned = (0..px.len()).map(|i| {
        let (x, y) = (i % nw, i / nw);
        let (sx, sy) = match how {
            2 => (w - 1 - x, y),
            3 => (w - 1 - x, h - 1 - y),
            4 => (x, h - 1 - y),
            5 => (y, x),
            6 => (y, h - 1 - x),
            7 => (w - 1 - y, h - 1 - x),
            _ => (w - 1 - y, x),
        };
        px[sy * w + sx]
    });
    (nw, nh, turned.collect())
}

/// Only the size of a picture, for tests and lists.
pub fn read_size(bytes: &[u8]) -> Result<(usize, usize), String> {
    open(bytes).map(|p| (p.w, p.h))
}

#[cfg(test)]
mod tests {
    use super::upright;
    #[test]
    fn every_way_to_hold_a_camera() {
        // a b c / d e f, one letter per pixel
        let px = b"abcdef".to_vec();
        for (how, w, want) in [
            (1, 3, "abcdef"),
            (2, 3, "cbafed"),
            (3, 3, "fedcba"),
            (4, 3, "defabc"),
            (5, 2, "adbecf"),
            (6, 2, "daebfc"),
            (7, 2, "fcebda"),
            (8, 2, "cfbead"),
            (9, 3, "abcdef"),
        ] {
            let (nw, _, out) = upright(3, 2, px.clone(), how);
            let got: String = out.iter().map(|p| *p as char).collect();
            assert_eq!((nw, got.as_str()), (w, want), "{how}");
        }
    }
}
