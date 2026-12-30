//! Making a picture, writing down how, and making the same one again.
use crate::files::{self, safe};
use crate::run::{blend, draw, finished, nothing};
use crate::show;
use crate::Stop::{self, Mistake, Usage};
use aureliano_colour::Space;
use aureliano_core::manifest::{file_name, Manifest, Output, DEVELOP};
use aureliano_core::pipeline::order;
use aureliano_core::LIMITS;
use aureliano_draw::Deep;
use aureliano_photo::{DeepPicture, Exif, Format, Keep};
use serde_json::Value as Json;
use sha2::{Digest, Sha256};
use std::{fs, path::Path, rc::Rc};

pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

pub struct Settings {
    pub format: Format,
    pub quality: u8,
    /// None: P3 when the photo has colours sRGB does not have.
    pub colours: Option<Space>,
    pub bits: u8,
    pub keep: Keep,
}

pub struct Made {
    pub bytes: Vec<u8>,
    pub w: usize,
    pub h: usize,
    /// Of the photo it was made from.
    pub from: (usize, usize),
    pub colours: Space,
    /// Of the pixels before they are packed in a file.
    pub pixels: String,
}

pub fn read_photo(path: &str) -> Result<Vec<u8>, Stop> {
    let m = fs::metadata(path).map_err(|_| Usage(format!("Cannot find {path}")))?;
    if !m.is_file() || m.len() > aureliano_photo::MAX_BYTES {
        return Err(Usage(format!("{path} must be a file of at most 200 MB.")));
    }
    fs::read(path).map_err(|e| Usage(format!("Cannot read {path}: {e}")))
}

/// A look on a picture, as a file.
fn finish(photo: Rc<Deep>, look: &Json, colours: Space, long: usize, s: &Settings, exif: Option<&Exif>) -> Result<Made, Stop> {
    let (w, h, px) = draw(&photo, look, colours)?;
    drop(photo);
    let (w, h, px) = aureliano_draw::smaller(px, w, h, long);
    pack(w, h, px, colours, s, exif)
}

/// A finished picture as a file.
pub fn pack(w: usize, h: usize, px: Vec<[u16; 4]>, colours: Space, s: &Settings, exif: Option<&Exif>) -> Result<Made, Stop> {
    let deep = s.bits == 16;
    let mut sum = Sha256::new();
    for row in px.chunks(4096) {
        let row = row.as_flattened().iter();
        if deep {
            sum.update(row.flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>());
        } else {
            sum.update(row.map(|v| aureliano_photo::to_8_bits(*v)).collect::<Vec<u8>>());
        }
    }
    let pixels = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
    let bytes = aureliano_photo::save_deep(w, h, px, colours, s.format, s.quality, deep, exif, s.keep).map_err(Mistake)?;
    Ok(Made {
        bytes,
        w,
        h,
        from: (w, h),
        colours,
        pixels,
    })
}

/// How it was opened, when that is not as it should be.
pub fn tell(name: &str, p: &DeepPicture) {
    if let Some(note) = p.note {
        eprintln!("{}: {note}", crate::files::safe(name));
    }
}

