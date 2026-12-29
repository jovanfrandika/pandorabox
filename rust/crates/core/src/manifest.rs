//! `kind: Edit`: everything needed to make one finished picture again, and what it
//! has to look like. Only finished numbers, no formulas and no other files.
use crate::formula::Val;
use crate::geometry;
use crate::js;
use crate::preset::{digits, finished, get, share, Kind, Part, Problem, Reader, Shape, API_VERSION};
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
    pub masks: Vec<(String, Area, Map<String, Json>)>,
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
/// Where a mask is.
#[derive(Debug, Clone, PartialEq)]
pub enum Area {
    Drawn(Shape),
    Painted { strokes: Vec<Stroke>, invert: bool },
}
/// Painted, or taken away again. size: the radius in % of the photo's longer side.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub size: f64,
    pub soft: f64,
    pub erase: bool,
    /// In % of its width and height.
    pub path: Vec<[f64; 2]>,
}
impl Area {
    pub fn json(&self) -> Json {
        match self {
            Area::Drawn(s) => s.json(),
            Area::Painted { strokes, invert } => {
                let one = |s: &Stroke| json!({ "size": s.size, "soft": s.soft, "erase": s.erase, "path": s.path.as_flattened() });
                json!({ "type": "brush", "strokes": strokes.iter().map(one).collect::<Json>(), "invert": invert })
            }
        }
    }
    fn write(&self, o: &mut String) {
        let invert = match self {
            Area::Drawn(shape) => {
                let _ = writeln!(o, "      {}:", shape.kind);
                for p in shapes(shape.kind) {
                    let (n, unit) = (js::number, if p.percent { "%" } else { "" });
                    match shape.part(p.name) {
                        Some(Part::One(v)) => _ = writeln!(o, "        {}: {}{unit}", p.name, n(v)),
                        Some(Part::Pair([a, b])) => _ = writeln!(o, "        {}: [{}{unit}, {}{unit}]", p.name, n(a), n(b)),
                        None => {}
                    }
                }
                shape.invert
            }
            Area::Painted { strokes, invert } => {
                *o += if strokes.is_empty() { "      brush: []\n" } else { "      brush:\n" };
                for s in strokes {
                    let path: Vec<String> = s.path.iter().map(|[x, y]| format!("{x},{y}")).collect();
                    let _ = writeln!(o, "        - size: {}%\n          soft: {}", s.size, s.soft);
                    if s.erase {
                        *o += "          erase: true\n";
                    }
                    let _ = writeln!(o, "          path: \"{}\"", path.join(" "));
                }
                *invert
            }
        };
        if invert {
            *o += "      invert: true\n";
        }
    }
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

    /// Everything in it, for another program. `from_json` takes the same.
    pub fn json(&self) -> Json {
        let mut look = self.full_look();
        let (heal, geometry, masks) = ["heal", "geometry", "masks"].map(|k| look.as_object_mut().and_then(|l| l.remove(k))).into();
        let (p, t) = (&self.photo, &self.output);
        json!({
            "name": self.name, "engine": self.engine, "process": self.process,
            "photo": {
                "file": p.file, "sha256": p.sha256, "width": p.width, "height": p.height,
                "facts": p.facts.iter().map(|(k, v)| (k.clone(), json!(v))).collect::<Map<_, _>>(),
            },
            "files": self.files.iter().map(|f| json!({ "file": f.file, "sha256": f.sha256 })).collect::<Json>(),
            "heal": heal.unwrap_or_else(|| json!([])),
            "geometry": geometry.unwrap_or_else(|| json!({})),
            "look": look,
            "masks": masks.unwrap_or_else(|| json!([])),
            "output": {
                "file": t.file, "format": t.format, "quality": t.quality, "colours": t.colours, "bits": t.bits, "keep": t.keep,
                "sha256": t.sha256, "pixels": t.pixels,
            },
        })
    }

