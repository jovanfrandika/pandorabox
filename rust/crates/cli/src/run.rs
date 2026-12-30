//! run <pipeline> <photo>: every job once, and a file for every output.
use crate::files::{open, safe, File};
use crate::manifest::{develop_of, find, pack, read_photo, sha256, store, summary, Made, Settings, COLOURS, FORMATS, KEEP};
use crate::Stop::{self, Mistake, Usage};
use crate::{show, whole_look};
use aureliano_colour::Space;
use aureliano_core::manifest::{file_name, LookFile, Manifest, Mixed, Output, PhotoFile, Step, DEVELOP};
use aureliano_core::pipeline::{Out, Pipeline};
use aureliano_core::Shape;
use aureliano_draw::{Deep, Frame, Look2};
use aureliano_photo::Exif;
use serde_json::{json, Value as Json};
use std::cell::RefCell;
use std::{collections::HashMap, fs, path::Path, rc::Rc, time::Instant};

/// A picture that was not drawn yet: outputs want it in their own colours, and the
/// jobs on top of it in all there are.
struct Here {
    input: Rc<Deep>,
    /// None: the input as it is.
    look: Option<Json>,
    steps: Vec<Step>,
}
impl Here {
    /// How large it will be.
    fn size(&self) -> (usize, usize) {
        let (w, h) = (self.input.w, self.input.h);
        self.look.as_ref().map_or((w, h), |l| Frame::read(&l["geometry"], w, h).out)
    }
    fn picture(self) -> Result<Rc<Deep>, Stop> {
        match &self.look {
            Some(look) => finished(self.input, look),
            None => Ok(self.input),
        }
    }
}
/// A look on a picture, for the jobs on top of it.
pub fn finished(photo: Rc<Deep>, look: &Json) -> Result<Rc<Deep>, Stop> {
    let (w, h, px) = draw(&photo, look, Space::Wide)?;
    drop(photo); // before the next one needs room for its small copies
    Ok(Rc::new(Deep::new(w, h, Space::Wide, px)))
}
/// Two pictures into one. The photo itself first gets the colours that jobs have.
pub fn blend(name: &str, base: Rc<Deep>, with: Rc<Deep>, b: &Mixed) -> Result<Rc<Deep>, Stop> {
    let ready = |p: Rc<Deep>| {
        if p.space == Space::Wide && p.raw.is_none() {
            Ok(p)
        } else {
            finished(p, &nothing())
        }
    };
    let (base, with) = (ready(base)?, ready(with)?);
    let mask = b.mask.as_ref().map_or(Json::Null, Shape::json);
    let px = aureliano_draw::blend(&base, &with, f32::from(b.amount) / 100.0, &mask).map_err(|e| Mistake(format!("{}: {e}", safe(name))))?;
    let (w, h) = (base.w, base.h);
    drop((base, with));
    Ok(Rc::new(Deep::new(w, h, Space::Wide, px)))
}

type Pixels = Vec<[u16; 4]>;
/// look: with its masks and geometry, for process 2.
pub fn draw(photo: &Deep, look: &Json, out: Space) -> Result<(usize, usize, Pixels), Stop> {
    let (w, h) = (photo.w, photo.h);
    let read = Look2::read(look, w, h).map_err(Mistake)?;
    let frame = Frame::read(&look["geometry"], w, h);
    let px = aureliano_draw::draw_framed(photo, &read, &frame, out);
    Ok((frame.out.0, frame.out.1, px))
}
pub fn nothing() -> Json {
    json!({ "process": 2 })
}

/// A picture that a blend needs, and how it was made.
type Part = (Rc<Deep>, Vec<Step>);
/// A blend that has one of its pictures, or none yet.
#[derive(Default)]
struct Half {
    /// It is off, so it needs nothing.
    off: bool,
    /// With its mask.
    base: Option<(Part, Option<Shape>)>,
    top: Option<Part>,
}

struct Run<'a> {
    pipeline: &'a Pipeline,
    file: &'a File,
    outputs: Vec<(Out, String)>,
    /// The jobs that lead to an output, in the order that keeps few pictures waiting.
    needed: Vec<usize>,
    waiting: RefCell<HashMap<usize, Half>>,
    exif: Option<Exif>,
    facts: Json,
    space: Space,
    photo: PhotoFile,
    /// For the manifests.
    develop: u8,
    /// Where the manifests go too.
    manifests: bool,
    /// In the pictures themselves.
    store: bool,
}

