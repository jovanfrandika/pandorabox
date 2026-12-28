//! A photo file -> upright pixels in sRGB, 8 bits per colour, as a browser gives them.
use crate::exif::Exif;
use moxcms::{ColorProfile, Layout, TransformOptions};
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

const DAMAGED: &str = "The photo could not be opened. It may be damaged.";

fn check(w: usize, h: usize) -> Result<(), String> {
    match w.checked_mul(h) {
        Some(1..=MAX_PIXELS) => Ok(()),
        _ => Err(format!("The photo is too large. The limit is {} million pixels.", MAX_PIXELS / 1_000_000)),
    }
}

pub fn open(bytes: &[u8]) -> Result<Picture, String> {
    let (w, h, mut rgba, icc, exif) = match bytes {
        [0xff, 0xd8, 0xff, ..] => jpeg(bytes)?,
        [0x89, b'P', b'N', b'G', ..] => png(bytes)?,
        _ => return Err("This kind of photo cannot be opened here yet. Use a JPEG or PNG.".into()),
    };
    if let Some(icc) = icc {
        to_srgb(&mut rgba, &icc);
    }
    let exif = exif.as_deref().and_then(Exif::read);
    let (w, h, rgba) = upright(w, h, rgba, exif.as_ref().map_or(1, Exif::orientation));
    Ok(Picture { w, h, rgba, exif })
}

type Decoded = (usize, usize, Vec<u8>, Option<Vec<u8>>, Option<Vec<u8>>);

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
    Ok((w, h, rgba, d.icc_profile(), jpeg_exif(bytes).map(<[u8]>::to_vec)))
}

/// The TIFF block of the first EXIF segment.
fn jpeg_exif(b: &[u8]) -> Option<&[u8]> {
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

fn png(bytes: &[u8]) -> Result<Decoded, String> {
    let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
    d.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut r = d.read_info().map_err(|_| DAMAGED)?;
    let (w, h) = (r.info().width as usize, r.info().height as usize);
    check(w, h)?;
    let mut buf = vec![0; r.output_buffer_size().ok_or(DAMAGED)?];
    let info = r.next_frame(&mut buf).map_err(|_| DAMAGED)?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::GrayscaleAlpha => buf.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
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

/// EXIF's eight ways to hold a camera.
fn upright(w: usize, h: usize, px: Vec<u8>, how: u8) -> (usize, usize, Vec<u8>) {
    if !(2..=8).contains(&how) {
        return (w, h, px);
    }
    let (nw, nh) = if how >= 5 { (h, w) } else { (w, h) };
    let mut out = vec![0; px.len()];
    for (i, to) in out.chunks_exact_mut(4).enumerate() {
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
        let from = (sy * w + sx) * 4;
        to.copy_from_slice(&px[from..from + 4]);
    }
    (nw, nh, out)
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
        let px: Vec<u8> = b"abcdef".iter().flat_map(|c| [*c; 4]).collect();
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
            let got: String = out.chunks(4).map(|p| p[0] as char).collect();
            assert_eq!((nw, got.as_str()), (w, want), "{how}");
        }
    }
}
