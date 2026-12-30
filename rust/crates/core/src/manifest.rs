//! `kind: Edit`: everything needed to make one finished picture again, and what it
//! has to look like. Only finished numbers, no formulas and no other files.
use crate::formula::Val;
use crate::geometry;
use crate::js;
use crate::preset::{digits, finished, get, share, Entry, Kind, Part, Problem, Reader, Shape, API_VERSION};
use crate::settings::{mask_settings, settings, shapes};
use crate::write::{body, head, quoted};
use crate::yaml::{Node, Source};
use crate::LIMITS;
use serde_json::{json, Map, Value as Json};
use std::fmt::Write;

/// The facts of a photo that can go in. Not the camera or the lens: a manifest
/// is made to be shared.
const FACTS: [&str; 4] = ["iso", "aperture", "shutter", "focalLength"];

/// How new edits of RAW photos start in process 2: from plain light. Before, in 1, the light
/// had a curve too many. An edit without `develop` is from then, and keeps its look.
pub const DEVELOP: u8 = 2;

#[derive(Debug, Clone, PartialEq)]
pub struct Manifest {
    pub name: String,
    /// The version that made the picture.
    pub engine: String,
    pub process: u8,
    /// How a RAW photo starts in process 2, see `DEVELOP`. 1 when it does not say.
    pub develop: u8,
    pub photo: PhotoFile,
    pub files: Vec<LookFile>,
    pub heal: Vec<Spot>,
    pub geometry: Map<String, Json>,
    pub look: Map<String, Json>,
    pub masks: Vec<(String, Area, Map<String, Json>)>,
    /// Of a pipeline, from the photo to this picture. Then there is nothing in the
    /// geometry, the look and the masks above.
    pub jobs: Vec<Step>,
    pub output: Output,
}
/// One job: it starts from the finished picture of another one before it.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub name: String,
    /// None: the photo.
    pub from: Option<String>,
    /// In place of a geometry, a look and masks.
    pub blend: Option<Mixed>,
    pub geometry: Map<String, Json>,
    pub look: Map<String, Json>,
    pub masks: Vec<(String, Area, Map<String, Json>)>,
}
/// Another picture on top.
#[derive(Debug, Clone, PartialEq)]
pub struct Mixed {
    /// None: the photo.
    pub with: Option<String>,
    /// In %.
    pub amount: u8,
    pub mask: Option<Shape>,
}
impl Mixed {
    fn json(&self) -> Json {
        json!({ "with": self.with, "amount": self.amount, "mask": self.mask.as_ref().map(Shape::json) })
    }
}
impl Step {
    pub fn blend(name: &str, from: Option<&str>, blend: Mixed) -> Step {
        Step {
            blend: Some(blend),
            ..Step::new(name, from, &Json::Null)
        }
    }
    /// look: finished, with its geometry and masks.
    pub fn new(name: &str, from: Option<&str>, look: &Json) -> Step {
        let masks = look["masks"].as_array().into_iter().flatten().filter_map(|m| {
            Some((
                m["name"].as_str()?.to_string(),
                Area::Drawn(Shape::read(&m["shape"])?),
                m["look"].as_object()?.clone(),
            ))
        });
        let mut own = look.as_object().cloned().unwrap_or_default();
        own.remove("geometry");
        own.remove("masks");
        Step {
            name: name.into(),
            from: from.map(String::from),
            blend: None,
            geometry: Manifest::geometry_of(look),
            look: own,
            masks: masks.collect(),
        }
    }
    /// The look as the drawing wants it: one object with the masks in it.
    pub fn full_look(&self, process: u8) -> Json {
        let mut out = self.look.clone();
        if process > 1 {
            out.insert("process".into(), process.into());
        }
        if !self.geometry.is_empty() {
            out.insert("geometry".into(), self.geometry.clone().into());
        }
        if !self.masks.is_empty() {
            let list = self.masks.iter().map(|(n, s, l)| json!({ "name": n, "shape": s.json(), "look": l }));
            out.insert("masks".into(), list.collect());
        }
        out.into()
    }
    /// ind: how far in.
    fn write(&self, o: &mut String, process: u8, ind: usize) {
        if let Some(b) = &self.blend {
            let _ = writeln!(o, "      blend:\n        with: {}\n        amount: {}", job_name(b.with.as_ref()), b.amount);
            if let Some(mask) = &b.mask {
                *o += "        mask:\n";
                let mut own = String::new();
                Area::Drawn(mask.clone()).write(&mut own);
                for l in own.lines() {
                    let _ = writeln!(o, "    {l}");
                }
            }
            return;
        }
        let mut own = geometry::write(&self.geometry);
        let look = body(settings(), &self.look, 2, false);
        own += &if look.is_empty() {
            "  look: {}\n".to_string()
        } else {
            format!("  look:\n{look}")
        };
        if !self.masks.is_empty() {
            own += "  masks:\n";
        }
        for (name, area, look) in &self.masks {
            let _ = writeln!(own, "    - name: {}", quoted(name));
            area.write(&mut own);
            let look = body(mask_settings(process), look, 4, false);
            own += &if look.is_empty() {
                "      look: {}\n".to_string()
            } else {
                format!("      look:\n{look}")
            };
        }
        for l in own.lines() {
            let _ = writeln!(o, "{}{l}", " ".repeat(ind));
        }
    }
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
    /// Made smaller at the end, after all jobs. 0: not.
    pub long_side: u32,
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

/// The name of a job in a file. The photo has none.
fn job_name(n: Option<&String>) -> String {
    n.map_or("null".into(), |n| quoted(n))
}

impl Manifest {
    /// The number of the last job with this name before job `n`.
    fn earlier(&self, name: Option<&String>, n: usize) -> Option<usize> {
        self.jobs[..n].iter().rposition(|j| Some(&j.name) == name)
    }
    /// What job `n` starts from, and the picture that goes on top of it when it is a
    /// blend. None: the photo.
    pub fn inputs(&self, n: usize) -> (Option<usize>, Option<Option<usize>>) {
        let j = &self.jobs[n];
        (self.earlier(j.from.as_ref(), n), j.blend.as_ref().map(|b| self.earlier(b.with.as_ref(), n)))
    }
    /// Whether job `n` starts from the one before it, as it does when a file says nothing.
    fn follows(&self, n: usize) -> bool {
        self.jobs[n].from.as_ref() == n.checked_sub(1).map(|b| &self.jobs[b].name)
    }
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
        let mut out = json!({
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
        });
        if self.develop > 1 {
            out["develop"] = self.develop.into();
        }
        if !self.jobs.is_empty() {
            let one = |(i, j): (usize, &Step)| {
                let mut out = Map::from_iter([("name".to_string(), json!(j.name))]);
                if !self.follows(i) {
                    out.insert("from".into(), json!(j.from));
                }
                if let Some(b) = &j.blend {
                    out.insert("blend".into(), b.json());
                    return Json::from(out);
                }
                let mut look = j.full_look(self.process);
                let (geometry, masks) = ["geometry", "masks"].map(|k| look.as_object_mut().and_then(|l| l.remove(k))).into();
                out.insert("geometry".into(), geometry.unwrap_or_else(|| json!({})));
                out.insert("look".into(), look);
                out.insert("masks".into(), masks.unwrap_or_else(|| json!([])));
                out.into()
            };
            out["jobs"] = self.jobs.iter().enumerate().map(one).collect();
        }
        if t.long_side > 0 {
            out["output"]["longSide"] = t.long_side.into();
        }
        out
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
        let lies = |v: &Json| {
            let mut geometry = v["geometry"].clone();
            for v in geometry.as_object_mut().into_iter().flat_map(Map::values_mut) {
                match v {
                    Json::Array(l) => l.iter_mut().for_each(four),
                    v => four(v),
                }
            }
            geometry::plain(&geometry)
        };
        let name = |v: &Json| v.as_str().map(String::from);
        let blend = |b: &Json| {
            let mask = match area(&b["mask"]) {
                Some(Area::Drawn(shape)) => Some(shape),
                _ if b["mask"].is_null() => None,
                _ => return None,
            };
            Some(Mixed {
                with: name(&b["with"]),
                amount: b["amount"].as_u64().and_then(|n| u8::try_from(n).ok())?,
                mask,
            })
        };
        let mut jobs: Vec<Step> = vec![];
        for j in list(&v["jobs"]) {
            let mixed = !j["blend"].is_null();
            jobs.push(Step {
                name: text(&j["name"]),
                from: match j.get("from") {
                    Some(from) => name(from),
                    None => jobs.last().map(|j| j.name.clone()),
                },
                blend: if mixed { Some(blend(&j["blend"])?) } else { None },
                geometry: lies(&j),
                look: if mixed { Map::new() } else { j["look"].as_object()?.clone() },
                masks: list(&j["masks"]).iter().map(mask).collect::<Option<_>>()?,
            });
        }
        Some(Manifest {
            name: crate::to_name(&text(&v["name"])),
            engine: env!("CARGO_PKG_VERSION").into(),
            process: v["process"].as_u64().and_then(|n| u8::try_from(n).ok())?,
            develop: match &v["develop"] {
                Json::Null => 1,
                n if *n == DEVELOP => DEVELOP,
                _ => return None,
            },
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
            geometry: lies(v),
            look: v["look"].as_object()?.clone(),
            masks: list(&v["masks"]).iter().map(mask).collect::<Option<_>>()?,
            jobs,
            output: Output {
                file: file_name(&text(&t["file"])),
                format: text(&t["format"]),
                quality: t["quality"].as_u64().and_then(|n| u8::try_from(n).ok()).unwrap_or(100),
                colours: text(&t["colours"]),
                bits: t["bits"].as_u64().and_then(|n| u8::try_from(n).ok())?,
                keep: text(&t["keep"]),
                long_side: t["longSide"].as_u64().map_or(Some(0), |n| u32::try_from(n).ok())?,
                sha256: text(&t["sha256"]),
                pixels: text(&t["pixels"]),
            },
        })
    }