impl Run<'_> {
    /// The jobs and outputs on top of `from`, None for the photo.
    fn on(&self, from: Option<usize>, here: Here) -> Result<(), Stop> {
        let (w, h) = here.size();
        let mut facts = self.facts.clone();
        (facts["width"], facts["height"]) = (w.into(), h.into());
        let load = |p: &str| self.file.load(p);
        // A job that is off hands on what it gets, so what is on top of it belongs here.
        let (mut same, mut next, mut bases, mut tops, mut i) = (vec![from], vec![], vec![], vec![], 0);
        while i < same.len() {
            let base = same[i];
            for &n in &self.needed {
                let j = &self.pipeline.jobs[n];
                if j.blend.as_ref().is_some_and(|b| b.with == base) {
                    tops.push(n);
                }
                if j.from != base {
                    continue;
                }
                if !j.runs(&facts) {
                    println!("{}: off for this picture", safe(&j.name));
                    same.push(Some(n));
                    if j.blend.is_some() {
                        self.waiting.borrow_mut().insert(n, Half { off: true, ..Half::default() });
                    }
                    continue;
                }
                let r = j.apply(&facts, &load);
                r.errors.iter().for_each(show);
                if j.blend.is_some() {
                    if r.look.is_none() {
                        return Err(Mistake(String::new()));
                    }
                    bases.push((n, r.masks.into_iter().next().map(|m| m.shape)));
                    continue;
                }
                let mut look = whole_look(r).ok_or(Mistake(String::new()))?;
                look["process"] = json!(2);
                next.push((n, look));
            }
            i += 1;
        }
        for (o, path) in self.outputs.iter().filter(|(o, _)| same.contains(&Some(o.from))) {
            self.save(&here, o, path)?;
        }
        tops.retain(|n| !self.waiting.borrow().get(n).is_some_and(|h| h.off));
        if next.is_empty() && bases.is_empty() && tops.is_empty() {
            return Ok(());
        }
        let steps = here.steps.clone();
        let before = steps.last().map(|t| t.name.clone());
        let picture = here.picture()?;
        let mut ready = vec![];
        for (n, mask) in bases {
            let mut all = self.waiting.borrow_mut();
            let half = all.entry(n).or_default();
            half.base = Some(((picture.clone(), steps.clone()), mask));
            ready.push(n);
        }
        for n in tops {
            self.waiting.borrow_mut().entry(n).or_default().top = Some((picture.clone(), steps.clone()));
            ready.push(n);
        }
        let mut picture = Some(picture);
        let count = next.len();
        for (i, (n, look)) in next.into_iter().enumerate() {
            // The last one to need a picture gets it, so it is gone when that one is drawn.
            let input = if i + 1 == count { picture.take() } else { picture.clone() };
            let mut steps = steps.clone();
            steps.push(Step::new(&self.pipeline.jobs[n].name, before.as_deref(), &look));
            let here = Here {
                input: input.ok_or(Mistake("A job has no picture.".into()))?,
                look: Some(look),
                steps,
            };
            self.on(Some(n), here)?;
        }
        drop(picture);
        for n in ready {
            self.both(n)?;
        }
        Ok(())
    }

    /// A blend, when both its pictures are there.
    fn both(&self, n: usize) -> Result<(), Stop> {
        let half = {
            let mut all = self.waiting.borrow_mut();
            if !all.get(&n).is_some_and(|h| h.base.is_some() && h.top.is_some()) {
                return Ok(());
            }
            all.remove(&n).unwrap_or_default()
        };
        let (Some(((base, mut steps), mask)), Some((top, others))) = (half.base, half.top) else {
            return Ok(());
        };
        let j = &self.pipeline.jobs[n];
        let name = |s: &[Step]| s.last().map(|t| t.name.clone());
        let mixed = Mixed {
            with: name(&others),
            amount: j.blend.as_ref().map_or(0, |b| b.amount),
            mask,
        };
        let from = name(&steps);
        for t in others {
            if !steps.iter().any(|s| s.name == t.name) {
                steps.push(t);
            }
        }
        let input = blend(&j.name, base, top, &mixed)?;
        steps.push(Step::blend(&j.name, from.as_deref(), mixed));
        self.on(Some(n), Here { input, look: None, steps })
    }

    fn save(&self, here: &Here, o: &Out, path: &str) -> Result<(), Stop> {
        let start = Instant::now();
        let own = if self.space == Space::Srgb { Space::Srgb } else { Space::P3 };
        let s = Settings {
            format: find(&FORMATS, &o.format).unwrap_or(aureliano_photo::Format::Jpeg),
            quality: o.quality,
            colours: o.colours.as_deref().and_then(|c| find(&COLOURS, c)),
            bits: o.bits,
            keep: find(&KEEP, &o.keep).unwrap_or(aureliano_photo::Keep::Nothing),
        };
        let colours = s.colours.unwrap_or(own);
        let (w, h, px) = draw(&here.input, here.look.as_ref().unwrap_or(&nothing()), colours)?;
        let (w, h, px) = aureliano_draw::smaller(px, w, h, o.long_side as usize);
        let made = pack(w, h, px, colours, &s, self.exif.as_ref())?;
        let mut m = if self.manifests || self.store {
            Some(self.manifest(here, o, path, &s, &made))
        } else {
            None
        };
        let file = m.as_ref().filter(|_| self.store).map(|m| store(&made, m)).transpose()?;
        let file = file.as_ref().unwrap_or(&made.bytes);
        fs::write(path, file).map_err(|e| Mistake(format!("Cannot write {path}: {e}")))?;
        println!("{}: {w} x {h}, {:.1} s", safe(path), start.elapsed().as_secs_f32());
        if let Some(m) = m.as_mut().filter(|_| self.manifests) {
            m.output.sha256 = sha256(file);
            let to = manifest_for(path);
            fs::write(&to, summary(m)?).map_err(|e| Mistake(format!("Cannot write {to}: {e}")))?;
        }
        Ok(())
    }

    fn manifest(&self, here: &Here, o: &Out, path: &str, s: &Settings, made: &Made) -> Manifest {
        let mut files = vec![LookFile {
            file: file_name(&self.file.name),
            sha256: sha256(self.file.text.as_bytes()),
        }];
        for f in here
            .steps
            .iter()
            .filter_map(|t| self.pipeline.jobs.iter().find(|j| j.name == t.name))
            .flat_map(|j| j.uses())
        {
            let one = LookFile {
                file: file_name(&f.path),
                sha256: sha256(self.file.load(&f.path).unwrap_or_default().as_bytes()),
            };
            if !files.contains(&one) {
                files.push(one);
            }
        }
        // With every job off there is still a picture: the photo, drawn with nothing.
        let mut jobs = here.steps.clone();
        if jobs.is_empty() {
            jobs.push(Step::new("photo", None, &nothing()));
        }
        Manifest {
            name: aureliano_core::to_name(&format!("{}-{}", self.pipeline.name, o.name)),
            engine: env!("CARGO_PKG_VERSION").into(),
            process: 2,
            develop: self.develop,
            photo: self.photo.clone(),
            files,
            heal: vec![],
            geometry: Default::default(),
            look: Default::default(),
            masks: vec![],
            jobs,
            output: Output {
                long_side: o.long_side,
                ..crate::manifest::output(path, s, made)
            },
        }
    }
}

