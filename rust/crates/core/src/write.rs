//! A finished look -> a Pandora file.
use crate::formula::Val;
use crate::js;
use crate::names::to_name;
use crate::preset::{Part, Shape, API_VERSION};
use crate::settings::{mask_settings, settings, shapes, Setting, CURVES};
use crate::yaml::{plain, Kind};
use serde_json::{Map, Value as Json};
use std::fmt::Write;

/// Text that is safe between quotes in YAML, which takes JSON's.
pub(crate) fn quoted(s: &str) -> String {
    Json::from(s)
        .to_string()
        .replace('\u{7f}', "\\u007f")
        .replace('\u{85}', "\\u0085")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}
pub(crate) fn head(kind: &str, name: &str, description: &str) -> String {
    let name = to_name(name);
    // A name like 12 or true would be read as something else.
    let plain = matches!(plain(&name), Kind::Is(Val::Text(_)));
    let mut out = format!(
        "apiVersion: {API_VERSION}\nkind: {kind}\nmetadata:\n  name: {}\n",
        if plain { name } else { quoted(&name) }
    );
    if !description.is_empty() {
        let _ = writeln!(out, "  description: {}", quoted(description));
    }
    out + "spec:\n"
}

/// The points of a curve as [x, y], or None when it is a straight line.
pub(crate) fn bent(v: &Json) -> Option<Vec<[f64; 2]>> {
    let p: Vec<[f64; 2]> = v.as_array()?.iter().map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect::<Option<_>>()?;
    (p != [[0.0, 0.0], [1.0, 1.0]]).then_some(p)
}

fn process(look: &Map<String, Json>) -> String {
    look.get("process")
        .and_then(Json::as_u64)
        .filter(|p| *p > 1)
        .map_or(String::new(), |p| format!("  process: {p}\n"))
}

/// The settings that do something, `depth` steps in. `short`: rounded, for people;
/// otherwise every number comes back exactly.
pub(crate) fn body(known: &[Setting], look: &Map<String, Json>, depth: usize, short: bool) -> String {
    let points = |v: f64| js::number(if short { js::fixed(v, 4) } else { v });
    let mut body = String::new();
    let mut open: Vec<&str> = vec![];
    for s in known {
        let Some(v) = look.get(&s.key).and_then(Json::as_f64).filter(|v| *v != 0.0) else {
            continue;
        };
        let (groups, last) = s.path.split_at(s.path.len() - 1);
        let same = groups.iter().zip(&open).take_while(|(a, b)| a == b).count();
        for (i, g) in groups.iter().enumerate().skip(same) {
            let _ = writeln!(body, "{}{g}:", "  ".repeat(i + depth));
        }
        open = groups.to_vec();
        let _ = writeln!(body, "{}{}: {}", "  ".repeat(groups.len() + depth), last[0], js::number(v));
    }
    let curves: Vec<_> = CURVES
        .iter()
        .filter_map(|(n, c)| look.get("curves").and_then(|l| bent(&l[*c])).map(|p| (n, p)))
        .collect();
    if !curves.is_empty() {
        let _ = writeln!(body, "{}curves:", "  ".repeat(depth));
    }
    for (n, p) in curves {
        let _ = writeln!(body, "{}{n}:", "  ".repeat(depth + 1));
        for [x, y] in p {
            let _ = writeln!(body, "{}- [{}, {}]", "  ".repeat(depth + 2), points(x), points(y));
        }
    }
    body
}

/// YAML with only the settings that do something. Any text can be the name.
pub fn write(name: &str, description: &str, look: &Map<String, Json>) -> String {
    let body = body(settings(), look, 2, true);
    let process = process(look);
    head("Preset", name, description) + &process + if body.is_empty() { "  look: {}\n" } else { "  look:\n" } + &body
}

/// shape: as a mask renders it.
pub fn write_mask(name: &str, shape: &Shape, look: &Map<String, Json>) -> String {
    let known = look.get("process").and_then(Json::as_u64).map_or(1, |p| p as u8);
    let mut out = head("Mask", name, "") + &process(look) + &format!("  {}:\n", shape.kind);
    for p in shapes(shape.kind) {
        let Some(v) = shape.part(p.name) else { continue };
        let same = p.default.is_some_and(|d| v == if p.pair { Part::Pair(d) } else { Part::One(d[0]) });
        if !same {
            let _ = writeln!(out, "    {}: {}", p.name, shape_value(shape.kind, p.name, v));
        }
    }
    if shape.invert {
        out += "  invert: true\n";
    }
    out += "  look:\n";
    out += &body(mask_settings(known), look, 2, true);
    out
}

/// One part of a shape as YAML: [50%, 12.5%].
pub fn shape_value(kind: &str, name: &str, v: Part) -> String {
    let Some(p) = shapes(kind).iter().find(|p| p.name == name) else {
        return String::new();
    };
    let one = |n: f64| format!("{}{}", js::number(js::fixed(js::clamp(n, p.min, p.max), 2)), if p.percent { "%" } else { "" });
    match v {
        Part::One(v) => one(v),
        Part::Pair([a, b]) if p.one && one(a) == one(b) => one(a),
        Part::Pair([a, b]) => format!("[{}, {}]", one(a), one(b)),
    }
}