/// A manifest of jobs on a photo.
fn make_jobs(name: &str, photo: &[u8], m: &Manifest, colours: Space, s: &Settings) -> Result<Made, Stop> {
    let mut p = aureliano_photo::open_deep(photo, m.develop).map_err(|e| Mistake(format!("{name}: {e}")))?;
    let (w, h) = (p.w, p.h);
    tell(name, &p);
    let mut px = std::mem::take(&mut p.rgba);
    aureliano_draw::heal(&mut px, w, h, &m.full_look()["heal"]);
    let photo = Rc::new(Deep::new(w, h, p.space, px).developed(p.raw, p.develop));
    let Some(last) = m.jobs.len().checked_sub(1) else {
        return finish(photo, &m.full_look(), colours, m.output.long_side as usize, s, p.exif.as_ref());
    };
    // Every picture goes as soon as the last job that needs it has it.
    let mut inputs = vec![];
    let mut left = vec![0; last + 2];
    let at = |n: Option<usize>| n.map_or(0, |n| n + 1);
    for n in 0..=last {
        let (from, with) = m.inputs(n);
        left[at(from)] += 1;
        with.into_iter().for_each(|w| left[at(w)] += 1);
        inputs.push(from.into_iter().chain(with.flatten()).collect());
    }
    let mut pictures = vec![None; last + 2];
    pictures[0] = Some(photo);
    let mut take = |pictures: &mut Vec<Option<Rc<Deep>>>, n: Option<usize>| {
        let n = at(n);
        left[n] -= 1;
        let one = if left[n] == 0 { pictures[n].take() } else { pictures[n].clone() };
        one.ok_or(Mistake("A job has no picture.".into()))
    };
    for n in order(&inputs, last) {
        let j = &m.jobs[n];
        let (from, with) = m.inputs(n);
        let (mut photo, mut look) = (take(&mut pictures, from)?, j.full_look(m.process));
        if let (Some(b), Some(with)) = (&j.blend, with) {
            photo = blend(&j.name, photo, take(&mut pictures, with)?, b)?;
            look = nothing();
        }
        if n == last {
            return finish(photo, &look, colours, m.output.long_side as usize, s, p.exif.as_ref());
        }
        let next = if j.blend.is_some() { photo } else { finished(photo, &look)? };
        pictures[n + 1] = Some(next);
    }
    Err(Mistake("There is nothing to draw.".into()))
}

/// What goes in the manifest of something new: loose files and pipelines do not say how a RAW
/// photo starts, so they get the newest way. It matters to nothing else, so there it stays out.
pub fn develop_of(photo: &[u8], process: u8) -> u8 {
    if process > 1 && aureliano_photo::is_raw(photo) {
        DEVELOP
    } else {
        1
    }
}

/// The text of a manifest. What is written down has to be what was drawn.
pub fn summary(m: &Manifest) -> Result<String, Stop> {
    let text = m.write();
    match Manifest::read(&text, "manifest") {
        Ok(back) if back.same_look(m) => Ok(text),
        _ => Err(Mistake("The photo is ready, but its manifest could not be written.".into())),
    }
}

/// develop: as in a manifest. look: with its process and masks. It can depend on the facts
/// of the photo.
pub fn make(name: &str, photo: &[u8], develop: u8, look: impl FnOnce(&Json) -> Result<Json, Stop>, s: &Settings) -> Result<(Made, Json), Stop> {
    let wrong = |e: String| Mistake(format!("{name}: {e}"));
    let mut p = aureliano_photo::open_deep(photo, develop).map_err(wrong)?;
    let (w, h) = (p.w, p.h);
    let size = p.original;
    tell(name, &p);
    let look = look(&p.facts())?;
    let (bytes, colours, pixels) = if look["process"] == 2 {
        let colours = s.colours.unwrap_or(if p.space == Space::Srgb { Space::Srgb } else { Space::P3 });
        let mut px = std::mem::take(&mut p.rgba);
        aureliano_draw::heal(&mut px, w, h, &look["heal"]);
        let photo = Deep::new(w, h, p.space, px).developed(p.raw, p.develop);
        let mut made = finish(Rc::new(photo), &look, colours, 0, s, p.exif.as_ref())?;
        made.from = size;
        return Ok((made, look));
    } else {
        if s.colours.is_some_and(|c| c != Space::Srgb) || s.bits != 8 {
            return Err(Usage("P3 colours and 16 bits need \"process: 2\" in a file, or --process 2".into()));
        }
        let raw = p.raw;
        p.rgba = vec![]; // room for the next one
        let read = aureliano_draw::Look::read(&look, w, h).map_err(Mistake)?;
        let px = if raw.is_some() {
            let p = aureliano_photo::open_raw(photo, Space::Srgb, 1).map_err(wrong)?;
            aureliano_draw::draw(&aureliano_draw::Photo::developed(w, h, p.rgba.into_flattened(), p.raw), &read)
        } else {
            aureliano_draw::draw(&aureliano_draw::Photo::new(w, h, aureliano_photo::open(photo).map_err(wrong)?.rgba), &read)
        };
        let pixels = sha256(&px);
        let bytes = aureliano_photo::save(w, h, px, s.format, s.quality, p.exif.as_ref(), s.keep).map_err(Mistake)?;
        (bytes, Space::Srgb, pixels)
    };
    Ok((
        Made {
            bytes,
            w,
            h,
            from: size,
            colours,
            pixels,
        },
        look,
    ))
}

