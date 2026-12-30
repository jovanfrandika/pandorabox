//! Changes settings inside an Aureliano file and leaves the rest of the text as it
//! was: comments, formulas, spacing. The result is checked, not trusted.
use crate::formula::Val;
use crate::js;
use crate::names::to_name;
use crate::pipeline::Pipeline;
use crate::preset::{compile, Kind, Load, Part, Rendered};
use crate::settings::{mask_settings, settings, shapes, CURVES};
use crate::write::{quoted, shape_value};
use crate::yaml::{plain, Kind as Y, Node, Source};
use serde_json::{json, Value as Json};

fn points(v: &Json) -> String {
    let one = |p: &Json| {
        format!(
            "[{}]",
            p.as_array()
                .into_iter()
                .flatten()
                .map(|n| js::number(js::fixed(n.as_f64().unwrap_or(f64::NAN), 4)))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    match v.as_array() {
        Some(list) => format!("[{}]", list.iter().map(one).collect::<Vec<_>>().join(", ")),
        None => "[[0, 0], [1, 1]]".into(),
    }
}

/// The text, and places in it.
struct Text<'a>(&'a [char]);
impl Text<'_> {
    fn find(&self, c: char, from: usize) -> Option<usize> {
        self.0.get(from..)?.iter().position(|x| *x == c).map(|i| i + from)
    }
    fn line_end(&self, at: usize) -> usize {
        match self.find('\n', at) {
            None => self.0.len(),
            Some(n) if n > 0 && self.0[n - 1] == '\r' => n - 1,
            Some(n) => n,
        }
    }
    fn indent(&self, at: usize) -> String {
        let start = self.0[..at].iter().rposition(|c| *c == '\n').map_or(0, |p| p + 1);
        // What is before a key of a list item, like "- ", takes room too.
        self.0[start..at].iter().map(|c| if js::is_space(*c) { *c } else { ' ' }).collect()
    }
    fn trimmed(&self, from: usize, to: usize) -> usize {
        from + self.0[from..to].iter().rposition(|c| !js::is_space(*c)).map_or(0, |p| p + 1)
    }
    fn after_colon(&self, key: &Node) -> usize {
        self.find(':', key.end).map_or(0, |i| i + 1)
    }
    fn splice(&self, from: usize, to: usize, add: &str) -> String {
        self.0[..from].iter().copied().chain(add.chars()).chain(self.0[to..].iter().copied()).collect()
    }
    /// Where a pair stops, not counting comments after it.
    fn end_of(&self, key: &Node, v: &Node) -> usize {
        if !v.flow {
            if let Some((k, v)) = v.map().and_then(<[_]>::last) {
                return self.end_of(k, v);
            }
            if let Some(last) = v.seq().and_then(<[_]>::last) {
                return self.end_of(key, last).max(last.at);
            }
        }
        if v.end > v.at {
            self.trimmed(v.at, v.end)
        } else {
            self.after_colon(key)
        }
    }
}

fn nested(path: &[&str], value: &str, indent: &str) -> String {
    let lines: Vec<String> = path
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if i == 0 {
                format!("{p}:")
            } else {
                format!("\n{indent}{}{p}:", "  ".repeat(i))
            }
        })
        .collect();
    format!("{} {value}", lines.concat())
}
fn flow(path: &[&str], value: &str) -> String {
    path.iter().enumerate().rev().fold(
        value.to_string(),
        |v, (i, p)| if i > 0 { format!("{{ {p}: {v} }}") } else { format!("{p}: {v}") },
    )
}

fn put(text: &str, path: &[&str], value: &str) -> Option<String> {
    let mut errors = vec![];
    let src = Source::open(text, "", &mut errors);
    if !errors.is_empty() {
        return None;
    }
    put_in(&Text(&src.chars), src.root.as_ref()?, path, value)
}
/// The same from this map on.
fn put_in(t: &Text, mut map: &Node, path: &[&str], value: &str) -> Option<String> {
    for (i, name) in path.iter().enumerate() {
        let items = map.map().filter(|m| !m.is_empty())?;
        let Some((key, v)) = items.iter().find(|(k, _)| k.text() == Some(name)) else {
            let rest = &path[i..];
            if map.flow {
                return Some(t.splice(map.at + 1, map.at + 1, &format!(" {},", flow(rest, value))));
            }
            let indent = t.indent(items[0].0.at);
            let (key, v) = items.last()?;
            let at = t.line_end(t.end_of(key, v));
            return Some(t.splice(at, at, &format!("\n{indent}{}", nested(rest, value, &indent))));
        };
        let (colon, empty) = (t.after_colon(key), v.is_null() && v.at == v.end);
        if i == path.len() - 1 {
            return Some(if empty {
                t.splice(colon, colon, &format!(" {value}"))
            } else {
                t.splice(v.at, t.end_of(key, v).max(v.at), value)
            });
        }
        let rest = &path[i + 1..];
        if empty {
            if map.flow {
                return Some(t.splice(colon, colon, &format!(" {{ {} }}", flow(rest, value))));
            }
            let (indent, at) = (format!("{}  ", t.indent(key.at)), t.line_end(colon));
            return Some(t.splice(at, at, &format!("\n{indent}{}", nested(rest, value, &indent))));
        }
        if v.map().is_some_and(<[_]>::is_empty) {
            return Some(t.splice(v.at, v.end, &format!("{{ {} }}", flow(rest, value))));
        }
        map = v;
    }
    None
}

