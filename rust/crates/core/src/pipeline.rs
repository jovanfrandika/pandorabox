//! `kind: Pipeline`: Aureliano files in jobs, one job on top of another, and the
//! pictures that come out. Every job starts from the finished picture of another
//! one, or from the photo, so what it does cannot change what came before it. A job
//! with `blend` puts a second picture on the one it starts from.
use crate::apply::{apply, Applied, Input};
use crate::manifest::{COLOURS, FORMATS, KEEP};
use crate::names::{is_name, to_name};
use crate::preset::{get, photo_facts, resolve_path, Amount, Entry, Load, Problem, Reader, Type, API_VERSION, LIMITS};
use crate::settings::PHOTO;
use crate::yaml::{Node, Place, Source};
use crate::{formula, js};
use serde_json::{json, Map, Value as Json};

#[derive(Debug, Clone)]
pub struct Pipeline {
    pub name: String,
    pub description: String,
    pub jobs: Vec<Job>,
    pub outputs: Vec<Out>,
    /// Whether the file has `outputs`.
    pub(crate) said: bool,
}
#[derive(Debug, Clone)]
pub struct Job {
    pub name: String,
    /// The number of the job it builds on. None: the photo.
    pub from: Option<usize>,
    pub files: Vec<Use>,
    /// In place of files.
    pub blend: Option<Blend>,
    /// Switched off by hand, whatever `when` says.
    pub off: bool,
    when: Option<Amount>,
    place: Place,
}
/// Another picture on top of the one the job starts from.
#[derive(Debug, Clone)]
pub struct Blend {
    /// The number of its job. None: the photo.
    pub with: Option<usize>,
    /// How much of it, in %.
    pub amount: u8,
    /// Where. Only the shape of the mask counts.
    pub mask: Option<Use>,
}
/// A file and what its values are set to.
#[derive(Debug, Clone)]
pub struct Use {
    /// From the folder that `load` looks in.
    pub path: String,
    pub values: Json,
    place: Place,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Out {
    pub name: String,
    pub from: usize,
    pub format: String,
    pub quality: u8,
    /// None: those of the photo.
    pub colours: Option<String>,
    pub bits: u8,
    pub keep: String,
    /// 0: as large as it is.
    pub long_side: u32,
}
impl Out {
    /// A job as a file, when nothing is said about how.
    pub fn plain(name: &str, from: usize) -> Out {
        Out {
            name: name.into(),
            from,
            format: "jpeg".into(),
            quality: 90,
            colours: None,
            bits: 8,
            keep: "nothing".into(),
            long_side: 0,
        }
    }
}

impl Job {
    /// Whether it does anything to this photo. photo: about the picture it starts from.
    pub fn runs(&self, photo: &Json) -> bool {
        !self.off && self.when.as_ref().is_none_or(|w| w.yes(&photo_facts(photo)))
    }
    /// Every file it needs, also the mask of a blend.
    pub fn uses(&self) -> impl Iterator<Item = &Use> {
        self.files.iter().chain(self.blend.iter().filter_map(|b| b.mask.as_ref()))
    }
    /// Its files on the picture it starts from. Every mistake says where it is.
    /// Of a blend: only its mask.
    pub fn apply(&self, photo: &Json, load: Load) -> Applied {
        let texts: Vec<String> = self.uses().map(|f| load(&f.path).unwrap_or_default()).collect();
        let list: Vec<Input> = self
            .uses()
            .zip(&texts)
            .map(|(f, text)| Input {
                file: &f.path,
                text,
                values: &f.values,
                load,
            })
            .collect();
        let mut out = apply(&list, photo);
        // A wrong value has no line in the file itself: it is the pipeline that sets it.
        for e in &mut out.errors {
            if let Some(f) = self.uses().find(|f| e.line.is_none() && e.file.as_ref() == Some(&f.path)) {
                *e = f.place.problem(format!("{}: {}", f.path, e.message));
            } else if e.file.is_none() {
                *e = self.place.problem(e.message.clone());
            }
        }
        let mask = self.blend.as_ref().and_then(|b| b.mask.as_ref());
        if let Some(f) = mask.filter(|_| out.errors.is_empty() && out.masks.len() != 1) {
            out.errors.push(
                f.place
                    .problem(format!("{}: the mask of a blend is a file of \"kind: Mask\".", js::cut(&f.path, 100))),
            );
            out.look = None;
        }
        out
    }
}

impl Pipeline {
    /// The file, and a look at everything it uses.
    pub fn read(text: &str, file: &str, load: Load) -> Result<Pipeline, Vec<Problem>> {
        let mut errors = vec![];
        let src = Source::open(text.strip_prefix('\u{feff}').unwrap_or(text), file, &mut errors);
        if !errors.is_empty() {
            return Err(errors);
        }
        let mut r = Reader {
            src: &src,
            errors: &mut errors,
        };
        let found = read(&mut r, file, load);
        let Some(p) = found.filter(|_| errors.is_empty()) else { return Err(errors) };
        for j in &p.jobs {
            for e in j.apply(&Json::Null, load).errors {
                if !errors.contains(&e) && errors.len() < LIMITS.errors {
                    errors.push(e);
                }
            }
        }
        if errors.is_empty() {
            Ok(p)
        } else {
            Err(errors)
        }
    }
    /// Everything in it, for another program. `when` is only whether there is one.
    pub fn json(&self) -> Json {
        let of = |n: Option<usize>| n.map(|n| &self.jobs[n].name);
        let file = |f: &Use| json!({ "file": f.path, "values": f.values });
        let job = |j: &Job| {
            let mut out = json!({
                "name": j.name, "from": of(j.from), "off": j.off, "when": j.when.is_some(),
                "use": j.files.iter().map(file).collect::<Json>(),
                "at": { "line": j.place.line, "column": j.place.column },
            });
            if let Some(b) = &j.blend {
                out["blend"] = json!({ "with": of(b.with), "amount": b.amount, "mask": b.mask.as_ref().map(file) });
            }
            out
        };
        let out = |o: &Out| {
            json!({
                "name": o.name, "from": self.jobs[o.from].name, "format": o.format, "quality": o.quality,
                "colours": o.colours, "bits": o.bits, "keep": o.keep, "longSide": o.long_side,
            })
        };
        json!({
            "name": self.name, "description": self.description,
            "jobs": self.jobs.iter().map(job).collect::<Json>(),
            "outputs": self.outputs.iter().map(out).collect::<Json>(),
        })
    }
    /// This job and all it needs, see `order`.
    pub fn chain(&self, job: usize) -> Vec<usize> {
        let inputs: Vec<Vec<usize>> = self.jobs.iter().map(|j| j.inputs().collect()).collect();
        order(&inputs, job)
    }
    /// Jobs that are in no picture.
    pub fn idle(&self) -> Vec<Problem> {
        let used: Vec<usize> = self.outputs.iter().flat_map(|o| self.chain(o.from)).collect();
        let left = self.jobs.iter().enumerate().filter(|(i, _)| !used.contains(i));
        left.map(|(_, j)| j.place.problem(format!("No output needs \"{}\", so it is skipped.", j.name)))
            .collect()
    }
}

impl Job {
    /// The jobs it starts from, without the photo.
    fn inputs(&self) -> impl Iterator<Item = usize> {
        self.from.into_iter().chain(self.blend.as_ref().and_then(|b| b.with))
    }
}
/// `job` and all it needs, each after the ones it starts from. inputs: those of every job,
/// without circles. Pictures are large, so few should wait at a time: of two inputs, the one
/// that needs more pictures itself comes first.
pub fn order(inputs: &[Vec<usize>], job: usize) -> Vec<usize> {
    fn needs(inputs: &[Vec<usize>], job: usize, known: &mut [usize]) -> usize {
        if known[job] == 0 {
            let mut list: Vec<usize> = inputs[job].iter().map(|j| needs(inputs, *j, known)).collect();
            list.sort_by(|a, b| b.cmp(a));
            known[job] = list.iter().enumerate().map(|(waiting, n)| n + waiting).max().unwrap_or(1);
        }
        known[job]
    }
    fn before(inputs: &[Vec<usize>], job: usize, known: &mut [usize], out: &mut Vec<usize>) {
        if !out.contains(&job) {
            let mut list = inputs[job].clone();
            list.sort_by_key(|j| std::cmp::Reverse(needs(inputs, *j, known)));
            list.into_iter().for_each(|j| before(inputs, j, known, out));
            out.push(job);
        }
    }
    let mut out = vec![];
    before(inputs, job, &mut vec![0; inputs.len()], &mut out);
    out
}

/// `kind: Pipeline`, also when there are mistakes in the file.
pub fn is_pipeline(text: &str) -> bool {
    text.lines().any(|l| {
        let v = l.strip_prefix("kind:").map(|v| v.split(" #").next().unwrap_or("").trim());
        v.is_some_and(|v| v.trim_matches(['"', '\'']) == "Pipeline")
    })
}

fn name(r: &mut Reader, n: &str, at: usize, what: &str) -> bool {
    if is_name(n) {
        return true;
    }
    r.report(
        format!("The name of {what} has small letters, numbers and dashes, at most 40, like \"{}\".", to_name(n)),
        at,
    );
    false
}

fn read(r: &mut Reader, file: &str, load: Load) -> Option<Pipeline> {
    let src = r.src;
    let top = r.entries(src.root.as_ref(), Some(&["apiVersion", "kind", "metadata", "spec"]), "A Pipeline");
    if get(&top, "apiVersion").and_then(Node::text) != Some(API_VERSION) || get(&top, "kind").and_then(Node::text) != Some("Pipeline") {
        r.report(format!("A pipeline starts with \"apiVersion: {API_VERSION}\" and \"kind: Pipeline\"."), 0);
        return None;
    }
    let meta = r.entries(get(&top, "metadata"), Some(&["name", "description"]), "\"metadata\"");
    let own = r.text(get(&meta, "name"), "The name", LIMITS.text);
    if own.is_empty() {
        r.report(
            "Give it a name under \"metadata\", like \"name: harbour\".",
            get(&top, "metadata").map_or(0, |n| n.at),
        );
    } else {
        name(r, &own, get(&meta, "name").map_or(0, |n| n.at), "a pipeline");
    }
    let description = r.text(get(&meta, "description"), "The description", 500);
    let spec = r.entries(get(&top, "spec"), Some(&["jobs", "outputs"]), "The spec of a pipeline");
    let list = r.entries(get(&spec, "jobs"), None, "\"jobs\"");
    if list.is_empty() {
        r.report(
            "A pipeline needs \"jobs\": each has a name, and \"use\" with Aureliano files.",
            get(&top, "spec").map_or(0, |n| n.at),
        );
        return None;
    }
    if list.len() > LIMITS.jobs {
        r.report(format!("A pipeline can have at most {} jobs.", LIMITS.jobs), list[LIMITS.jobs].2);
        return None;
    }
    let names: Vec<&str> = list.iter().map(|(n, ..)| n.as_str()).collect();
    let mut jobs = vec![];
    for (n, node, at) in &list {
        name(r, n, *at, "a job");
        jobs.push(job(r, n, node, *at, &names, file, load));
    }
    if !r.errors.is_empty() {
        return None;
    }
    if let Some(n) = jobs.iter().enumerate().filter(|(_, j)| j.blend.is_some()).nth(LIMITS.blends) {
        r.report(format!("A pipeline can have at most {} jobs with \"blend\".", LIMITS.blends), list[n.0].2);
        return None;
    }
    // Going back from any job has to end at the photo, not at the job itself.
    for (i, (n, _, at)) in list.iter().enumerate() {
        let mut seen = vec![];
        let mut next: Vec<usize> = jobs[i].inputs().collect();
        while let Some(j) = next.pop() {
            if !seen.contains(&j) {
                seen.push(j);
                next.extend(jobs[j].inputs());
            }
        }
        if seen.contains(&i) {
            let how = if jobs.iter().any(|j| j.blend.is_some()) {
                "the jobs it starts from"
            } else {
                "the \"from\" of the jobs before it"
            };
            r.report(format!("\"{n}\" builds on itself, through {how}."), *at);
            return None;
        }
    }
    let ends = get(&spec, "outputs").filter(|n| !n.is_null());
    let outputs = if ends.is_some() {
        let list = r.entries(ends, None, "\"outputs\"");
        if list.is_empty() || list.len() > LIMITS.jobs {
            r.report(
                format!("\"outputs\" has 1 to {} pictures, each with a name and a \"from\".", LIMITS.jobs),
                ends.map_or(0, |n| n.at),
            );
        }
        list.iter().filter_map(|e| output(r, e, &names)).collect()
    } else {
        let last = (0..jobs.len()).filter(|i| jobs.iter().all(|j| j.inputs().all(|j| j != *i)));
        last.map(|i| Out::plain(names[i], i)).collect()
    };
    Some(Pipeline {
        name: own,
        description,
        jobs,
        outputs,
        said: ends.is_some(),
    })
}

/// The number of the job that `from` names.
fn from(r: &mut Reader, n: &Node, names: &[&str]) -> Option<usize> {
    let said = n.text().unwrap_or("");
    let found = names.iter().position(|j| *j == said);
    if found.is_none() {
        let near = formula::suggest(said, names.iter().copied());
        r.report(format!("There is no job \"{}\".{near}", js::cut(said, 40)), n.at);
    }
    found
}

fn job(r: &mut Reader, n: &str, node: &Node, at: usize, names: &[&str], file: &str, load: Load) -> Job {
    let e = r.entries(Some(node), Some(&["from", "off", "when", "use", "blend"]), "A job");
    let place = r.src.place(at);
    let from = get(&e, "from").filter(|n| !n.is_null()).and_then(|n| from(r, n, names));
    let scope = formula::Scope {
        values: vec![],
        photo: PHOTO.iter().map(|(k, t): &(&str, Type)| ((*k).into(), *t)).collect(),
    };
    let when = get(&e, "when").filter(|n| !n.is_null()).and_then(|n| r.test(n, &scope, "\"when\""));
    let off = match get(&e, "off").filter(|n| !n.is_null()) {
        Some(n) => match n.scalar() {
            Some(formula::Val::YesNo(b)) => *b,
            _ => {
                r.report("\"off\" is true or false. For a formula there is \"when\".", n.at);
                false
            }
        },
        None => false,
    };
    let blend = get(&e, "blend").filter(|n| !n.is_null());
    let list = get(&e, "use").and_then(Node::seq).unwrap_or(&[]);
    if let (Some(_), Some(both)) = (blend, get(&e, "use")) {
        r.report("A job has \"use\" or \"blend\", not both. Put the files in a job of their own.", both.at);
    } else if blend.is_none() && (list.is_empty() || list.len() > LIMITS.more_files) {
        r.report(
            format!("A job needs \"use\": a list of 1 to {} Aureliano files, like [film.yaml].", LIMITS.more_files),
            get(&e, "use").map_or(at, |n| n.at),
        );
    }
    let files = list.iter().take(LIMITS.more_files).filter_map(|n| used(r, n, file, load)).collect();
    let blend = blend.and_then(|n| blended(r, n, from, names, file, load));
    Job {
        name: n.into(),
        from,
        files,
        blend,
        off,
        when,
        place,
    }
}

/// { with: dark, amount: 60, mask: sky.yaml }
fn blended(r: &mut Reader, n: &Node, first: Option<usize>, names: &[&str], file: &str, load: Load) -> Option<Blend> {
    let e = r.entries(Some(n), Some(&["with", "amount", "mask"]), "\"blend\"");
    let Some(other) = get(&e, "with") else {
        r.report("A blend needs \"with\": the job whose picture goes on top, or null for the photo.", n.at);
        return None;
    };
    let with = if other.is_null() { None } else { Some(from(r, other, names)?) };
    if with == first {
        r.report("A blend needs two pictures, but \"from\" and \"with\" are the same one.", other.at);
    }
    let (amount, mask) = (get(&e, "amount"), get(&e, "mask").filter(|n| !n.is_null()));
    if amount.is_none() && mask.is_none() {
        r.report("A blend needs an \"amount\" from 0 to 100, a \"mask\", or both.", n.at);
    }
    Some(Blend {
        with,
        amount: amount.map_or(100.0, |n| r.whole(Some(n), "The amount", 0.0, 100.0)) as u8,
        mask: mask.and_then(|n| used(r, n, file, load)),
    })
}

/// film.yaml, or { file: film.yaml, values: { strength: 30 } }
fn used(r: &mut Reader, n: &Node, file: &str, load: Load) -> Option<Use> {
    let (mut path, mut values) = (Some(n), Map::new());
    if n.map().is_some() {
        let e = r.entries(Some(n), Some(&["file", "values"]), "A file of a job");
        path = get(&e, "file");
        for (k, v, _) in r.entries(get(&e, "values"), None, "\"values\"").into_iter().take(LIMITS.values) {
            match v.scalar() {
                Some(v) => _ = values.insert(k, v.json()),
                None => r.report(format!("\"{}\" is a number, text, true or false.", js::cut(&k, 40)), v.at),
            }
        }
    }
    let at = path.map_or(n.at, |n| n.at);
    let Some(path) = path.and_then(Node::text).and_then(|t| resolve_path(file, t)) else {
        r.report("A file is a path in the same folder or project, like looks/film.yaml.", at);
        return None;
    };
    match load(&path) {
        None => r.report(format!("Cannot find \"{}\".", js::cut(&path, 100)), at),
        Some(t) if is_pipeline(&t) => r.report("A pipeline cannot use another pipeline.", at),
        Some(_) => {}
    }
    Some(Use {
        path,
        values: values.into(),
        place: r.src.place(at),
    })
}

fn output(r: &mut Reader, (n, node, at): &Entry, names: &[&str]) -> Option<Out> {
    name(r, n, *at, "an output");
    let known = ["from", "format", "quality", "colours", "bits", "keep", "longSide"];
    let e = r.entries(Some(node), Some(&known), "An output");
    let Some(job) = get(&e, "from").filter(|n| !n.is_null()) else {
        r.report("An output needs \"from\": the job it shows.", *at);
        return None;
    };
    let mut o = Out::plain(n, from(r, job, names)?);
    if let Some(n) = get(&e, "format") {
        o.format = r.choice(Some(n), "The format", &FORMATS);
    }
    if let Some(n) = get(&e, "quality") {
        o.quality = r.whole(Some(n), "The quality", 1.0, 100.0) as u8;
        if o.format == "png" {
            r.report("Only a JPEG has a quality.", n.at);
        }
    }
    if let Some(n) = get(&e, "colours") {
        o.colours = Some(r.choice(Some(n), "\"colours\"", &COLOURS));
    }
    if let Some(n) = get(&e, "bits") {
        o.bits = r.whole(Some(n), "\"bits\"", 8.0, 16.0) as u8;
        if o.bits != 8 && !(o.bits == 16 && o.format == "png") {
            r.report("\"bits\" is 8, or 16 for a PNG.", n.at);
        }
    }
    if let Some(n) = get(&e, "keep") {
        o.keep = r.choice(Some(n), "\"keep\"", &KEEP);
    }
    if let Some(n) = get(&e, "longSide") {
        o.long_side = r.whole(Some(n), "\"longSide\"", 1.0, 65535.0) as u32;
    }
    Some(o)
}