    /// Whether both make the same picture: a setting that is not there does nothing.
    pub fn same_look(&self, o: &Manifest) -> bool {
        let rest = |k: &str| settings().iter().find(|s| s.key == k).map_or(0.0, |s| s.rest);
        let mean = |l: &Map<String, Json>| -> Map<String, Json> {
            let mut out: Map<_, _> = l
                .iter()
                .filter(|(k, v)| *k != "process" && v.as_f64().is_some_and(|v| v != rest(k)))
                .map(|(k, v)| (k.clone(), json!(v.as_f64())))
                .collect();
            for (_, c) in crate::CURVES {
                if let Some(p) = l.get("curves").and_then(|l| crate::write::bent(&l[c])) {
                    out.insert(format!("curve {c}"), json!(p));
                }
            }
            out
        };
        let of = |l: &[(String, Area, Map<String, Json>)]| l.iter().map(|(n, s, l)| (n.clone(), s.json().to_string(), mean(l))).collect::<Vec<_>>();
        let masks = |m: &Manifest| of(&m.masks);
        let jobs = |m: &Manifest| {
            m.jobs
                .iter()
                .map(|j| (j.name.clone(), j.from.clone(), j.blend.clone(), j.geometry.clone(), mean(&j.look), of(&j.masks)))
                .collect::<Vec<_>>()
        };
        jobs(self) == jobs(o)
            && self.output.long_side == o.output.long_side
            && (self.process, self.develop) == (o.process, o.develop)
            && self.heal == o.heal
            && self.geometry == o.geometry
            && mean(&self.look) == mean(&o.look)
            && masks(self) == masks(o)
    }

