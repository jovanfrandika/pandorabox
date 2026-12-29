//! `kind: Edit`: everything needed to make one finished picture again, and what it
//! has to look like. Only finished numbers, no formulas and no other files.
use crate::geometry;
use crate::js;
use crate::preset::{finished, get, share, Kind, Part, Problem, Reader, Shape, API_VERSION};
use crate::settings::{mask_settings, settings, shapes};
use crate::write::{body, head, quoted};
use crate::yaml::{Node, Source};
use crate::LIMITS;
use serde_json::{json, Map, Value as Json};
use std::fmt::Write;

/// The facts of a photo that can go in. Not the camera or the lens: a manifest
/// is made to be shared.
const FACTS: [&str; 4] = ["iso", "aperture", "shutter", "focalLength"];

#[derive(Debug, Clone, PartialEq)]
pub struct Manifest {
    pub name: String,
    /// The version that made the picture.
    pub engine: String,
    pub process: u8,
    pub photo: PhotoFile,
    pub files: Vec<LookFile>,
    pub heal: Vec<Spot>,
    pub geometry: Map<String, Json>,
    pub look: Map<String, Json>,
    pub masks: Vec<(String, Shape, Map<String, Json>)>,
    pub output: Output,
}
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PhotoFile {
    pub file: String,
    pub sha256: String,
    pub width: u32,
    pub height: u32,
    /// iso, aperture, shutter and focalLength, if known.
    pub facts: Vec<(String, f64)>,
}
/// Where the look came from. Only to know: it is not read again.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LookFile {
    pub file: String,
    pub sha256: String,
}
/// A spot taken out of the photo. at and from: % of its width and height, before
/// it is turned or cropped; size: the radius in % of its longer side.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub at: [f64; 2],
    pub size: f64,
    /// Where its new pixels come from.
    pub from: [f64; 2],
    /// Only copied, without fitting it to what is around the spot.
    pub clone: bool,
}
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Output {
    pub file: String,
    pub format: String,
    pub quality: u8,
    pub colours: String,
    pub bits: u8,
    pub keep: String,
    /// Of the file, and of its pixels only. Both empty when nobody made it yet.
    pub sha256: String,
    pub pixels: String,
}

pub const FORMATS: [&str; 2] = ["jpeg", "png"];
pub const COLOURS: [&str; 2] = ["srgb", "p3"];
pub const KEEP: [&str; 3] = ["nothing", "no-location", "all"];

/// The last part of a path, whatever computer it is from.
pub fn file_name(path: &str) -> String {
    js::cut(path.rsplit(['/', '\\']).next().unwrap_or(""), 200)
}

impl Manifest {
    pub fn facts_from(photo: &Json) -> Vec<(String, f64)> {
        FACTS.iter().filter_map(|k| Some(((*k).to_string(), photo[*k].as_f64()?))).collect()
    }
    /// The geometry of a finished look, without what does nothing.
    pub fn geometry_of(look: &Json) -> Map<String, Json> {
        geometry::plain(&look["geometry"])
    }
    /// The look as the drawing wants it: one object with the masks in it.
    pub fn full_look(&self) -> Json {
        let mut out = self.look.clone();
        if !self.geometry.is_empty() {
            out.insert("geometry".into(), self.geometry.clone().into());
        }
        if !self.heal.is_empty() {
            let one = |s: &Spot| json!({ "at": s.at, "size": s.size, "from": s.from, "method": if s.clone { "clone" } else { "heal" } });
            out.insert("heal".into(), self.heal.iter().map(one).collect());
        }
        if !self.masks.is_empty() {
            let list = self.masks.iter().map(|(n, s, l)| json!({ "name": n, "shape": s.json(), "look": l }));
            out.insert("masks".into(), list.collect());
        }
        out.into()
    }