/// A part of a shape from JSON: 30 or [30, 40].
fn part(kind: &str, name: &str, v: &Json) -> Option<String> {
    let p = shapes(kind).iter().find(|p| p.name == name)?;
    let v = if p.pair {
        Part::Pair([v[0].as_f64()?, v[1].as_f64()?])
    } else {
        Part::One(v.as_f64()?)
    };
    Some(shape_value(kind, name, v))
}

/// The new text, or None when the text has mistakes. changes: part of a finished
/// look, for example { contrast: 10, curves: null }. A formula of a changed
/// setting becomes a number. For a mask also { shape }: part of its shape.
pub fn update(text: &str, changes: &Json, file: &str, load: Load, values: &Json, photo: &Json) -> Option<String> {
    let run = |t: &str| {
        let p = compile(t, file, load).ok()?;
        let r = p.render(values, photo);
        // The sliders are not about how the photo lies.
        (r.look.is_some() && p.kind != Kind::Geometry).then_some((p.kind == Kind::Mask, p.process, r))
    };
    let (mask, process, start): (bool, u8, Rendered) = run(text)?;
    let (look, shape) = (start.look?, start.shape);
    let known = if mask { mask_settings(process) } else { settings() };
    let number = |v: &Json| v.as_f64();
    let mut list: Vec<(Vec<&str>, String)> = vec![];
    for s in known {
        if let Some(v) = number(&changes[&s.key]).filter(|v| *v != s.of(&look)) {
            list.push(([&["spec", "look"], &s.path[..]].concat(), js::number(v)));
        }
    }
    let curves = changes.get("curves").filter(|_| !mask || process > 1);
    if let Some(new) = curves {
        for (name, c) in CURVES {
            let want = points(&new[c]);
            if want != points(&look["curves"][c]) {
                list.push((vec!["spec", "look", "curves", name], want));
            }
        }
    }
    let mut wanted: Vec<(&str, String)> = vec![];
    if let Some(shape) = &shape {
        for (name, v) in changes["shape"].as_object().into_iter().flatten() {
            if name == "invert" {
                let want = v.as_bool()?;
                if want != shape.invert {
                    list.push((vec!["spec", "invert"], want.to_string()));
                }
                wanted.push((name, want.to_string()));
            } else if let Some(own) = shape.part(name) {
                let want = part(shape.kind, name, v)?;
                if want != shape_value(shape.kind, name, own) {
                    list.push((vec!["spec", shape.kind, name], want.clone()));
                }
                wanted.push((name, want));
            }
        }
    }
    let mut out = text.to_string();
    for (path, value) in &list {
        out = put(&out, path, value)?;
    }
    let (.., end) = run(&out)?;
    let end_look = end.look?;
    let right = known.iter().all(|s| s.of(&end_look) == number(&changes[&s.key]).unwrap_or(s.of(&look)))
        && match &end.shape {
            Some(e) => wanted.iter().all(|(k, v)| {
                if *k == "invert" {
                    e.invert.to_string() == *v
                } else {
                    e.part(k).is_some_and(|p| shape_value(e.kind, k, p) == *v)
                }
            }),
            None => CURVES
                .iter()
                .all(|(_, c)| points(&end_look["curves"][c]) == points(&curves.unwrap_or(&look["curves"])[c])),
        };
    right.then_some(out)
}

/// Text or a number as it is written in a file.
fn scalar(v: &Json) -> Option<String> {
    let v = Val::read(v)?;
    Some(match &v {
        Val::Text(s) if matches!(plain(s), Y::Is(Val::Text(_))) && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c)) => s.clone(),
        Val::Text(s) => quoted(s),
        Val::Number(n) => js::number(*n),
        Val::YesNo(b) => b.to_string(),
    })
}

