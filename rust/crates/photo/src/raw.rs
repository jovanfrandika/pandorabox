//! The numbers of a sensor -> the picture the app starts from. FlashRaw reads the
//! file and works out the colours; the rest is what the app does after LibRaw.
use crate::exif::Exif;
use crate::open::{check, upright, DeepPicture, DAMAGED, MAX_PIXELS};
use aureliano_colour::{keep_light, kept_light, power, Space};
use aureliano_raw_facts::{Why, MAX_SENSOR};

/// Whether a file starts like the photos of a camera's sensor do.
pub fn is_raw(b: &[u8]) -> bool {
    let starts = |list: &[&[u8]]| list.iter().any(|s| b.starts_with(s));
    starts(&[
        b"II*\0",
        b"MM\0*",
        b"II+\0",
        b"MM\0+",
        b"IIU\0",
        b"IIRO",
        b"IIRS",
        b"MMOR",
        b"FUJIFILM",
        b"\0MRM",
        b"FOVb",
    ]) || b.get(4..12) == Some(b"ftypcrx ")
        || b.get(6..14) == Some(b"HEAPCCDR")
}

pub(crate) enum Opened {
    Picture(DeepPicture),
    /// The sensor's numbers are packed in a way that cannot be read. The JPEG the
    /// camera made, and how to turn it.
    Preview(Vec<u8>, u8),
}

/// space: Wide for process 2, Srgb for process 1. develop: as in a manifest, for process 2.
pub(crate) fn open(bytes: &[u8], space: Space, develop: u8) -> Result<Opened, String> {
    let s = match aureliano_raw_box::read(bytes, space == Space::Wide) {
        Ok(s) => s,
        Err((why, how)) => return preview(bytes, how, why),
    };
    let exif = s.exif.as_deref().and_then(Exif::read);
    let (w, h, px) = upright(s.w, s.h, s.rgba, s.how);
    let original = (w, h);
    let (w, h, mut px) = fit(w, h, px);
    check(w, h)?;
    let develop = if space == Space::Wide { develop } else { 1 };
    let gain = store(&mut px, develop);
    Ok(Opened::Picture(DeepPicture {
        w,
        h,
        space,
        rgba: px,
        exif,
        original,
        raw: Some(gain),
        develop,
        note: None,
    }))
}

/// What is left of a file whose sensor cannot be read. A damaged file stays an error.
fn preview(bytes: &[u8], how: Option<u8>, why: Why) -> Result<Opened, String> {
    let jpeg = if matches!(why, Why::Format | Why::Camera) {
        crate::preview::find(bytes)
    } else {
        None
    };
    let jpeg = jpeg.ok_or_else(|| say(why))?;
    // Many cameras note only in the RAW file itself that they were held sideways.
    let own = crate::open::jpeg_exif(jpeg).and_then(Exif::read).is_some_and(|x| x.says_how());
    let how = how.unwrap_or_else(|| Exif::read(bytes).map_or(1, |x| x.orientation()));
    Ok(Opened::Preview(jpeg.to_vec(), if own { 1 } else { how }))
}

fn say(why: Why) -> String {
    match why {
        Why::Format => crate::open::UNKNOWN.into(),
        Why::Camera => "This RAW photo is from a camera that is not supported yet.".into(),
        Why::TooLarge => format!("The photo is too large. The limit is {} million pixels.", MAX_SENSOR / 1_000_000),
        Why::Damaged => DAMAGED.into(),
        Why::Stopped => "The RAW photo asked for too much, or for something it may not do, so it was stopped. It may be damaged.".into(),
    }
}

type Light = (usize, usize, Vec<[u16; 4]>);

/// Not above the limit of the app: the average of what a pixel covers.
fn fit(w: usize, h: usize, px: Vec<[u16; 4]>) -> Light {
    let k = (MAX_PIXELS as f64 / (w as f64 * h as f64)).sqrt();
    if k >= 1.0 {
        return (w, h, px);
    }
    let (nw, nh) = (((w as f64 * k) as usize).max(1), ((h as f64 * k) as usize).max(1));
    let (sx, sy) = (w as f64 / nw as f64, h as f64 / nh as f64);
    let mut out = Vec::with_capacity(nw * nh);
    let mut sums = vec![[0f64; 3]; nw];
    for y in 0..nh {
        sums.fill([0.0; 3]);
        let (y0, y1) = (y as f64 * sy, ((y + 1) as f64 * sy).min(h as f64));
        for j in y0 as usize..(y1.ceil() as usize).min(h) {
            let tall = (j as f64 + 1.0).min(y1) - (j as f64).max(y0);
            for (x, sum) in sums.iter_mut().enumerate() {
                let (x0, x1) = (x as f64 * sx, ((x + 1) as f64 * sx).min(w as f64));
                for i in x0 as usize..(x1.ceil() as usize).min(w) {
                    let part = ((i as f64 + 1.0).min(x1) - (i as f64).max(x0)) * tall;
                    if part > 0.0 {
                        let p = px[j * w + i];
                        (0..3).for_each(|c| sum[c] += f64::from(p[c]) * part);
                    }
                }
            }
        }
        out.extend(sums.iter().map(|s| {
            let [r, g, b] = s.map(|v| (v / (sx * sy) + 0.5).min(65535.0) as u16);
            [r, g, b, 65535]
        }));
    }
    (nw, nh, out)
}

/// The curve of BT.709, as LibRaw has it.
fn video(i: u16) -> u16 {
    let r = f64::from(i) / 65536.0;
    let v = if r < 0.018_053_968_510_807 {
        r * 4.5
    } else {
        power(r, 0.45) * 1.099_296_826_809_44 - 0.099_296_826_809_44
    };
    (v * 65536.0) as u16
}

/// Light -> the numbers the app keeps. Back comes how much brighter the photo starts.
///
/// Process 1, and process 2 as it was before `develop: 2`, brighten it until 1% of it is
/// white, and what they call light has the curve of video in it. LibRaw put that there in the
/// app, RAW photos were edited with it, and what was done to them was fitted to it: without it
/// they do not look as they did.
///
/// With `develop: 2` it is light. A photo that is exposed low gets more, but not all of the
/// difference, as cameras do.
fn store(px: &mut [[u16; 4]], develop: u8) -> f32 {
    let light = develop > 1;
    let curve: Vec<f64> = (0..=65535)
        .map(|v| {
            if light {
                keep_light(f64::from(v) / 65535.0)
            } else {
                power(f64::from(video(v)) / 65535.0, 1.0 / 2.2)
            }
        })
        .collect();
    let of = |most: f64| curve.iter().map(|v| (v * most + 0.5) as u16).collect::<Vec<_>>();
    let (kept, step) = (of(65535.0), of(1023.0));
    let mut count = [0usize; 1024];
    for p in px.iter_mut() {
        count[usize::from(step[usize::from(p[0].max(p[1]).max(p[2]))])] += 1;
        (0..3).for_each(|c| p[c] = kept[usize::from(p[c])]);
    }
    let (mut left, mut v) = (px.len() as f64 * 0.01, 1023);
    while v > 1 && left > 0.0 {
        left -= count[v] as f64;
        v -= 1;
    }
    if light {
        let bright = f64::from(kept_light(v as f32 / 1023.0));
        (1.25 * power(bright, -0.65)).min(12.0) as f32
    } else {
        power(1023.0 / v as f64, 2.2).clamp(1.0, 8.0) as f32
    }
}