    /// Whether both make the same picture: a setting that is not there is 0.
    pub fn same_look(&self, o: &Manifest) -> bool {
        let mean = |l: &Map<String, Json>| -> Map<String, Json> {
            let mut out: Map<_, _> = l
                .iter()
                .filter(|(k, v)| *k != "process" && v.as_f64().is_some_and(|v| v != 0.0))
                .map(|(k, v)| (k.clone(), json!(v.as_f64())))
                .collect();
            for (_, c) in crate::CURVES {
                if let Some(p) = l.get("curves").and_then(|l| crate::write::bent(&l[c])) {
                    out.insert(format!("curve {c}"), json!(p));
                }
            }
            out
        };
        let masks = |m: &Manifest| m.masks.iter().map(|(n, s, l)| (n.clone(), s.json().to_string(), mean(l))).collect::<Vec<_>>();
        self.process == o.process && self.heal == o.heal && self.geometry == o.geometry && mean(&self.look) == mean(&o.look) && masks(self) == masks(o)
    }

    pub fn write(&self) -> String {
        let mut o = head("Edit", &self.name, "");
        let _ = writeln!(o, "  engine: {}\n  process: {}", quoted(&self.engine), self.process);
        let p = &self.photo;
        let _ = writeln!(
            o,
            "  photo:\n    file: {}\n    sha256: {}\n    width: {}\n    height: {}",
            quoted(&p.file),
            quoted(&p.sha256),
            p.width,
            p.height
        );
        for (k, v) in &p.facts {
            let _ = writeln!(o, "    {k}: {}", js::number(*v));
        }
        if !self.files.is_empty() {
            o += "  files: # where the look came from\n";
        }
        for f in &self.files {
            let _ = writeln!(o, "    - file: {}\n      sha256: {}", quoted(&f.file), quoted(&f.sha256));
        }
        if !self.heal.is_empty() {
            o += "  heal:\n";
        }
        for s in &self.heal {
            // Every digit, and never 1e-7: the same pixels have to come back.
            let _ = writeln!(
                o,
                "    - at: [{}%, {}%]\n      size: {}%\n      from: [{}%, {}%]",
                s.at[0], s.at[1], s.size, s.from[0], s.from[1]
            );
            if s.clone {
                o += "      method: clone\n";
            }
        }
        o += &geometry::write(&self.geometry);
        let look = body(settings(), &self.look, 2, false);
        o += &if look.is_empty() {
            "  look: {}\n".to_string()
        } else {
            format!("  look:\n{look}")
        };
        if !self.masks.is_empty() {
            o += "  masks:\n";
        }
        for (name, shape, look) in &self.masks {
            let _ = writeln!(o, "    - name: {}\n      {}:", quoted(name), shape.kind);
            for p in shapes(shape.kind) {
                let (n, unit) = (js::number, if p.percent { "%" } else { "" });
                match shape.part(p.name) {
                    Some(Part::One(v)) => _ = writeln!(o, "        {}: {}{unit}", p.name, n(v)),
                    Some(Part::Pair([a, b])) => _ = writeln!(o, "        {}: [{}{unit}, {}{unit}]", p.name, n(a), n(b)),
                    None => {}
                }
            }
            if shape.invert {
                o += "      invert: true\n";
            }
            let look = body(mask_settings(self.process), look, 4, false);
            o += &if look.is_empty() {
                "      look: {}\n".to_string()
            } else {
                format!("      look:\n{look}")
            };
        }
        let t = &self.output;
        let _ = writeln!(
            o,
            "  output:\n    file: {}\n    format: {}\n    colours: {}\n    bits: {}\n    keep: {}",
            quoted(&t.file),
            t.format,
            t.colours,
            t.bits,
            t.keep
        );
        if t.format == "jpeg" {
            let _ = writeln!(o, "    quality: {}", t.quality);
        }
        if !t.pixels.is_empty() {
            let _ = writeln!(o, "    sha256: {}\n    pixels: {}", quoted(&t.sha256), quoted(&t.pixels));
        }
        o
    }