/// A pipeline with one job changed, or None when the text or the change has mistakes.
/// changes: { from: another job or null for the photo, off: yes or no, use: the number
/// of a file, values: { name: value } for that file }, and for a blend { with: another
/// job or null, amount: 0 to 100, mask: a file or null }.
/// Or one of: { add: { from, file } } or { add: { from, with, amount } } for a new job
/// with this name, { remove: true },
/// { output: name } for a new picture of this job, { removeOutput: name }.
pub fn update_pipeline(text: &str, job: &str, changes: &Json, file: &str, load: Load) -> Option<String> {
    let read = |t: &str| Pipeline::read(t, file, load).ok();
    let start = read(text)?;
    let mut want = start.json();
    if let Some(out) = structure(text, job, changes, &start, &mut want) {
        return checked(out?, &start, want, read);
    }
    let at = start.jobs.iter().position(|j| j.name == job)?;
    let mut out = text.to_string();
    if let Some(from) = changes.get("from").filter(|f| **f != want["jobs"][at]["from"]) {
        out = put(
            &out,
            &["spec", "jobs", job, "from"],
            &if from.is_null() { "null".into() } else { scalar(from)? },
        )?;
        want["jobs"][at]["from"] = from.clone();
    }
    if let Some(off) = changes.get("off").filter(|o| **o != want["jobs"][at]["off"]) {
        out = put(&out, &["spec", "jobs", job, "off"], &off.as_bool()?.to_string())?;
        want["jobs"][at]["off"] = off.clone();
    }
    for key in ["with", "amount", "mask"] {
        let Some(v) = changes.get(key) else { continue };
        let blend = want["jobs"][at].get_mut("blend")?;
        let (path, now) = (
            ["spec", "jobs", job, "blend", key],
            if key == "mask" { &blend[key]["file"] } else { &blend[key] },
        );
        if v == now {
            continue;
        }
        if key == "mask" && v.is_null() {
            // One of the two has to stay.
            let amount = blend["amount"].to_string();
            out = cut(&put(&out, &["spec", "jobs", job, "blend", "amount"], &amount)?, &path)?;
        } else {
            out = put(&out, &path, &if v.is_null() { "null".into() } else { scalar(v)? })?;
        }
        blend[key] = if key == "mask" && !v.is_null() {
            json!({ "file": v, "values": {} })
        } else {
            v.clone()
        };
    }
    if let Some(values) = changes["values"].as_object() {
        let n = usize::try_from(changes["use"].as_u64()?).ok()?;
        for (k, v) in values {
            if want["jobs"][at]["use"].get(n)?["values"].get(k) == Some(v) {
                continue;
            }
            out = put_value(&out, job, n, k, &scalar(v)?)?;
            want["jobs"][at]["use"][n]["values"][k] = v.clone();
        }
    }
    checked(out, &start, want, read)
}

/// The text, when it says what was asked for. Only lines may move.
fn checked(out: String, start: &Pipeline, mut want: Json, read: impl Fn(&str) -> Option<Pipeline>) -> Option<String> {
    let same = |v: &mut Json| {
        for j in v["jobs"].as_array_mut().into_iter().flatten() {
            j["at"] = Json::Null;
        }
    };
    let mut got = read(&out)?.json();
    same(&mut got);
    same(&mut want);
    // Without `outputs`, those follow the jobs.
    if !start.said {
        want["outputs"] = got["outputs"].clone();
    }
    (got == want).then_some(out)
}