pub const KEEP: [(&str, Keep); 3] = [("nothing", Keep::Nothing), ("no-location", Keep::NoLocation), ("all", Keep::All)];
pub const COLOURS: [(&str, Space); 2] = [("srgb", Space::Srgb), ("p3", Space::P3)];
pub const FORMATS: [(&str, Format); 2] = [("jpeg", Format::Jpeg), ("png", Format::Png)];
fn name<T: PartialEq>(list: &[(&str, T)], v: &T) -> String {
    list.iter().find(|(_, x)| x == v).map_or(String::new(), |(n, _)| (*n).into())
}
pub fn find<T: Copy>(list: &[(&str, T)], n: &str) -> Option<T> {
    list.iter().find(|(x, _)| *x == n).map(|(_, v)| *v)
}

pub fn output(path: &str, s: &Settings, made: &Made) -> Output {
    Output {
        file: file_name(path),
        format: name(&FORMATS, &s.format),
        quality: s.quality,
        colours: name(&COLOURS, &made.colours),
        bits: s.bits,
        keep: name(&KEEP, &s.keep),
        long_side: 0,
        sha256: sha256(&made.bytes),
        pixels: made.pixels.clone(),
    }
}

/// A finished picture with its manifest in it. That says as little about the photo as the
/// picture does, and its `sha256` is of the file without it.
pub fn store(made: &Made, m: &Manifest) -> Result<Vec<u8>, Stop> {
    let mut m = m.clone();
    m.output.sha256 = sha256(&made.bytes);
    if m.output.keep == "nothing" {
        m.photo.facts.clear();
    }
    put(made, &m.output.format, &summary(&m)?)
}
fn put(made: &Made, format: &str, text: &str) -> Result<Vec<u8>, Stop> {
    let format = find(&FORMATS, format).ok_or(Mistake("This kind of file cannot hold a manifest.".into()))?;
    aureliano_photo::embed(&made.bytes, format, text, LIMITS.manifest_size).map_err(Mistake)
}

/// The text of a manifest, and the photo when it is in one.
fn text_of(path: &str) -> Result<(String, Option<Vec<u8>>), Stop> {
    if let Some(photo) = files::photo(path) {
        let text = aureliano_photo::manifest_in(&photo, LIMITS.manifest_size);
        let text = text.ok_or_else(|| {
            Mistake(format!(
                "{path} holds no manifest. The first file is the finished photo, the second the original."
            ))
        })?;
        return Ok((text, Some(photo)));
    }
    let small = fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= LIMITS.manifest_size as u64);
    let text = fs::read_to_string(path).ok().filter(|_| small);
    let text = text.ok_or_else(|| {
        Usage(format!(
            "Cannot read {path}. It must be a text file of at most {} KB, or a photo that holds a manifest.",
            LIMITS.manifest_size / 1024
        ))
    })?;
    Ok((text, None))
}

/// check <photo>: looks at the manifest in it.
pub fn check(path: &str, photo: &[u8]) -> bool {
    let Some(text) = aureliano_photo::manifest_in(photo, LIMITS.manifest_size) else {
        eprintln!("{}: this photo holds no manifest", safe(path));
        return false;
    };
    match Manifest::read(&text, &file_name(path)) {
        Ok(m) => {
            println!("{}: its manifest is fine. The original photo is {}", safe(path), safe(&m.photo.file));
            true
        }
        Err(e) => {
            e.iter().for_each(show);
            false
        }
    }
}