    pub fn read(text: &str, file: &str) -> Result<Manifest, Vec<Problem>> {
        let mut errors = vec![];
        let src = Source::open(text.strip_prefix('\u{feff}').unwrap_or(text), file, &mut errors);
        if !errors.is_empty() {
            return Err(errors);
        }
        let mut r = Reader {
            src: &src,
            errors: &mut errors,
        };
        let found = read(&mut r, src.root.as_ref());
        match found {
            Some(m) if errors.is_empty() => Ok(m),
            _ => Err(errors),
        }
    }
}

fn hash(r: &mut Reader, n: Option<&Node>, what: &str) -> String {
    match n.and_then(Node::text) {
        Some(t) if t.len() == 64 && t.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) => t.into(),
        _ => {
            r.report(format!("{what} is 64 letters and numbers."), n.map_or(0, |n| n.at));
            String::new()
        }
    }
}
fn choice(r: &mut Reader, n: Option<&Node>, what: &str, list: &[&str]) -> String {
    match n.and_then(Node::text).filter(|t| list.contains(t)) {
        Some(t) => t.into(),
        None => {
            r.report(format!("{what} is one of: {}.", list.join(", ")), n.map_or(0, |n| n.at));
            String::new()
        }
    }
}
fn whole(r: &mut Reader, n: Option<&Node>, what: &str, min: f64, max: f64) -> f64 {
    match n.and_then(Node::number).filter(|v| v.fract() == 0.0 && (min..=max).contains(v)) {
        Some(v) => v,
        None => {
            r.report(format!("{what} is a whole number from {min} to {max}."), n.map_or(0, |n| n.at));
            min
        }
    }
}

fn spots(r: &mut Reader, list: Option<&Node>, process: u8) -> Vec<Spot> {
    let Some(list) = list.filter(|n| !n.is_null()) else { return vec![] };
    let Some(all) = list.seq().filter(|l| l.len() <= LIMITS.spots) else {
        r.report(format!("\"heal\" is a list of at most {} spots.", LIMITS.spots), list.at);
        return vec![];
    };
    if process < 2 {
        r.report("\"heal\" needs \"process: 2\".", list.at);
    }
    let mut out = vec![];
    for n in all {
        let s = r.entries(Some(n), Some(&["at", "size", "from", "method"]), "A spot");
        let mut place = |name: &str| {
            let found = get(&s, name);
            let pair = match found.and_then(Node::seq) {
                Some([x, y]) => [x, y].map(|n| n.text().and_then(share).filter(|v| (-400.0..=500.0).contains(v))),
                _ => [None; 2],
            };
            if let [Some(x), Some(y)] = pair {
                return Some([x, y]);
            }
            r.report(format!("\"{name}\" is a place: across and down, like [50%, 12.5%]."), found.unwrap_or(n).at);
            None
        };
        let (at, from) = (place("at"), place("from"));
        let size = get(&s, "size").and_then(Node::text).and_then(share).filter(|v| (0.1..=15.0).contains(v));
        if size.is_none() {
            r.report("\"size\" is a radius from 0.1% to 15%.", get(&s, "size").unwrap_or(n).at);
        }
        let method = get(&s, "method").map_or("heal".into(), |n| choice(r, Some(n), "The method", &["heal", "clone"]));
        if let (Some(at), Some(size), Some(from)) = (at, size, from) {
            out.push(Spot {
                at,
                size,
                from,
                clone: method == "clone",
            });
        }
    }
    out
}

