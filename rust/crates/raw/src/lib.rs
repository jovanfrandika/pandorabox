//! The numbers of a sensor -> its light, in colour. FlashRaw reads the file and works
//! out the colours. It is large, young and partly `unsafe`, so all it does is here,
//! apart from the rest: this crate can run in a sandbox, see raw-guest.
use aureliano_colour::{between, times, Space, M3};
pub use aureliano_raw_facts::Why;
use aureliano_raw_facts::{Reader, MAX_SENSOR};
use flashraw::{
    Backend, ColorSpace, CorruptionPolicy, DecodeOptions, Demosaic, Error, FlashRaw, Highlights, Limits, NoiseReduction, OutputFormat, RawFormat, RawPixelData,
};

/// Checked before anything is taken.
const MAX_MEMORY: u64 = 3 << 30;

/// What a sensor saw, as the camera was held.
#[derive(Debug, PartialEq)]
pub struct Sensor {
    pub w: usize,
    pub h: usize,
    /// EXIF's number for how to turn it.
    pub how: u8,
    /// A TIFF block.
    pub exif: Option<Vec<u8>>,
    /// Red, green, blue: 65535 is the brightest the sensor can tell apart.
    pub rgb: Vec<u16>,
}

fn limits() -> Limits {
    // Three numbers per pixel in files that a phone or program worked on already.
    Limits::default()
        .with_max_samples(MAX_SENSOR * 3)
        .with_max_output_pixels(MAX_SENSOR)
        .with_max_memory(MAX_MEMORY)
}

fn options(output: OutputFormat) -> DecodeOptions {
    let mut o = DecodeOptions::new(output);
    o.backend = Backend::Cpu;
    o.limits = limits();
    o.corruption_policy = CorruptionPolicy::Strict;
    o.crop = false;
    o.apply_opcodes = false; // LibRaw does not either
    o
}

/// wide: the colours of Rec. 2020, or else sRGB. With an error: how to turn it, if known.
pub fn read(bytes: Vec<u8>, wide: bool) -> Result<Sensor, (Why, Option<u8>)> {
    let raw = FlashRaw::open_with(bytes, limits()).map_err(|e| (why(&e), None))?;
    let how = raw.metadata().orientation as u8;
    let exif = raw.exif_bytes().map(<[u8]>::to_vec);
    let (w, h, rgb) = develop(&raw, if wide { Space::Wide } else { Space::Srgb }).map_err(|e| (why(&e), Some(how)))?;
    Ok(Sensor { w, h, how, exif, rgb })
}

fn why(e: &Error) -> Why {
    match e {
        Error::UnsupportedFormat(_) => Why::Format,
        Error::UnsupportedCompression { .. } | Error::CameraUnsupported { .. } => Why::Camera,
        Error::LimitExceeded { .. } => Why::TooLarge,
        _ => Why::Damaged,
    }
}

type Light = (usize, usize, Vec<u16>);

/// The part of the sensor that saw light, in colour, with 65535 for the brightest
/// it can tell apart.
fn develop(raw: &FlashRaw, space: Space) -> flashraw::Result<Light> {
    let info = raw.frame_info();
    let area = info.active_area;
    let (left, top) = (area.x as usize, area.y as usize);
    let (mut w, mut h) = (area.width as usize, area.height as usize);
    if raw.format() == RawFormat::Cr3 {
        // LibRaw leaves out the last column and row of these.
        (w, h) = (w.saturating_sub(1).max(1), h.saturating_sub(1).max(1));
    }
    let mut o = options(OutputFormat::LinearRgb16);
    o.demosaic = Demosaic::Auto;
    o.highlights = Highlights::Clip;
    o.noise_reduction = NoiseReduction::Off;
    // The step after this one needs the colours sRGB does not have.
    let own = own_colours(raw);
    let narrow = space == Space::Srgb && own.is_none();
    o.color_space = if narrow { ColorSpace::Srgb } else { ColorSpace::Rec2020 };
    o.white_point = brightest(raw, (left, top, w, h))?;
    let frame = raw.decode(o)?;
    let across = frame.width() as usize;
    let RawPixelData::U16(mut px) = frame.data else {
        return Err(Error::InvalidMetadata("no pixels".into()));
    };
    if ((top + h) * across).checked_mul(3).is_none_or(|n| n > px.len()) || left + w > across {
        return Err(Error::InvalidMetadata("a short picture".into()));
    }
    // Only the part with light, in the same memory.
    for y in 0..h {
        let from = ((y + top) * across + left) * 3;
        px.copy_within(from..from + w * 3, y * w * 3);
    }
    px.truncate(w * h * 3);
    if let Some(m) = own {
        let m = product(&between(Space::Srgb, space), &m);
        for p in px.chunks_exact_mut(3) {
            let c = times(&m, [0, 1, 2].map(|c| f32::from(p[c])));
            (0..3).for_each(|i| p[i] = (c[i] + 0.5).clamp(0.0, 65535.0) as u16);
        }
    }
    Ok((w, h, px))
}