    /// What another program made, as the text of a manifest. It is read back first:
    /// what comes out is a manifest that says the same, or what is wrong.
    pub fn write_json(v: &Json) -> Result<String, Vec<Problem>> {
        let wrong = |message: &str| vec![Problem::plain(message)];
        let m = Manifest::from_json(v).ok_or_else(|| wrong("These edits are not complete."))?;
        let text = m.write();
        if js::len(&text) > LIMITS.manifest_size {
            return Err(wrong("There is too much painted on this photo for a manifest."));
        }
        if Manifest::read(&text, "manifest")?.same_look(&m) {
            Ok(text)
        } else {
            Err(wrong("These edits cannot be written down."))
        }
    }

    /// Places get the digits they have in a file. What is wrong otherwise is for `read` to say.
    fn from_json(v: &Json) -> Option<Manifest> {
        let text = |v: &Json| v.as_str().unwrap_or("").to_string();
        let list = |v: &Json| v.as_array().cloned().unwrap_or_default();
        let pair = |v: &Json, digits| Some([js::fixed(v[0].as_f64()?, digits), js::fixed(v[1].as_f64()?, digits)]);
        let (p, t) = (&v["photo"], &v["output"]);
        let size = |k: &str| p[k].as_u64().and_then(|n| u32::try_from(n).ok());
        let stroke = |s: &Json| {
            let path = s["path"].as_array()?.chunks(2);
            Some(Stroke {
                size: js::fixed(s["size"].as_f64()?, 4),
                soft: js::fixed(s["soft"].as_f64()?, 4),
                erase: s["erase"] == true,
                // A hundredth of a pixel in the small picture that the brush paints.
                path: path
                    .map(|p| Some([js::fixed(p[0].as_f64()?, 3), js::fixed(p.get(1)?.as_f64()?, 3)]))
                    .collect::<Option<_>>()?,
            })
        };
        let area = |s: &Json| {
            if s["type"] == "brush" {
                return Some(Area::Painted {
                    strokes: s["strokes"].as_array()?.iter().map(stroke).collect::<Option<_>>()?,
                    invert: s["invert"] == true,
                });
            }
            let mut shape = Shape::read(s)?;
            for (_, part) in &mut shape.parts {
                *part = match *part {
                    Part::One(v) => Part::One(js::fixed(v, 4)),
                    Part::Pair(v) => Part::Pair(v.map(|v| js::fixed(v, 4))),
                };
            }
            Some(Area::Drawn(shape))
        };
        let mask = |m: &Json| Some((text(&m["name"]), area(&m["shape"])?, m["look"].as_object()?.clone()));
        let spot = |s: &Json| {
            Some(Spot {
                at: pair(&s["at"], 6)?,
                size: js::fixed(s["size"].as_f64()?, 6),
                from: pair(&s["from"], 6)?,
                clone: s["method"] == "clone",
            })
        };
        let mut geometry = v["geometry"].clone();
        for v in geometry.as_object_mut().into_iter().flat_map(Map::values_mut) {
            match v {
                Json::Array(l) => l.iter_mut().for_each(four),
                v => four(v),
            }
        }
        Some(Manifest {
            name: crate::to_name(&text(&v["name"])),
            engine: env!("CARGO_PKG_VERSION").into(),
            process: v["process"].as_u64().and_then(|n| u8::try_from(n).ok())?,
            photo: PhotoFile {
                file: file_name(&text(&p["file"])),
                sha256: text(&p["sha256"]),
                width: size("width")?,
                height: size("height")?,
                facts: Manifest::facts_from(&p["facts"]),
            },
            files: list(&v["files"])
                .iter()
                .map(|f| LookFile {
                    file: file_name(&text(&f["file"])),
                    sha256: text(&f["sha256"]),
                })
                .collect(),
            heal: list(&v["heal"]).iter().map(spot).collect::<Option<_>>()?,
            geometry: geometry::plain(&geometry),
            look: v["look"].as_object()?.clone(),
            masks: list(&v["masks"]).iter().map(mask).collect::<Option<_>>()?,
            output: Output {
                file: file_name(&text(&t["file"])),
                format: text(&t["format"]),
                quality: t["quality"].as_u64().and_then(|n| u8::try_from(n).ok()).unwrap_or(100),
                colours: text(&t["colours"]),
                bits: t["bits"].as_u64().and_then(|n| u8::try_from(n).ok())?,
                keep: text(&t["keep"]),
                sha256: text(&t["sha256"]),
                pixels: text(&t["pixels"]),
            },
        })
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
        for (name, area, look) in &self.masks {
            let _ = writeln!(o, "    - name: {}", quoted(name));
            area.write(&mut o);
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
        let src = Source::open_big(text.strip_prefix('\u{feff}').unwrap_or(text), file, LIMITS.manifest_size, &mut errors);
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

fn four(v: &mut Json) {
    if let Some(n) = v.as_f64() {
        *v = crate::formula::number_json(js::fixed(n, 4));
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

fn strokes(r: &mut Reader, list: &Node, process: u8) -> Vec<Stroke> {
    let Some(all) = list.seq().filter(|l| l.len() <= LIMITS.strokes) else {
        r.report(format!("\"brush\" is a list of at most {} strokes.", LIMITS.strokes), list.at);
        return vec![];
    };
    if process < 2 {
        r.report("\"brush\" needs \"process: 2\".", list.at);
    }
    let mut out = vec![];
    for n in all {
        let s = r.entries(Some(n), Some(&["size", "soft", "erase", "path"]), "A stroke");
        let at = |k: &str| get(&s, k).unwrap_or(n).at;
        let size = get(&s, "size").and_then(Node::text).and_then(share).filter(|v| (0.01..=100.0).contains(v));
        if size.is_none() {
            r.report("\"size\" is a radius from 0.01% to 100%.", at("size"));
        }
        let soft = get(&s, "soft").and_then(Node::number).filter(|v| (0.0..=100.0).contains(v));
        if soft.is_none() {
            r.report("\"soft\" is a number from 0 to 100.", at("soft"));
        }
        let erase = match get(&s, "erase").map(Node::scalar) {
            None => false,
            Some(Some(Val::YesNo(b))) => *b,
            _ => {
                r.report("\"erase\" is true or false.", at("erase"));
                false
            }
        };
        let point = |t: &str| {
            let (x, y) = t.split_once(',')?;
            let near = |t| digits(t).filter(|v: &f64| v.abs() <= 10_000.0);
            Some([near(x)?, near(y)?])
        };
        let path = get(&s, "path").and_then(Node::text);
        let path = path.and_then(|t| t.split_ascii_whitespace().take(LIMITS.stroke_points + 1).map(point).collect::<Option<Vec<_>>>());
        let Some(path) = path.filter(|p| (1..=LIMITS.stroke_points).contains(&p.len())) else {
            let most = LIMITS.stroke_points;
            r.report(
                format!("\"path\" has 1 to {most} points in % of the photo, across and down, like \"50,12.5 51,13\"."),
                at("path"),
            );
            continue;
        };
        if let (Some(size), Some(soft)) = (size, soft) {
            out.push(Stroke { size, soft, erase, path });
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
        let m = r.entries(Some(n), Some(&["name", "linear", "radial", "brush", "invert", "look"]), "A mask");
        let name = r.text(get(&m, "name"), "The name", 200);
        let painted = get(&m, "brush").map(|b| strokes(r, b, process));
        let shapes = ["linear", "radial"].iter().find_map(|s| get(&m, s));
        if let Some(shape) = shapes.filter(|_| painted.is_some()) {
            r.report("A mask has one shape: \"linear\", \"radial\" or \"brush\".", shape.at);
        }
        let Some(done) = finished(r, &m, Kind::Mask, process) else { continue };
        let area = match painted {
            Some(strokes) => Some(Area::Painted {
                strokes,
                invert: matches!(get(&m, "invert").and_then(Node::scalar), Some(Val::YesNo(true))),
            }),
            None => done.shape.map(Area::Drawn),
        };
        if let (Some(area), Some(look)) = (area, done.look) {
            masks.push((name, area, look));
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