fn read(r: &mut Reader, root: Option<&Node>) -> Option<Manifest> {
    let top = r.entries(root, Some(&["apiVersion", "kind", "metadata", "spec"]), "A manifest");
    if get(&top, "apiVersion").and_then(Node::text) != Some(API_VERSION) || get(&top, "kind").and_then(Node::text) != Some("Edit") {
        r.report(format!("A manifest starts with \"apiVersion: {API_VERSION}\" and \"kind: Edit\"."), 0);
        return None;
    }
    let meta = r.entries(get(&top, "metadata"), Some(&["name", "description"]), "\"metadata\"");
    let name = r.text(get(&meta, "name"), "The name", 200);
    let spec = r.entries(
        get(&top, "spec"),
        Some(&["engine", "process", "photo", "files", "heal", "geometry", "look", "masks", "output"]),
        "The spec of a manifest",
    );
    let mut process = 0;
    match get(&spec, "process") {
        Some(n) => r.process(n, &mut process),
        None => r.report("A manifest says which \"process\" it is for.", 0),
    }
    if process == 0 {
        return None;
    }
    let p = r.entries(
        get(&spec, "photo"),
        Some(&["file", "sha256", "width", "height", "iso", "aperture", "shutter", "focalLength"]),
        "\"photo\"",
    );
    let photo = PhotoFile {
        file: r.text(get(&p, "file"), "The file", 200),
        sha256: hash(r, get(&p, "sha256"), "The sha256 of the photo"),
        width: whole(r, get(&p, "width"), "The width", 1.0, 65535.0) as u32,
        height: whole(r, get(&p, "height"), "The height", 1.0, 65535.0) as u32,
        facts: FACTS.iter().filter_map(|k| Some(((*k).to_string(), get(&p, k)?.number()?))).collect(),
    };
    let mut files = vec![];
    for n in get(&spec, "files").and_then(Node::seq).unwrap_or(&[]) {
        let f = r.entries(Some(n), Some(&["file", "sha256"]), "A file");
        files.push(LookFile {
            file: r.text(get(&f, "file"), "The file", 200),
            sha256: hash(r, get(&f, "sha256"), "The sha256 of a file"),
        });
    }
    let heal = spots(r, get(&spec, "heal"), process);
    let look = finished(r, &spec, Kind::Preset, process);
    let mut masks = vec![];
    for n in get(&spec, "masks").and_then(Node::seq).unwrap_or(&[]) {
        let m = r.entries(Some(n), Some(&["name", "linear", "radial", "invert", "look"]), "A mask");
        let name = r.text(get(&m, "name"), "The name", 200);
        if let Some((shape, look)) = finished(r, &m, Kind::Mask, process).and_then(|f| Some((f.shape?, f.look?))) {
            masks.push((name, shape, look));
        }
    }
    let most = if process > 1 { LIMITS.more_masks } else { LIMITS.masks };
    if masks.len() > most {
        r.report(format!("At most {most} masks fit on one photo."), get(&spec, "masks").map_or(0, |n| n.at));
    }
    let t = r.entries(
        get(&spec, "output"),
        Some(&["file", "format", "colours", "bits", "keep", "quality", "sha256", "pixels"]),
        "\"output\"",
    );
    let format = choice(r, get(&t, "format"), "The format", &FORMATS);
    let quality = if format == "jpeg" {
        whole(r, get(&t, "quality"), "The quality", 1.0, 100.0) as u8
    } else {
        100
    };
    let bits = whole(r, get(&t, "bits"), "\"bits\"", 8.0, 16.0) as u8;
    if bits != 8 && !(bits == 16 && format == "png" && process > 1) {
        r.report("\"bits\" is 8, or 16 for a PNG with process 2.", get(&t, "bits").map_or(0, |n| n.at));
    }
    // Another program can write one before the picture is made. Half of it is a mistake.
    let new = get(&t, "sha256").is_none() && get(&t, "pixels").is_none();
    let mut made = |k: &str, what: &str| if new { String::new() } else { hash(r, get(&t, k), what) };
    let (sha256, pixels) = (made("sha256", "The sha256 of the picture"), made("pixels", "The sha256 of the pixels"));
    let output = Output {
        file: r.text(get(&t, "file"), "The file", 200),
        format,
        quality,
        colours: choice(r, get(&t, "colours"), "\"colours\"", &COLOURS),
        bits,
        keep: choice(r, get(&t, "keep"), "\"keep\"", &KEEP),
        sha256,
        pixels,
    };
    let mut look = look?.look?;
    // As `plain` has it, so that a manifest that was read is like the one written.
    let geometry = geometry::plain(&look.remove("geometry").unwrap_or_default());
    Some(Manifest {
        name,
        engine: r.text(get(&spec, "engine"), "The engine", 40),
        process,
        photo,
        files,
        heal,
        geometry,
        look,
        masks,
        output,
    })
}