/// reproduce <manifest, or a photo with one> <photo> [-o <new photo>]: 0 only when it is
/// the same picture, or when the manifest does not say what came out.
pub fn reproduce(manifest: &str, photo: &str, to: Option<&str>, again: Option<&str>, storing: bool) -> Result<(), Stop> {
    let (text, held) = text_of(manifest)?;
    let mut m = Manifest::read(&text, &file_name(manifest)).map_err(|e| {
        e.iter().for_each(show);
        Mistake(String::new())
    })?;
    let new = m.output.pixels.is_empty();
    if new && to.is_none() {
        return Err(Usage(
            "This manifest does not say what came out, so there is nothing to compare with. Say where the photo goes, like: -o new.jpg".into(),
        ));
    }
    let bytes = read_photo(photo)?;
    if sha256(&bytes) != m.photo.sha256 {
        return Err(Mistake(format!(
            "{photo} is not the photo this was made from. That one was called {}.",
            m.photo.file
        )));
    }
    let (o, engine) = (m.output.clone(), m.engine.clone());
    let (Some(format), Some(colours), Some(keep)) = (find(&FORMATS, &o.format), find(&COLOURS, &o.colours), find(&KEEP, &o.keep)) else {
        return Err(Mistake("This manifest is not complete.".into()));
    };
    let s = Settings {
        format,
        quality: o.quality,
        colours: Some(colours),
        bits: o.bits,
        keep,
    };
    let made = if m.jobs.is_empty() && o.long_side == 0 {
        make(photo, &bytes, m.develop, |_| Ok(m.full_look()), &s)?.0
    } else {
        make_jobs(photo, &bytes, &m, colours, &s)?
    };
    let same_pixels = new || made.pixels == o.pixels;
    m.engine = env!("CARGO_PKG_VERSION").into();
    m.output = Output {
        long_side: o.long_side,
        ..self::output(to.filter(|_| new).unwrap_or(&o.file), &s, &made)
    };
    // The same picture gets the same words, so the whole file can be the same.
    let file = match (&held, storing) {
        (_, false) => None,
        (Some(_), true) if !new && same_pixels => Some(put(&made, &o.format, &text)?),
        _ => Some(store(&made, &m)?),
    };
    let file = file.as_ref().unwrap_or(&made.bytes);
    if let Some(to) = to {
        fs::write(to, file).map_err(|e| Mistake(format!("Cannot write {to}: {e}")))?;
    }
    if !same_pixels {
        let own = env!("CARGO_PKG_VERSION");
        let why = if engine == own {
            "Was the manifest changed?".to_string()
        } else {
            format!("It was made with Aureliano {engine}, this is {own}.")
        };
        return Err(Mistake(format!("Not the same picture. {why}")));
    }
    let same = if new {
        "Made. There was nothing to compare it with."
    } else if held.as_ref().map_or_else(|| sha256(file) == o.sha256, |h| h == file) {
        "The same file, to the last byte."
    } else if held.is_some() && sha256(&made.bytes) == o.sha256 {
        "The same picture, and the same file but for the manifest in it."
    } else {
        "The same picture, pixel for pixel. The file around it differs."
    };
    println!("{}: {same}", safe(to.unwrap_or(photo)));
    if let Some(path) = again {
        m.output = Output {
            long_side: o.long_side,
            sha256: sha256(file),
            ..self::output(to.unwrap_or(&o.file), &s, &made)
        };
        fs::write(path, m.write()).map_err(|e| Mistake(format!("Cannot write {path}: {e}")))?;
        println!("{}: how it was made", safe(path));
    }
    Ok(())
}

/// Another file of the same name is never written over.
pub fn free(path: &str, photo: Option<&str>) -> Result<(), Stop> {
    if Path::new(path).exists() || photo == Some(path) {
        return Err(Usage(format!(
            "{path} is already there, or the name of the new photo. Pick another name for the manifest."
        )));
    }
    Ok(())
}
