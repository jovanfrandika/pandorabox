//! Finished pixels -> a file. Metadata is left out unless it was asked for.
use crate::exif::Exif;
use aureliano_colour::Space;
use moxcms::ColorProfile;
use std::borrow::Cow;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Jpeg,
    Png,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    Nothing,
    /// Everything but where it was taken.
    NoLocation,
    All,
}

pub fn to_8_bits(v: u16) -> u8 {
    ((u32::from(v) + 128) / 257) as u8
}

/// 16-bit pixels with the sRGB curve in the colours of `space`. A PNG keeps all
/// 16 bits when `deep`. The colours are named in the file, or P3 would look dull.
#[allow(clippy::too_many_arguments)]
pub fn save_deep(
    w: usize,
    h: usize,
    px: Vec<[u16; 4]>,
    space: Space,
    format: Format,
    quality: u8,
    deep: bool,
    exif: Option<&Exif>,
    keep: Keep,
) -> Result<Vec<u8>, String> {
    let icc = match space {
        Space::Srgb => None,
        Space::P3 => Some(p3()?),
        Space::Wide => return Err("A photo is saved in sRGB or P3.".into()),
    };
    if deep && format == Format::Png {
        let bytes = px.as_flattened().iter().flat_map(|v| v.to_be_bytes()).collect();
        return write(w, h, bytes, format, quality, true, icc, exif, keep);
    }
    let bytes = px.as_flattened().iter().map(|v| to_8_bits(*v)).collect();
    write(w, h, bytes, format, quality, false, icc, exif, keep)
}

/// Without the date moxcms writes in it: a file made twice has to be the same.
fn p3() -> Result<Vec<u8>, String> {
    let mut icc = ColorProfile::new_display_p3().encode().map_err(|_| "The colours could not be written.")?;
    icc[24..36].copy_from_slice(&[7, 0xe0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0]);
    Ok(icc)
}

pub fn save(w: usize, h: usize, rgba: Vec<u8>, format: Format, quality: u8, exif: Option<&Exif>, keep: Keep) -> Result<Vec<u8>, String> {
    write(w, h, rgba, format, quality, false, None, exif, keep)
}

#[allow(clippy::too_many_arguments)]
fn write(
    w: usize,
    h: usize,
    mut rgba: Vec<u8>,
    format: Format,
    quality: u8,
    deep: bool,
    icc: Option<Vec<u8>>,
    exif: Option<&Exif>,
    keep: Keep,
) -> Result<Vec<u8>, String> {
    let exif = exif.filter(|_| keep != Keep::Nothing).and_then(|e| e.write(keep == Keep::All, w, h));
    let failed = |e: &dyn std::fmt::Display| format!("The picture could not be saved: {e}");
    let mut out = vec![];
    match format {
        Format::Jpeg => {
            let (Ok(sw), Ok(sh)) = (u16::try_from(w), u16::try_from(h)) else {
                return Err("This is too large for a JPEG. Use PNG.".into());
            };
            // A JPEG cannot be see-through: white behind it, as in the app.
            for p in rgba.chunks_exact_mut(4).filter(|p| p[3] < 255) {
                let a = u32::from(p[3]);
                for c in &mut p[..3] {
                    *c = ((u32::from(*c) * a + 255 * (255 - a) + 127) / 255) as u8;
                }
            }
            let mut e = jpeg_encoder::Encoder::new(&mut out, quality);
            if let Some(x) = exif {
                e.add_app_segment(1, [b"Exif\0\0", &x[..]].concat()).map_err(|e| failed(&e))?;
            }
            if let Some(p) = icc {
                e.add_icc_profile(&p).map_err(|e| failed(&e))?;
            }
            e.encode(&rgba, sw, sh, jpeg_encoder::ColorType::Rgba).map_err(|e| failed(&e))?;
        }
        Format::Png => {
            let mut info = png::Info::with_size(w as u32, h as u32);
            info.color_type = png::ColorType::Rgba;
            info.bit_depth = if deep { png::BitDepth::Sixteen } else { png::BitDepth::Eight };
            info.icc_profile = icc.map(Cow::Owned);
            info.exif_metadata = exif.map(Cow::Owned);
            let mut e = png::Encoder::with_info(&mut out, info).map_err(|e| failed(&e))?;
            e.set_compression(png::Compression::Fast);
            let mut w = e.write_header().map_err(|e| failed(&e))?;
            w.write_image_data(&rgba).map_err(|e| failed(&e))?;
            w.finish().map_err(|e| failed(&e))?;
        }
    }
    Ok(out)
}