/// The changes that make or take away a job or an output, or None when it is another change.
/// `want` becomes what the new text has to say.
fn structure(text: &str, job: &str, changes: &Json, start: &Pipeline, want: &mut Json) -> Option<Option<String>> {
    if let Some(add) = changes.get("add") {
        return Some(add_job(text, job, add, want));
    }
    if changes["remove"] == true {
        return Some(remove_job(text, job, start, want));
    }
    if let Some(name) = changes.get("output") {
        return Some(name.as_str().and_then(|name| add_output(text, job, name, start, want)));
    }
    changes.get("removeOutput").map(|name| {
        let name = name.as_str()?;
        let list = want["outputs"].as_array_mut()?;
        let n = list.iter().position(|o| o["name"] == name && o["from"] == job)?;
        list.remove(n);
        cut(text, &["spec", "outputs", name])
    })
}
fn add_job(text: &str, job: &str, add: &Json, want: &mut Json) -> Option<String> {
    let from = &add["from"];
    let jobs = want["jobs"].as_array_mut()?;
    if to_name(job) != job || jobs.iter().any(|j| j["name"] == job) {
        return None;
    }
    let first = if from.is_null() {
        String::new()
    } else {
        format!("from: {}, ", scalar(from)?)
    };
    let mut new = json!({ "name": job, "from": from, "off": false, "when": false, "use": [], "at": null });
    let what = if let Some(with) = add.get("with") {
        let amount = add["amount"].as_u64()?;
        new["blend"] = json!({ "with": with, "amount": amount, "mask": null });
        let with = if with.is_null() { "null".into() } else { scalar(with)? };
        format!("blend: {{ with: {with}, amount: {amount} }}")
    } else {
        new["use"] = json!([{ "file": add["file"].as_str()?, "values": {} }]);
        format!("use: [{}]", scalar(&add["file"])?)
    };
    jobs.push(new);
    put(text, &["spec", "jobs", job], &format!("{{ {first}{what} }}"))
}
/// What followed the job follows the one before it. An output of the photo itself cannot be.
fn remove_job(text: &str, job: &str, start: &Pipeline, want: &mut Json) -> Option<String> {
    let jobs = want["jobs"].as_array_mut()?;
    let n = jobs.iter().position(|j| j["name"] == job)?;
    let before = jobs.remove(n)["from"].clone();
    let to = if before.is_null() { "null".into() } else { scalar(&before)? };
    let mut out = cut(text, &["spec", "jobs", job])?;
    for j in jobs.iter_mut().filter(|j| j["from"] == job) {
        out = put(&out, &["spec", "jobs", j["name"].as_str()?, "from"], &to)?;
        j["from"] = before.clone();
    }
    for j in jobs.iter_mut().filter(|j| j["blend"]["with"] == job) {
        out = put(&out, &["spec", "jobs", j["name"].as_str()?, "blend", "with"], &to)?;
        j["blend"]["with"] = before.clone();
    }
    if start.said {
        let outputs = want["outputs"].as_array_mut()?;
        for o in outputs.iter_mut().filter(|o| o["from"] == job) {
            let name = o["name"].as_str()?;
            out = if before.is_null() {
                cut(&out, &["spec", "outputs", name])?
            } else {
                put(&out, &["spec", "outputs", name, "from"], &to)?
            };
            o["from"] = before.clone();
        }
        outputs.retain(|o| !o["from"].is_null());
    }
    Some(out)
}
fn add_output(text: &str, job: &str, name: &str, start: &Pipeline, want: &mut Json) -> Option<String> {
    let outputs = want["outputs"].as_array_mut()?;
    if !start.said || to_name(name) != name || outputs.iter().any(|o| o["name"] == name) {
        return None;
    }
    outputs.push(json!({ "name": name, "from": job, "format": "jpeg", "quality": 90, "colours": null, "bits": 8, "keep": "nothing", "longSide": 0 }));
    put(text, &["spec", "outputs", name], &format!("{{ from: {job} }}"))
}
/// The text without the pair at this path: whole lines, or what is between commas.
fn cut(text: &str, path: &[&str]) -> Option<String> {
    let mut errors = vec![];
    let src = Source::open(text, "", &mut errors);
    let t = Text(&src.chars);
    let mut map = src.root.as_ref()?;
    let (last, before) = path.split_last()?;
    for name in before {
        map = map.map()?.iter().find(|(k, _)| k.text() == Some(name)).map(|(_, v)| v)?;
    }
    let items = map.map()?;
    let n = items.iter().position(|(k, _)| k.text() == Some(last))?;
    let (key, v) = &items[n];
    if map.flow {
        return Some(match items.get(n + 1) {
            Some((next, _)) => t.splice(key.at, next.at, ""),
            None => t.splice(if n > 0 { t.end_of(&items[n - 1].0, &items[n - 1].1) } else { key.at }, t.end_of(key, v), ""),
        });
    }
    let from = src.chars[..key.at].iter().rposition(|c| *c == '\n').map_or(0, |p| p + 1);
    let to = t.find('\n', t.end_of(key, v)).map_or(src.chars.len(), |p| p + 1);
    Some(t.splice(from, to, ""))
}
fn put_value(text: &str, job: &str, n: usize, k: &str, value: &str) -> Option<String> {
    let mut errors = vec![];
    let src = Source::open(text, "", &mut errors);
    let t = Text(&src.chars);
    let mut node = src.root.as_ref()?;
    for name in ["spec", "jobs", job, "use"] {
        node = node.map()?.iter().find(|(k, _)| k.key() == name).map(|(_, v)| v)?;
    }
    let one = node.seq()?.get(n)?;
    if one.map().is_some() {
        return put_in(&t, one, &["values", k], value);
    }
    let path: String = src.chars.get(one.at..t.trimmed(one.at, one.end))?.iter().collect();
    Some(t.splice(
        one.at,
        one.at + path.chars().count(),
        &format!("{{ file: {path}, values: {{ {k}: {value} }} }}"),
    ))
}

/// The same text under another name, or None when it has no place for one.
pub fn rename(text: &str, name: &str) -> Option<String> {
    let name = to_name(name);
    let out = put(text, &["metadata", "name"], &name)?;
    let mut errors = vec![];
    Source::open(&out, "", &mut errors);
    errors.is_empty().then_some(out)
}