    pub fn write(&self) -> String {
        let mut o = head("Edit", &self.name, "");
        let _ = writeln!(o, "  engine: {}\n  process: {}", quoted(&self.engine), self.process);
        if self.develop > 1 {
            let _ = writeln!(o, "  develop: {}", self.develop);
        }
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
        if self.jobs.is_empty() {
            let one = Step {
                name: String::new(),
                from: None,
                blend: None,
                geometry: self.geometry.clone(),
                look: self.look.clone(),
                masks: self.masks.clone(),
            };
            one.write(&mut o, self.process, 0);
        } else {
            let straight = (0..self.jobs.len()).all(|n| self.follows(n));
            o += "  jobs: # each on top of the one before it";
            o += if straight { "\n" } else { ", or of its \"from\"\n" };
        }
        for (i, j) in self.jobs.iter().enumerate() {
            let _ = writeln!(o, "    - name: {}", quoted(&j.name));
            if !self.follows(i) {
                let _ = writeln!(o, "      from: {}", job_name(j.from.as_ref()));
            }
            j.write(&mut o, self.process, 4);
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
        if t.long_side > 0 {
            let _ = writeln!(o, "    longSide: {}", t.long_side);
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
impl Reader<'_> {
    pub(crate) fn choice(&mut self, n: Option<&Node>, what: &str, list: &[&str]) -> String {
        match n.and_then(Node::text).filter(|t| list.contains(t)) {
            Some(t) => t.into(),
            None => {
                self.report(format!("{what} is one of: {}.", list.join(", ")), n.map_or(0, |n| n.at));
                String::new()
            }
        }
    }
    pub(crate) fn whole(&mut self, n: Option<&Node>, what: &str, min: f64, max: f64) -> f64 {
        match n.and_then(Node::number).filter(|v| v.fract() == 0.0 && (min..=max).contains(v)) {
            Some(v) => v,
            None => {
                self.report(format!("{what} is a whole number from {min} to {max}."), n.map_or(0, |n| n.at));
                min
            }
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
        let method = get(&s, "method").map_or("heal".into(), |n| r.choice(Some(n), "The method", &["heal", "clone"]));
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

type Settings = Map<String, Json>;
type Masks = Vec<(String, Area, Settings)>;
/// The look, geometry and masks of a manifest, or of one of its jobs.
fn step(r: &mut Reader, spec: &[Entry], process: u8) -> (Option<(Settings, Settings)>, Masks) {
    let look = finished(r, spec, Kind::Preset, process);
    let mut masks = vec![];
    for n in get(spec, "masks").and_then(Node::seq).unwrap_or(&[]) {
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
        r.report(format!("At most {most} masks fit on one photo."), get(spec, "masks").map_or(0, |n| n.at));
    }
    let look = look.and_then(|l| l.look).map(|mut look| {
        // As `plain` has it, so that a manifest that was read is like the one written.
        let geometry = geometry::plain(&look.remove("geometry").unwrap_or_default());
        (look, geometry)
    });
    (look, masks)
}

/// The job that `from` or `with` names. It has to come first, so there are no circles.
fn earlier(r: &mut Reader, n: &Node, jobs: &[Step]) -> Option<String> {
    let found = n.text().filter(|t| jobs.iter().any(|j| j.name == *t));
    if found.is_none() && !n.is_null() {
        r.report(format!("There is no job \"{}\" before this one.", js::cut(n.text().unwrap_or(""), 40)), n.at);
    }
    found.map(String::from)
}
fn mixed(r: &mut Reader, n: &Node, jobs: &[Step], process: u8) -> Option<Mixed> {
    let e = r.entries(Some(n), Some(&["with", "amount", "mask"]), "\"blend\"");
    let Some(other) = get(&e, "with") else {
        r.report("A blend needs \"with\": the job whose picture goes on top, or null for the photo.", n.at);
        return None;
    };
    let with = earlier(r, other, jobs);
    let amount = r.whole(get(&e, "amount"), "The amount", 0.0, 100.0) as u8;
    let mut mask = None;
    if let Some(n) = get(&e, "mask").filter(|n| !n.is_null()) {
        let m = r.entries(Some(n), Some(&["linear", "radial", "invert"]), "The mask of a blend");
        mask = finished(r, &m, Kind::Mask, process)?.shape;
    }
    Some(Mixed { with, amount, mask })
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
        Some(&[
            "engine", "process", "develop", "photo", "files", "heal", "geometry", "look", "masks", "jobs", "output",
        ]),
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
    let mut develop = 1;
    if let Some(n) = get(&spec, "develop") {
        if n.number() == Some(f64::from(DEVELOP)) && process > 1 {
            develop = DEVELOP;
        } else {
            r.report(
                "\"develop\" is 2 and needs \"process: 2\", or it is left out. A higher one needs a newer Pandorabox.",
                n.at,
            );
        }
    }
    let p = r.entries(
        get(&spec, "photo"),
        Some(&["file", "sha256", "width", "height", "iso", "aperture", "shutter", "focalLength"]),
        "\"photo\"",
    );
    let photo = PhotoFile {
        file: r.text(get(&p, "file"), "The file", 200),
        sha256: hash(r, get(&p, "sha256"), "The sha256 of the photo"),
        width: r.whole(get(&p, "width"), "The width", 1.0, 65535.0) as u32,
        height: r.whole(get(&p, "height"), "The height", 1.0, 65535.0) as u32,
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
    let (look, masks) = step(r, &spec, process);
    let mut jobs = vec![];
    if let Some(node) = get(&spec, "jobs").filter(|n| !n.is_null()) {
        let list = node.seq().unwrap_or(&[]);
        if process < 2 || list.is_empty() || list.len() > LIMITS.jobs {
            r.report(format!("\"jobs\" is a list of 1 to {} jobs, and needs \"process: 2\".", LIMITS.jobs), node.at);
        }
        if let Some(both) = ["geometry", "look", "masks"].iter().find_map(|k| get(&spec, k)) {
            r.report("With \"jobs\", all looks, masks and geometry are in the jobs.", both.at);
        }
        for n in list.iter().take(LIMITS.jobs) {
            let e = r.entries(Some(n), Some(&["name", "from", "blend", "geometry", "look", "masks"]), "A job");
            let name = r.text(get(&e, "name"), "The name", 200);
            let from = match get(&e, "from") {
                Some(n) => earlier(r, n, &jobs),
                None => jobs.last().map(|j: &Step| j.name.clone()),
            };
            let mut new = Step::new(&name, from.as_deref(), &Json::Null);
            if let Some(n) = get(&e, "blend").filter(|n| !n.is_null()) {
                if let Some(both) = ["geometry", "look", "masks"].iter().find_map(|k| get(&e, k)) {
                    r.report("A job with \"blend\" has no look, masks or geometry.", both.at);
                }
                new.blend = mixed(r, n, &jobs, process);
            } else if let (Some((look, geometry)), masks) = step(r, &e, process) {
                (new.look, new.geometry, new.masks) = (look, geometry, masks);
            }
            jobs.push(new);
        }
        if let Some(n) = list.iter().zip(&jobs).filter(|(_, j)| j.blend.is_some()).nth(LIMITS.blends) {
            r.report(format!("At most {} jobs have a \"blend\".", LIMITS.blends), n.0.at);
        }
    }
    let t = r.entries(
        get(&spec, "output"),
        Some(&["file", "format", "colours", "bits", "keep", "quality", "longSide", "sha256", "pixels"]),
        "\"output\"",
    );
    let format = r.choice(get(&t, "format"), "The format", &FORMATS);
    let quality = if format == "jpeg" {
        r.whole(get(&t, "quality"), "The quality", 1.0, 100.0) as u8
    } else {
        100
    };
    let bits = r.whole(get(&t, "bits"), "\"bits\"", 8.0, 16.0) as u8;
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
        colours: r.choice(get(&t, "colours"), "\"colours\"", &COLOURS),
        bits,
        keep: r.choice(get(&t, "keep"), "\"keep\"", &KEEP),
        long_side: get(&t, "longSide").map_or(0, |n| r.whole(Some(n), "\"longSide\"", 1.0, 65535.0) as u32),
        sha256,
        pixels,
    };
    let (look, geometry) = look?;
    let m = Manifest {
        name,
        engine: r.text(get(&spec, "engine"), "The engine", 40),
        process,
        develop,
        photo,
        files,
        heal,
        geometry,
        look,
        masks,
        jobs,
        output,
    };
    // Every picture but the last goes in another one.
    let mut used = vec![false; m.jobs.len()];
    for n in 0..m.jobs.len() {
        let (from, with) = m.inputs(n);
        from.into_iter().chain(with.flatten()).for_each(|i| used[i] = true);
    }
    if let Some(n) = used.iter().rev().skip(1).position(|u| !u) {
        let name = js::cut(&m.jobs[used.len() - 2 - n].name, 40);
        r.report(format!("No other job uses \"{name}\"."), get(&spec, "jobs").map_or(0, |n| n.at));
    }
    Some(m)
}
