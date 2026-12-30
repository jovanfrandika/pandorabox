//! Two pictures into one.
use crate::look::read_shape;
use crate::look2::{Area, Mask2, Settings};
use crate::maps2::Deep;
use aureliano_colour::{decode, encode, Space};
use rayon::prelude::*;
use serde_json::Value;

/// `with` on top of `base`, both between jobs and as large as each other. amount: 0 to
/// 1, times the strength of the mask, a shape or null. Light is what is mixed: half of
/// white is half the light, not the grey in the middle of the numbers.
pub fn blend(base: &Deep, with: &Deep, amount: f32, mask: &Value) -> Result<Vec<[u16; 4]>, String> {
    let (w, h) = (base.w, base.h);
    if (w, h) != (with.w, with.h) {
        return Err(format!(
            "A blend needs two pictures of the same size, but these are {w} x {h} and {} x {}. Crop or turn the picture in a job before both, or after the blend.",
            with.w, with.h
        ));
    }
    if [base, with].iter().any(|p| p.space != Space::Wide || p.raw.is_some()) {
        return Err("A blend is made of finished pictures.".into());
    }
    let mask = if mask.is_null() {
        None
    } else {
        Some(Mask2 {
            area: Area::Drawn(read_shape(mask, w, h)?),
            invert: mask["invert"] == true,
            delta: Settings::default(),
            curves: None,
        })
    };
    let aspect = w as f64 / h as f64;
    let side = [aspect.min(1.0) as f32, (1.0 / aspect).min(1.0) as f32];
    let light: Vec<f32> = (0..=u16::MAX).map(|v| decode(f32::from(v) / 65535.0)).collect();
    let light = |v: u16| light[usize::from(v)];
    let mut px = base.pixels().to_vec();
    px.par_chunks_mut(w).zip(with.pixels().par_chunks(w)).enumerate().for_each(|(y, (row, top))| {
        for (x, (a, b)) in row.iter_mut().zip(top).enumerate() {
            let uv = [(x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32];
            let k = amount * mask.as_ref().map_or(1.0, |m| m.strength(uv, side));
            if k <= 0.0 || a == b {
                continue;
            }
            // Where one of them has less of a picture, the other counts for more.
            let (own, all) = (f32::from(b[3]) * k, f32::from(a[3]) * (1.0 - k) + f32::from(b[3]) * k);
            let k = if a[3] == b[3] || all <= 0.0 { k } else { own / all };
            for c in 0..3 {
                let v = light(a[c]) * (1.0 - k) + light(b[c]) * k;
                a[c] = (encode(v.clamp(0.0, 1.0)) * 65535.0 + 0.5) as u16;
            }
            if a[3] != b[3] {
                a[3] = (all + 0.5) as u16;
            }
        }
    });
    Ok(px)
}
