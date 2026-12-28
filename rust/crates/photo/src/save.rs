//! Finished pixels -> a file. Metadata is left out unless it was asked for.
use crate::exif::Exif;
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

pub fn save(w: usize, h: usize, mut rgba: Vec<u8>, format: Format, quality: u8, exif: Option<&Exif>, keep: Keep) -> Result<Vec<u8>, String> {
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
            e.encode(&rgba, sw, sh, jpeg_encoder::ColorType::Rgba).map_err(|e| failed(&e))?;
        }
        Format::Png => {
            let mut info = png::Info::with_size(w as u32, h as u32);
            info.color_type = png::ColorType::Rgba;
            info.bit_depth = png::BitDepth::Eight;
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