fn product(a: &M3, b: &M3) -> M3 {
    [0, 1, 2].map(|i| [0, 1, 2].map(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

/// Olympus cameras write down how their colours become those of sRGB, and LibRaw
/// goes by that. From the wide colours FlashRaw makes of them to those of sRGB.
fn own_colours(raw: &FlashRaw) -> Option<M3> {
    const SRGB: M3 = [
        [0.412_453, 0.357_58, 0.180_423],
        [0.212_671, 0.715_16, 0.072_169],
        [0.019_334, 0.119_193, 0.950_227],
    ];
    if raw.format() != RawFormat::Orf {
        return None;
    }
    let own = olympus(raw.exif_bytes()?)?;
    let v = &raw.frame_info().color_matrices.preferred()?.values;
    let v: [f32; 9] = v.get(..9)?.try_into().ok()?;
    let camera = product(&[0, 1, 2].map(|i| [0, 1, 2].map(|j| v[i * 3 + j])), &SRGB);
    // White stays white.
    let camera = camera.map(|row| {
        let sum: f32 = row.iter().sum();
        row.map(|v| v / sum)
    });
    let m = product(&own, &product(&camera, &between(Space::Wide, Space::Srgb)));
    m.as_flattened().iter().all(|v| v.is_finite() && v.abs() < 100.0).then_some(m)
}

/// The colour matrix in the notes of an Olympus or OM System camera, from the EXIF
/// of a photo: camera to sRGB.
fn olympus(exif: &[u8]) -> Option<M3> {
    let whole = Reader::new(exif)?;
    let (at, size) = whole.find(whole.find(whole.u32(4)?, 0x8769)?.0, 0x927c)?;
    let note = exif.get(at..at.checked_add(size)?)?;
    let skip = if note.starts_with(b"OLYMPUS\0") {
        12
    } else if note.starts_with(b"OM SYSTEM\0") {
        16
    } else {
        return None;
    };
    // Places in the notes are counted from their start.
    let little = note.get(skip - 4..skip - 2)? == b"II";
    let note = Reader { b: note, little };
    let (at, size) = note.find(note.find(skip, 0x2040)?.0, 0x0200)?;
    if size != 18 {
        return None;
    }
    let mut m = [[0.0; 3]; 3];
    for i in 0..9 {
        m[i / 3][i % 3] = f32::from(note.u16(at + i * 2)? as i16) / 256.0;
    }
    // Every row adds up to 1 in a real one: grey stays grey.
    (m[0][0] > 0.125 && m.iter().all(|r| (r.iter().sum::<f32>() - 1.0).abs() < 0.05)).then_some(m)
}

/// LibRaw's rule: when the brightest number of a photo is over three quarters of
/// what the camera could write, that is where the sensor was full.
fn brightest(raw: &FlashRaw, (left, top, w, h): (usize, usize, usize, usize)) -> flashraw::Result<f32> {
    let info = raw.frame_info();
    if info.cpp != 1 || info.sample_format == flashraw::SampleFormat::F32 {
        return Ok(1.0);
    }
    let frame = raw.decode(options(OutputFormat::RawU16))?;
    let across = frame.width() as usize;
    let Some(all) = frame.as_u16() else { return Ok(1.0) };
    let white = info.white_level.values.iter().copied().max().unwrap_or(0) as f32;
    let mut most = 0f32;
    let mut black = 0f32;
    for (y, row) in all.chunks_exact(across).enumerate().skip(top).take(h) {
        for (x, v) in row.iter().enumerate().skip(left).take(w) {
            let b = info.black_level.at(x, y, 0);
            most = most.max(f32::from(*v) - b);
            black = black.max(b);
        }
    }
    let k = most / (white - black);
    Ok(if k > 0.75 && k < 1.0 { k } else { 1.0 })
}
