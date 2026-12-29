//! Changes settings inside a Pandora file and leaves the rest of the text as it
//! was: comments, formulas, spacing. The result is checked, not trusted.
use crate::formula::Val;
use crate::js;
use crate::names::to_name;
use crate::pipeline::Pipeline;
use crate::preset::{compile, Kind, Load, Part, Rendered};
use crate::settings::{mask_settings, settings, shapes, CURVES};
use crate::write::{quoted, shape_value};
use crate::yaml::{plain, Kind as Y, Node, Source};
use serde_json::Value as Json;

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
        if let Some(v) = number(&changes[&s.key]).filter(|v| Some(*v) != number(&look[&s.key])) {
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
    let right = known
        .iter()
        .all(|s| number(&end_look[&s.key]) == number(&changes[&s.key]).or(number(&look[&s.key])))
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
/// of a file, values: { name: value } for that file }.
pub fn update_pipeline(text: &str, job: &str, changes: &Json, file: &str, load: Load) -> Option<String> {
    let read = |t: &str| Pipeline::read(t, file, load).ok();
    let start = read(text)?;
    let at = start.jobs.iter().position(|j| j.name == job)?;
    let mut want = start.json();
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
    // Lines move, the rest has to be what was asked for.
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