fn manifest_for(path: &str) -> String {
    format!("{}.yaml", path.rsplit_once('.').map_or(path, |p| p.0))
}

/// said: --photo. only: names of jobs to look at, in place of the outputs.
pub fn run(pipeline: &str, photo: &str, to: &str, said: &Json, only: &[String], manifests: bool, store: bool) -> Result<(), Stop> {
    let file = open(pipeline)?;
    let p = Pipeline::read(&file.text, &file.name, &|p| file.load(p)).map_err(|e| {
        e.iter().for_each(show);
        Mistake(String::new())
    })?;
    let outs: Vec<Out> = if only.is_empty() {
        p.outputs.clone()
    } else {
        let one = |n: &String| {
            let names: Vec<&str> = p.jobs.iter().map(|j| j.name.as_str()).collect();
            let at = names.iter().position(|j| j == n);
            at.map(|i| Out::plain(n, i))
                .ok_or(Usage(format!("There is no job \"{n}\". Use one of: {}", names.join(", "))))
        };
        only.iter().map(one).collect::<Result<_, _>>()?
    };
    if !Path::new(to).is_dir() {
        return Err(Usage(format!("{to} is not a folder. The new photos go in one, like: -o finished")));
    }
    let name = file_name(photo);
    let stem = name.rsplit_once('.').map_or(name.as_str(), |n| n.0);
    let mut outputs: Vec<(Out, String)> = vec![];
    for o in outs {
        let ext = if o.format == "png" { "png" } else { "jpg" };
        let path = Path::new(to).join(format!("{stem}-{}.{ext}", o.name)).to_string_lossy().into_owned();
        // Pictures from last time are made again; nothing that was read is written over.
        crate::not_over(&path, &[photo.to_string(), pipeline.to_string()])?;
        if manifests {
            crate::manifest::free(&manifest_for(&path), None)?;
        }
        if !outputs.iter().any(|(_, p)| *p == path) {
            outputs.push((o, path));
        }
    }
    let bytes = read_photo(photo)?;
    let mut open = aureliano_photo::open_deep(&bytes, DEVELOP).map_err(|e| Mistake(format!("{photo}: {e}")))?;
    let (w, h) = (open.w, open.h);
    crate::manifest::tell(photo, &open);
    let mut facts = open.facts();
    if let (Some(f), Some(said)) = (facts.as_object_mut(), said.as_object()) {
        f.extend(said.clone());
    }
    let mut needed: Vec<usize> = vec![];
    for n in outputs.iter().flat_map(|(o, _)| p.chain(o.from)) {
        if !needed.contains(&n) {
            needed.push(n);
        }
    }
    let run = Run {
        pipeline: &p,
        file: &file,
        needed,
        waiting: RefCell::default(),
        space: open.space,
        photo: PhotoFile {
            file: name.clone(),
            sha256: sha256(&bytes),
            width: open.original.0 as u32,
            height: open.original.1 as u32,
            facts: Manifest::facts_from(&facts),
        },
        develop: develop_of(&bytes, 2),
        facts,
        exif: open.exif.take(),
        manifests,
        store,
        outputs,
    };
    let px = std::mem::take(&mut open.rgba);
    let first = Here {
        input: Rc::new(Deep::new(w, h, open.space, px).developed(open.raw, open.develop)),
        look: None,
        steps: vec![],
    };
    run.on(None, first)
}
