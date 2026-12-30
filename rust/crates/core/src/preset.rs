//! Reads an Aureliano file, and the ones it extends, into a preset that can be
//! rendered for a photo.
use crate::formula::{self, compile_formula, number_json, suggest, Facts, Scope, Val};
use crate::geometry::{Kind as Geo, CORNERS, GEOMETRY, SMALLEST};
use crate::js;
use crate::names::{is_name, to_name};
use crate::settings::{mask_settings, settings, shapes, ShapePart, CURVES, PHOTO, SHAPE_NAMES};
use crate::yaml::{Kind as Y, Node, Place, Source};
use serde_json::{json, Map, Value as Json};

pub const API_VERSION: &str = "aureliano/v1";

pub struct Limits {
    pub file_size: usize,
    pub nesting: usize,
    pub files: usize,
    pub masks: usize,
    /// With process 2.
    pub more_files: usize,
    pub more_masks: usize,
    pub extends: usize,
    pub values: usize,
    pub options: usize,
    pub text: usize,
    pub points: usize,
    /// Healed spots in a manifest.
    pub spots: usize,
    /// Of one brush in a manifest, and the points of one of them.
    pub strokes: usize,
    pub stroke_points: usize,
    /// A manifest with brushes is long.
    pub manifest_size: usize,
    /// Of a pipeline, and the pictures it makes.
    pub jobs: usize,
    /// Jobs of a pipeline that put two pictures together: one has to wait for the other.
    pub blends: usize,
    pub gap: f64,
    /// More mistakes than this are not looked for.
    pub errors: usize,
}
pub const LIMITS: Limits = Limits {
    file_size: 64 * 1024,
    nesting: 40,
    files: 20,
    masks: 8,
    more_files: 40,
    more_masks: 32,
    extends: 8,
    values: 50,
    options: 50,
    text: 200,
    points: 16,
    spots: 100,
    strokes: 500,
    stroke_points: 2000,
    manifest_size: 8 * 1024 * 1024,
    jobs: 20,
    blends: 8,
    gap: 0.01,
    errors: 50,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub message: String,
    pub file: Option<String>,
    pub line: Option<usize>,
    pub column: Option<usize>,
}
impl Problem {
    pub fn plain(message: impl Into<String>) -> Problem {
        Problem {
            message: message.into(),
            file: None,
            line: None,
            column: None,
        }
    }
    pub fn json(&self) -> Json {
        json!({ "message": self.message, "file": self.file, "line": self.line, "column": self.column })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Number,
    Text,
    YesNo,
    Choice,
}
impl Type {
    pub const ALL: [Type; 4] = [Type::Number, Type::Text, Type::YesNo, Type::Choice];
    pub fn name(self) -> &'static str {
        match self {
            Type::Number => "number",
            Type::Text => "text",
            Type::YesNo => "yes/no",
            Type::Choice => "choice",
        }
    }
    fn in_formula(self) -> Type {
        if self == Type::Choice {
            Type::Text
        } else {
            self
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Preset,
    Mask,
    /// How the photo is turned, cropped and made smaller.
    Geometry,
}
impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Preset, Kind::Mask, Kind::Geometry];
    pub fn name(self) -> &'static str {
        match self {
            Kind::Preset => "Preset",
            Kind::Mask => "Mask",
            Kind::Geometry => "Geometry",
        }
    }
    fn small(self) -> &'static str {
        match self {
            Kind::Preset => "preset",
            Kind::Mask => "mask",
            Kind::Geometry => "geometry",
        }
    }
}

/// A value that people can change.
#[derive(Debug, Clone)]
pub struct Def {
    pub key: String,
    pub kind: Type,
    pub default: Val,
    pub label: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub options: Option<Vec<String>>,
}
impl Def {
    /// Why v cannot be this value, or ''.
    fn wrong(&self, v: Option<&Val>) -> String {
        let (key, kind) = (&self.key, self.kind.in_formula());
        let Some(v) = v.filter(|v| v.kind() == kind && !matches!(v, Val::Number(n) if !n.is_finite())) else {
            return format!("\"{key}\" must be a {}.", kind.name());
        };
        match (v, self.kind) {
            (Val::Number(n), _) => {
                let (min, max) = (self.min.unwrap_or(0.0), self.max.unwrap_or(100.0));
                if *n < min || *n > max {
                    format!("\"{key}\" goes from {} to {}.", js::number(min), js::number(max))
                } else {
                    String::new()
                }
            }
            (Val::Text(s), Type::Choice) => {
                let options = self.options.as_deref().unwrap_or(&[]);
                if options.contains(s) {
                    String::new()
                } else {
                    format!("\"{key}\" is one of: {}.", options.join(", "))
                }
            }
            (Val::Text(s), _) if js::len(s) > LIMITS.text => format!("\"{key}\" can have at most {} characters.", LIMITS.text),
            _ => String::new(),
        }
    }
    pub fn json(&self) -> Json {
        let mut out = Map::new();
        out.insert("key".into(), self.key.as_str().into());
        out.insert("type".into(), self.kind.name().into());
        out.insert("default".into(), self.default.json());
        out.insert("label".into(), self.label.as_str().into());
        if let (Some(a), Some(b)) = (self.min, self.max) {
            out.insert("min".into(), number_json(a));
            out.insert("max".into(), number_json(b));
        }
        if let Some(o) = &self.options {
            out.insert("options".into(), o.clone().into());
        }
        out.into()
    }
}

/// A number or a formula.
#[derive(Debug, Clone)]
pub(crate) struct Amount {
    run: Run,
    place: Place,
}
impl Amount {
    /// For what `test` read.
    pub(crate) fn yes(&self, photo: &Facts) -> bool {
        match &self.run {
            Run::Is(v) => *v == 1.0,
            Run::Formula(f) | Run::Test(f) => f.run(photo) == Some(Val::YesNo(true)),
        }
    }
}
#[derive(Debug, Clone)]
enum Run {
    Is(f64),
    Formula(Box<formula::Node>),
    /// Yes is 1.
    Test(Box<formula::Node>),
}
#[derive(Debug, Clone)]
struct Curve {
    points: Vec<[Amount; 2]>,
    place: Place,
}
/// Items by name, in the order they came. Setting one again keeps its turn.
#[derive(Debug, Clone)]
struct Named<T>(Vec<(String, T)>);
impl<T> Named<T> {
    fn get(&self, k: &str) -> Option<&T> {
        self.0.iter().find(|(n, _)| n == k).map(|(_, v)| v)
    }
    fn set(&mut self, k: &str, v: T) {
        match self.0.iter_mut().find(|(n, _)| n == k) {
            Some((_, old)) => *old = v,
            None => self.0.push((k.into(), v)),
        }
    }
}

#[derive(Debug, Clone)]
struct ShapeParts {
    kind: Option<&'static str>,
    parts: Named<(Vec<Amount>, Place)>,
    invert: bool,
}

#[derive(Debug, Clone)]
pub struct Preset {
    pub kind: Kind,
    pub name: String,
    pub description: String,
    /// How the photo is drawn: 1 when it does not say.
    pub process: u8,
    pub values: Vec<Def>,
    /// Where its name is: line and column.
    pub at: (usize, usize),
    settings: Named<Amount>,
    curves: Named<Curve>,
    /// By name; a crop has four numbers.
    geometry: Named<(Vec<Amount>, Place)>,
    shape: ShapeParts,
}

/// The shape of a mask with its numbers worked out.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub kind: &'static str,
    pub parts: Vec<(&'static str, Part)>,
    pub invert: bool,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part {
    One(f64),
    Pair([f64; 2]),
}
impl Shape {
    pub fn part(&self, name: &str) -> Option<Part> {
        self.parts.iter().find(|(n, _)| *n == name).map(|(_, p)| *p)
    }
    /// The other way around from `json`.
    pub fn read(v: &Json) -> Option<Shape> {
        let kind = SHAPE_NAMES.into_iter().find(|k| v["type"] == *k)?;
        let part = |p: &ShapePart| {
            let v = &v[p.name];
            let part = if p.pair {
                Part::Pair([v[0].as_f64()?, v[1].as_f64()?])
            } else {
                Part::One(v.as_f64()?)
            };
            Some((p.name, part))
        };
        Some(Shape {
            kind,
            parts: shapes(kind).iter().map(part).collect::<Option<_>>()?,
            invert: v["invert"] == true,
        })
    }
    pub fn json(&self) -> Json {
        let mut out = Map::new();
        out.insert("type".into(), self.kind.into());
        for (n, p) in &self.parts {
            out.insert(
                (*n).into(),
                match p {
                    Part::One(v) => number_json(*v),
                    Part::Pair([a, b]) => json!([number_json(*a), number_json(*b)]),
                },
            );
        }
        out.insert("invert".into(), self.invert.into());
        out.into()
    }
}

/// look: a flat JSON object, null when there are errors.
#[derive(Debug, Clone)]
pub struct Rendered {
    pub look: Option<Map<String, Json>>,
    pub shape: Option<Shape>,
    pub errors: Vec<Problem>,
}

/// The text of a file named in `extends`, or None.
pub type Load<'a> = &'a dyn Fn(&str) -> Option<String>;

/// A path in `extends`, relative to the file it is in. None when it leaves the folder.
pub fn resolve_path(from: &str, to: &str) -> Option<String> {
    if to.is_empty() || js::len(to) > 300 || to.starts_with('/') || to.contains(['\\', ':', '\0']) {
        return None;
    }
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for p in to.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(p),
        }
    }
    Some(parts.join("/")).filter(|p| !p.is_empty())
}

/// 12.5% -> 12.5
pub(crate) fn share(t: &str) -> Option<f64> {
    digits(t.strip_suffix('%')?)
}
/// A number with nothing but digits, one point and a minus.
pub(crate) fn digits(t: &str) -> Option<f64> {
    let d = t.strip_prefix('-').unwrap_or(t);
    let (w, f) = d.split_once('.').unwrap_or((d, "0"));
    let ok = [w, f].iter().all(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()));
    ok.then(|| t.parse().ok()).flatten()
}

pub(crate) type Entry<'a> = (String, &'a Node, usize);

pub(crate) fn get<'n>(list: &[Entry<'n>], k: &str) -> Option<&'n Node> {
    list.iter().rfind(|(n, ..)| n == k).map(|(_, v, _)| *v)
}

/// Reports problems in one file.
pub(crate) struct Reader<'a> {
    pub(crate) src: &'a Source,
    pub(crate) errors: &'a mut Vec<Problem>,
}

impl Reader<'_> {
    pub(crate) fn report(&mut self, message: impl Into<String>, at: usize) {
        if self.errors.len() < LIMITS.errors {
            self.errors.push(self.src.place(at).problem(message));
        }
    }

    /// Name, value and place of each entry of a map; reports names not in `known`.
    pub(crate) fn entries<'n>(&mut self, node: Option<&'n Node>, known: Option<&[&str]>, what: &str) -> Vec<Entry<'n>> {
        let Some(node) = node.filter(|n| !n.is_null()) else { return vec![] };
        let Some(map) = node.map() else {
            self.report(format!("{what} needs settings inside it, one per line."), node.at);
            return vec![];
        };
        let mut out = vec![];
        for (key, value) in map {
            if self.errors.len() >= LIMITS.errors {
                break;
            }
            let name = key.key();
            match known {
                Some(k) if !k.contains(&name.as_str()) => self.report(
                    format!("{what} has no \"{}\".{}", js::cut(&name, 40), suggest(&name, k.iter().copied())),
                    key.at,
                ),
                _ => out.push((name, value, key.at)),
            }
        }
        out
    }

    pub(crate) fn text(&mut self, node: Option<&Node>, what: &str, max: usize) -> String {
        let Some(node) = node.filter(|n| !n.is_null()) else { return String::new() };
        let v = match node.scalar() {
            Some(Val::Text(s)) => s.clone(),
            Some(Val::Number(n)) => js::number(*n),
            _ => {
                self.report(format!("{what} must be text."), node.at);
                return String::new();
            }
        };
        if js::len(&v) > max {
            self.report(format!("{what} can have at most {max} characters."), node.at);
            return String::new();
        }
        v
    }

    fn amount(&mut self, node: &Node, scope: &Scope, min: f64, max: f64, what: &str) -> Option<Amount> {
        let at = node.at;
        if let Some(v) = node.number() {
            if !(v >= min && v <= max) {
                self.report(format!("{what} goes from {} to {}.", js::number(min), js::number(max)), at);
                return None;
            }
            return Some(Amount {
                run: Run::Is(v),
                place: self.src.place(at),
            });
        }
        let Some(text) = node.text().filter(|t| t.starts_with('=')) else {
            self.report(
                if node.is_scalar() {
                    format!("{what} needs a number or a formula that starts with \"=\".")
                } else {
                    format!("{what} needs one number or a formula.")
                },
                at,
            );
            return None;
        };
        let wrong = match compile_formula(&text[1..], scope) {
            Ok(f) if f.kind != Type::Number => (format!("{what} needs a number but this formula gives a {}.", f.kind.name()), f.at),
            Ok(f) if f.maybe => ("The photo may not say this. Add a fallback, like (photo.iso ?? 100).".into(), f.at),
            Ok(f) => {
                return Some(Amount {
                    run: Run::Formula(Box::new(f)),
                    place: self.src.place(at),
                })
            }
            Err(e) => (e.message, e.at),
        };
        // Exact when the formula is written on one line without quotes.
        let as_is = text
            .chars()
            .eq(self.src.chars[at.min(self.src.chars.len())..].iter().copied().take(text.chars().count()));
        self.report(wrong.0, if as_is { at + 1 + wrong.1 } else { at });
        None
    }

    /// A number with a %, or a formula.
    fn percent(&mut self, node: &Node, scope: &Scope, p: &ShapePart, what: &str) -> Option<Amount> {
        if let Some(v) = node.number() {
            self.report(format!("{what} is in %, like {}%.", js::number(v)), node.at);
            return None;
        }
        let Some(n) = node.text().and_then(share) else {
            return self.amount(node, scope, p.min, p.max, what);
        };
        if n < p.min || n > p.max {
            self.report(format!("{what} goes from {}% to {}%.", js::number(p.min), js::number(p.max)), node.at);
            return None;
        }
        Some(Amount {
            run: Run::Is(n),
            place: self.src.place(node.at),
        })
    }

    fn shape(&mut self, kind: &'static str, node: &Node, scope: &Scope, out: &mut ShapeParts) {
        let known = shapes(kind);
        if out.kind != Some(kind) {
            out.kind = Some(kind);
            out.parts = Named(vec![]);
        }
        let names: Vec<&str> = known.iter().map(|p| p.name).collect();
        for (name, v, _) in self.entries(Some(node), Some(&names), &format!("\"{kind}\"")) {
            let Some(p) = known.iter().find(|p| p.name == name) else { continue };
            let what = format!("\"{name}\"");
            let nodes: Vec<&Node> = if p.pair && !(p.one && v.scalar().is_some()) {
                let list = v.seq().unwrap_or(&[]);
                if list.len() != 2 {
                    self.report(
                        if p.one {
                            format!("{what} is one size, like 30%, or a width and a height, like [30%, 40%].")
                        } else {
                            format!("{what} is a place: across and down, like [50%, 0%].")
                        },
                        v.at,
                    );
                    continue;
                }
                list.iter().collect()
            } else {
                vec![v]
            };
            let all: Vec<Option<Amount>> = nodes
                .into_iter()
                .map(|n| {
                    if p.percent {
                        self.percent(n, scope, p, &what)
                    } else {
                        self.amount(n, scope, p.min, p.max, &what)
                    }
                })
                .collect();
            if let Some(all) = all.into_iter().collect() {
                out.parts.set(&name, (all, self.src.place(v.at)));
            }
        }
    }

    fn values(&mut self, node: Option<&Node>, values: &mut Vec<Def>) {
        for (key, v, at) in self.entries(node, None, "\"values\"") {
            let named = key.len() <= 40 && key.starts_with(|c: char| c.is_ascii_lowercase()) && key.bytes().all(|c| c.is_ascii_alphanumeric());
            if !named {
                self.report("The name of a value starts with a small letter and has only letters and numbers.", at);
                continue;
            }
            let before = values.iter().position(|d| d.key == key);
            match self.value(&key, v, at, before.map(|i| &values[i])) {
                Some(d) => match before {
                    Some(i) => values[i] = d,
                    None if values.len() >= LIMITS.values => self.report(format!("A preset can have at most {} values.", LIMITS.values), at),
                    None => values.push(d),
                },
                None => continue,
            }
        }
    }

    fn value(&mut self, key: &str, v: &Node, at: usize, before: Option<&Def>) -> Option<Def> {
        let known = self.errors.len();
        let nodes: Vec<Entry> = if v.map().is_some() {
            self.entries(Some(v), Some(&["type", "default", "min", "max", "label", "options"]), &format!("\"{key}\""))
        } else {
            vec![("default".into(), v, v.at)]
        };
        let mut ok = self.errors.len() == known;
        let node = |k: &str| nodes.iter().find(|(n, ..)| n == k).map(|(_, v, _)| *v);
        let place = |k: &str| node(k).map(|n| n.at);

        let mut label = before.map(|b| b.label.clone()).unwrap_or_default();
        let mut kind = before.map(|b| b.kind);
        let mut default = before.map(|b| b.default.clone());
        let mut options = before.and_then(|b| b.options.clone());
        let (mut min, mut max) = (before.and_then(|b| b.min), before.and_then(|b| b.max));

        if node("label").is_some() {
            label = self.text(node("label"), "A label", 60);
        }
        if let Some(n) = node("type") {
            let Some(t) = Type::ALL.into_iter().find(|t| n.text() == Some(t.name())) else {
                self.report(format!("The type is one of: {}.", Type::ALL.map(Type::name).join(", ")), n.at);
                return None;
            };
            if let Some(b) = before.filter(|b| b.kind != t) {
                self.report(format!("\"{key}\" is already a {} in the preset this one extends.", b.kind.name()), n.at);
                return None;
            }
            kind = Some(t);
        }
        if let Some(n) = node("options") {
            let list: Option<Vec<String>> = n
                .seq()
                .unwrap_or(&[])
                .iter()
                .map(|o| o.text().filter(|t| js::len(t) <= LIMITS.text).map(String::from))
                .collect();
            let Some(list) = list.filter(|l| !l.is_empty() && l.len() <= LIMITS.options) else {
                self.report("\"options\" is a list of texts, like [soft, hard].", n.at);
                return None;
            };
            if kind.is_some_and(|k| k != Type::Choice) {
                self.report("Only a choice has options.", n.at);
                return None;
            }
            kind = Some(Type::Choice);
            default = default.or(Some(Val::Text(list[0].clone())));
            options = Some(list);
        }
        if let Some(n) = node("default") {
            default = n.scalar().cloned();
        }
        let Some(kind) = kind.or(default.as_ref().map(Val::kind)) else {
            self.report(
                format!("\"{key}\" needs a default: a number, text, true or false."),
                place("default").unwrap_or(at),
            );
            return None;
        };
        if kind == Type::Choice && options.is_none() {
            self.report("A choice needs \"options\".", at);
            return None;
        }
        let ends = place("min").or(place("max"));
        if kind == Type::Number {
            for (k, end) in [("min", &mut min), ("max", &mut max)] {
                if let Some(n) = node(k) {
                    match n.number().filter(|n| n.is_finite()) {
                        Some(v) => *end = Some(v),
                        None => {
                            self.report(format!("\"{k}\" must be a number."), n.at);
                            ok = false;
                        }
                    }
                }
            }
            let d = match default {
                Some(Val::Number(n)) if n.is_finite() => n,
                _ => 0.0,
            };
            let (a, b) = (min.unwrap_or(d.min(0.0)), max.unwrap_or(d.max(100.0)));
            (min, max) = (Some(a), Some(b));
            if a >= b {
                self.report("\"min\" must be less than \"max\".", ends.unwrap_or(at));
                ok = false;
            }
        } else if let Some(at) = ends {
            self.report("Only a number has \"min\" and \"max\".", at);
            ok = false;
        }
        if !ok {
            return None;
        }
        let def = Def {
            key: key.into(),
            kind,
            default: Val::YesNo(false),
            label,
            min,
            max,
            options,
        };
        let problem = def.wrong(default.as_ref());
        match default.filter(|_| problem.is_empty()) {
            Some(default) => Some(Def { default, ..def }),
            None => {
                self.report(problem, place("default").unwrap_or(at));
                None
            }
        }
    }

    fn look(&mut self, node: Option<&Node>, scope: &Scope, preset: &mut Preset, path: &str) {
        let mask = preset.kind == Kind::Mask;
        let process = preset.process;
        let settings = || if mask { mask_settings(process) } else { settings() };
        // What can be inside: the next part of every path that starts here.
        let depth = if path.is_empty() { 0 } else { path.split('.').count() };
        let mut known: Vec<&str> = vec![];
        for s in settings() {
            if s.path.len() > depth && s.path[..depth].join(".") == path && !known.contains(&s.path[depth]) {
                known.push(s.path[depth]);
            }
        }
        if path.is_empty() && (!mask || preset.process > 1) {
            known.push("curves");
        }
        let what = if path.is_empty() && mask {
            "The look of a mask".into()
        } else if path.is_empty() {
            "\"look\"".into()
        } else {
            format!("\"{path}\"")
        };
        for (name, v, _) in self.entries(node, Some(&known), &what) {
            if path.is_empty() && name == "curves" {
                self.curves(v, scope, &mut preset.curves);
                continue;
            }
            let id = if path.is_empty() { name } else { format!("{path}.{name}") };
            match settings().iter().find(|s| s.path.join(".") == id) {
                None => self.look(Some(v), scope, preset, &id),
                Some(s) if s.process > process => self.report(format!("\"{id}\" needs \"process: {}\".", s.process), v.at),
                Some(s) => {
                    if let Some(a) = self.amount(v, scope, s.min, s.max, &format!("\"{id}\"")) {
                        preset.settings.set(&s.key, a);
                    }
                }
            }
        }
    }

    /// true, false, or a formula that says so.
    pub(crate) fn test(&mut self, node: &Node, scope: &Scope, what: &str) -> Option<Amount> {
        let place = self.src.place(node.at);
        if let Y::Is(Val::YesNo(b)) = node.kind {
            return Some(Amount {
                run: Run::Is(f64::from(u8::from(b))),
                place,
            });
        }
        let wrong = match node.text().filter(|t| t.starts_with('=')).map(|t| compile_formula(&t[1..], scope)) {
            Some(Ok(f)) if f.kind == Type::YesNo && !f.maybe => {
                return Some(Amount {
                    run: Run::Test(Box::new(f)),
                    place,
                })
            }
            Some(Ok(f)) if f.maybe => "The photo may not say this. Add a fallback, like (photo.raw ?? false).".into(),
            Some(Err(e)) => e.message,
            _ => format!("{what} is true or false, or a formula that says so, like = photo.width > photo.height."),
        };
        self.report(wrong, node.at);
        None
    }

    /// How the photo is turned, cropped and made smaller.
    fn geometry(&mut self, spec: &[Entry], scope: &Scope, preset: &mut Preset) {
        for (name, v) in spec.iter().map(|(n, v, _)| (n, *v)) {
            let parts: Vec<_> = GEOMETRY.iter().filter(|g| g.0[0] == name).collect();
            if parts.is_empty() || v.is_null() {
                continue; // extends, values
            }
            let found: Vec<(String, &Node)> = if parts[0].0.len() == 1 {
                vec![(name.clone(), v)]
            } else {
                let inside: Vec<&str> = parts.iter().map(|p| p.0[1]).collect();
                let list = self.entries(Some(v), Some(&inside), &format!("\"{name}\""));
                list.into_iter().map(|(n, v, _)| (format!("{name}.{n}"), v)).collect()
            };
            for (id, v) in found {
                let Some((_, key, kind)) = parts.iter().find(|p| p.0.join(".") == id) else {
                    continue;
                };
                let what = format!("\"{id}\"");
                let amounts = match kind {
                    Geo::Number(min, max) => self.amount(v, scope, *min, *max, &what).map(|a| vec![a]),
                    Geo::YesNo => self.test(v, scope, &what).map(|a| vec![a]),
                    Geo::Crop => self.crop(v, scope),
                };
                if let Some(a) = amounts {
                    preset.geometry.set(key, (a, self.src.place(v.at)));
                }
            }
        }
    }
    fn crop(&mut self, node: &Node, scope: &Scope) -> Option<Vec<Amount>> {
        let before = self.errors.len();
        let given = self.entries(Some(node), Some(&["from", "to"]), "\"crop\"");
        let mut out = vec![];
        for p in &CORNERS {
            let Some(v) = get(&given, p.name) else {
                let own = p.default.unwrap_or_default();
                out.extend(own.map(|v| Amount {
                    run: Run::Is(v),
                    place: self.src.place(node.at),
                }));
                continue;
            };
            let what = format!("\"{}\"", p.name);
            match v.seq() {
                Some([x, y]) => out.extend([x, y].into_iter().filter_map(|n| self.percent(n, scope, p, &what))),
                _ => self.report(format!("{what} is a corner: across and down, like [10%, 5%]."), v.at),
            }
        }
        (self.errors.len() == before).then_some(out)
    }

    /// The shape of a mask, and which side of it.
    fn area(&mut self, spec: &[Entry], scope: &Scope, out: &mut ShapeParts) {
        let given: Vec<(&'static str, &Node)> = SHAPE_NAMES.into_iter().filter_map(|t| get(spec, t).map(|n| (t, n))).collect();
        match given[..] {
            [_, (_, second), ..] => self.report("A mask has one shape: \"linear\" or \"radial\".", second.at),
            [(kind, node)] => self.shape(kind, node, scope, out),
            [] => {}
        }
        if let Some(n) = get(spec, "invert").filter(|n| !n.is_null()) {
            match n.kind {
                Y::Is(Val::YesNo(b)) => out.invert = b,
                _ => self.report("\"invert\" is true or false.", n.at),
            }
        }
    }

    pub(crate) fn process(&mut self, n: &Node, out: &mut u8) {
        match n.number() {
            Some(v) if v == 1.0 || v == 2.0 => *out = v as u8,
            _ => self.report("\"process\" is 1 or 2. A higher one needs a newer Aureliano.", n.at),
        }
    }

    fn curves(&mut self, node: &Node, scope: &Scope, out: &mut Named<Curve>) {
        for (name, v, _) in self.entries(Some(node), Some(&CURVES.map(|c| c.0)), "\"curves\"") {
            let list = v.seq().unwrap_or(&[]);
            let pairs: Option<Vec<&[Node]>> = list.iter().map(|p| p.seq().filter(|p| p.len() == 2)).collect();
            let Some(pairs) = pairs.filter(|p| (2..=LIMITS.points).contains(&p.len())) else {
                self.report(format!("A curve is a list of 2 to {} points, like [[0, 0], [1, 1]].", LIMITS.points), v.at);
                continue;
            };
            let mut points = vec![];
            for p in &pairs {
                if let [Some(a), Some(b)] = [&p[0], &p[1]].map(|n| self.amount(n, scope, 0.0, 1.0, "A point of a curve")) {
                    points.push([a, b]);
                }
            }
            if points.len() == pairs.len() {
                let channel = CURVES.iter().find(|c| c.0 == name).map_or("rgb", |c| c.1);
                out.set(
                    channel,
                    Curve {
                        points,
                        place: self.src.place(v.at),
                    },
                );
            }
        }
    }
}

struct Reading<'a> {
    load: Load<'a>,
    errors: Vec<Problem>,
    kind: Option<Kind>,
    preset: Preset,
}

impl Reading<'_> {
    /// from: where the `extends` is that asks for this file.
    fn read(&mut self, content: &str, path: &str, chain: &[String], from: Option<&Place>) {
        let src = Source::open(content, path, &mut self.errors);
        if !self.errors.is_empty() {
            return;
        }
        let mut errors = vec![];
        self.file(&src, path, chain, from, &mut errors);
        self.errors.append(&mut errors);
    }

    fn file(&mut self, src: &Source, path: &str, chain: &[String], from: Option<&Place>, errors: &mut Vec<Problem>) {
        let mut r = Reader { src, errors };
        let find = |list: &[(Node, Node)], k: &str| list.iter().position(|(n, _)| n.text() == Some(k));
        let version = src.root.as_ref().and_then(Node::map).and_then(|m| find(m, "apiVersion").map(|i| &m[i].1));
        if version.and_then(Node::text) != Some(API_VERSION) {
            r.report(format!("Start the file with \"apiVersion: {API_VERSION}\"."), version.map_or(0, |v| v.at));
            return;
        }
        let top = r.entries(src.root.as_ref(), Some(&["apiVersion", "kind", "metadata", "spec"]), "An Aureliano file");
        let said = get(&top, "kind");
        let Some(own) = Kind::ALL.into_iter().find(|k| said.and_then(Node::text) == Some(k.name())) else {
            if said.and_then(Node::text) == Some("Pipeline") {
                r.report("A pipeline is not used on a photo like this. Run it: aureliano run", said.map_or(0, |v| v.at));
                return;
            }
            r.report(
                "The second line is \"kind: Preset\", \"kind: Mask\" or \"kind: Geometry\".",
                said.map_or(0, |v| v.at),
            );
            return;
        };
        let kind = *self.kind.get_or_insert(own);
        if kind != own {
            if let Some(p) = from {
                r.errors.push(p.problem(format!("A {0} can only extend another {0}.", kind.small())));
            }
            return;
        }
        let meta = r.entries(get(&top, "metadata"), Some(&["name", "description"]), "\"metadata\"");
        let inside = match kind {
            Kind::Mask => vec!["process", "extends", "values", "linear", "radial", "invert", "look"],
            Kind::Preset => vec!["process", "extends", "values", "look"],
            Kind::Geometry => ["extends", "values"].into_iter().chain(geometry_names()).collect(),
        };
        let spec = r.entries(get(&top, "spec"), Some(&inside), &format!("The spec of a {}", kind.small()));

        if let Some(node) = get(&spec, "extends").filter(|n| !n.is_null()) {
            let Some(to) = node.text().and_then(|t| resolve_path(path, t)) else {
                r.report(
                    "\"extends\" is the path of one file in the same folder or project, like base/film.yaml.",
                    node.at,
                );
                return;
            };
            if chain.contains(&to) {
                r.report("These presets extend each other in a circle.", node.at);
                return;
            }
            if chain.len() > LIMITS.extends {
                r.report(format!("Presets can extend each other at most {} times.", LIMITS.extends), node.at);
                return;
            }
            let Some(parent) = (self.load)(&to) else {
                r.report(format!("Cannot find \"{}\".", js::cut(&to, 100)), node.at);
                return;
            };
            let chain: Vec<String> = chain.iter().cloned().chain([to.clone()]).collect();
            self.read(&parent, &to, &chain, Some(&src.place(node.at)));
            if !self.errors.is_empty() || !r.errors.is_empty() {
                return;
            }
        }
        let p = &mut self.preset;
        p.kind = kind;
        if kind == Kind::Geometry {
            p.process = p.process.max(2); // the first way of drawing cannot do it
        }
        if let Some(n) = get(&spec, "process").filter(|n| !n.is_null()) {
            r.process(n, &mut p.process);
        }
        let name = get(&meta, "name");
        p.name = r.text(name, "The name", LIMITS.text);
        let at = name.or(get(&top, "metadata")).map_or(0, |n| n.at);
        if p.name.is_empty() {
            r.report("Give it a name under \"metadata\", like \"name: night-street\".", at);
        } else if !is_name(&p.name) {
            r.report(
                format!("A name has small letters, numbers and dashes, at most 40, like \"{}\".", to_name(&p.name)),
                at,
            );
        }
        let place = src.place(at);
        p.at = (place.line, place.column);
        p.description = r.text(get(&meta, "description"), "The description", 500);
        r.values(get(&spec, "values"), &mut p.values);
        if !r.errors.is_empty() {
            return; // or every formula that uses a broken value complains too
        }
        let scope = Scope {
            values: p.values.iter().map(|d| (d.key.clone(), d.kind.in_formula())).collect(),
            photo: PHOTO.iter().map(|(k, t)| ((*k).into(), *t)).collect(),
        };
        if kind == Kind::Geometry {
            r.geometry(&spec, &scope, p);
            return;
        }
        r.look(get(&spec, "look"), &scope, p, "");
        if kind == Kind::Preset {
            return;
        }
        r.area(&spec, &scope, &mut p.shape);
        // Only the file itself has to be complete, not the ones it extends.
        if chain.len() > 1 || !r.errors.is_empty() {
            return;
        }
        let Some(kind) = p.shape.kind else {
            r.report("A mask needs a shape: \"linear\" or \"radial\".", get(&top, "spec").map_or(0, |n| n.at));
            return;
        };
        if let Some(m) = shapes(kind).iter().find(|s| s.default.is_none() && p.shape.parts.get(s.name).is_none()) {
            let like = if m.one {
                "30%"
            } else if m.name == "to" {
                "[50%, 40%]"
            } else {
                "[50%, 0%]"
            };
            r.report(format!("\"{kind}\" needs \"{}\", like {like}.", m.name), get(&spec, kind).map_or(0, |n| n.at));
        }
    }
}

fn geometry_names() -> Vec<&'static str> {
    let mut names: Vec<&str> = GEOMETRY.iter().map(|g| g.0[0]).collect();
    names.dedup();
    names
}

/// The look of a manifest, or one of its masks: only numbers, no formulas.
pub(crate) fn finished(r: &mut Reader, spec: &[Entry], kind: Kind, process: u8) -> Option<Rendered> {
    let mut p = Preset { kind, process, ..empty() };
    let (scope, before) = (Scope { values: vec![], photo: vec![] }, r.errors.len());
    r.look(get(spec, "look"), &scope, &mut p, "");
    if kind == Kind::Preset {
        if let Some(node) = get(spec, "geometry").filter(|n| !n.is_null()) {
            if process < 2 {
                r.report("\"geometry\" needs \"process: 2\".", node.at);
            }
            let list = r.entries(Some(node), Some(&geometry_names()), "\"geometry\"");
            r.geometry(&list, &scope, &mut p);
        }
    }
    if kind == Kind::Mask {
        r.area(spec, &scope, &mut p.shape);
        // A brush is only in a manifest, which reads its strokes itself.
        let whole = get(spec, "brush").is_some()
            || p.shape
                .kind
                .is_some_and(|k| shapes(k).iter().all(|s| s.default.is_some() || p.shape.parts.get(s.name).is_some()));
        if !whole {
            r.report("A mask needs a whole shape: \"linear\" or \"radial\".", spec.first().map_or(0, |e| e.2));
        }
    }
    if r.errors.len() > before {
        return None;
    }
    let mut out = p.render(&Json::Null, &Json::Null);
    r.errors.append(&mut out.errors);
    out.look.is_some().then_some(out)
}

/// A file -> a preset, or what is wrong with it.
pub fn compile(source: &str, file: &str, load: Load) -> Result<Preset, Vec<Problem>> {
    let mut r = Reading {
        load,
        errors: vec![],
        kind: None,
        preset: empty(),
    };
    r.read(source.strip_prefix('\u{feff}').unwrap_or(source), file, &[file.to_string()], None);
    if r.errors.is_empty() {
        Ok(r.preset)
    } else {
        Err(r.errors)
    }
}

fn empty() -> Preset {
    Preset {
        kind: Kind::Preset,
        name: String::new(),
        description: String::new(),
        process: 1,
        values: vec![],
        at: (1, 1),
        settings: Named(vec![]),
        curves: Named(vec![]),
        geometry: Named(vec![]),
        shape: ShapeParts {
            kind: None,
            parts: Named(vec![]),
            invert: false,
        },
    }
}

/// One curve as JSON points.
fn points_json(p: &[[f64; 2]]) -> Json {
    p.iter().map(|[x, y]| json!([number_json(*x), number_json(*y)])).collect()
}

impl Preset {
    /// The settings it has, like contrast and curves.rgb.
    pub fn sets(&self) -> Vec<String> {
        self.settings
            .0
            .iter()
            .filter(|(k, _)| self.process > 1 || !settings().iter().any(|s| s.is_new() && s.key == *k))
            .map(|(k, _)| k.clone())
            .chain(self.curves.0.iter().map(|(k, _)| format!("curves.{k}")))
            .chain(self.geometry.0.iter().map(|(k, _)| format!("geometry.{k}")))
            .collect()
    }

    /// values and photo are JSON objects, or null. Unknown facts are left out.
    pub fn render(&self, given: &Json, photo: &Json) -> Rendered {
        let mut errors = vec![];
        let mut facts = Facts {
            values: self.values.iter().map(|d| (d.key.clone(), d.default.clone())).collect(),
            photo: vec![],
        };
        for (k, v) in given.as_object().into_iter().flatten() {
            let v = Val::read(v);
            let problem = match self.values.iter().find(|d| d.key == *k) {
                Some(d) => d.wrong(v.as_ref()),
                None => format!(
                    "This preset has no value \"{}\".{}",
                    js::cut(k, 40),
                    suggest(k, self.values.iter().map(|d| d.key.as_str()))
                ),
            };
            match (v, facts.values.iter_mut().find(|(n, _)| n == k)) {
                (Some(v), Some(slot)) if problem.is_empty() => slot.1 = v,
                _ => errors.push(Problem::plain(problem)),
            }
        }
        facts.photo = photo_facts(photo).photo;
        let mut number = |a: &Amount, min: f64, max: f64| {
            let v = match &a.run {
                Run::Is(v) => *v,
                Run::Formula(f) => f.number(&facts),
                Run::Test(f) => f64::from(u8::from(f.run(&facts) == Some(Val::YesNo(true)))),
            };
            if v.is_finite() {
                return v.clamp(min, max);
            }
            errors.push(a.place.problem("This formula does not give a number. Does it divide by zero?"));
            0.0
        };

        let mask = self.kind == Kind::Mask;
        let mut look = Map::new();
        if self.process > 1 {
            look.insert("process".into(), self.process.into());
        }
        let known = match self.kind {
            Kind::Preset => settings(),
            Kind::Mask => mask_settings(self.process),
            Kind::Geometry => &[],
        };
        for s in known {
            let own = self.settings.get(&s.key);
            if s.is_new() && (own.is_none() || s.process > self.process) {
                continue;
            }
            let v = own.map_or(s.rest, |a| js::round(number(a, s.min, s.max)));
            look.insert(s.key.clone(), number_json(v));
        }
        let mut curves = Map::new();
        let mut late = vec![];
        for (channel, c) in &self.curves.0 {
            let points: Vec<[f64; 2]> = c.points.iter().map(|[x, y]| [number(x, 0.0, 1.0), number(y, 0.0, 1.0)]).collect();
            if points.windows(2).any(|w| w[1][0] - w[0][0] < LIMITS.gap - 1e-9) {
                late.push(
                    c.place
                        .problem(format!("The points of a curve go from left to right, at least {} apart.", LIMITS.gap)),
                );
                continue;
            }
            if curves.is_empty() {
                curves = straight();
            }
            curves.insert(channel.clone(), points_json(&points));
        }
        if self.kind == Kind::Preset || (mask && self.process > 1) {
            look.insert("curves".into(), if curves.is_empty() { Json::Null } else { curves.into() });
        }
        let mut geometry = Map::new();
        for (key, (amounts, place)) in &self.geometry.0 {
            let Some((.., kind)) = GEOMETRY.iter().find(|g| g.1 == key) else { continue };
            let (min, max) = match kind {
                Geo::Number(a, b) => (*a, *b),
                _ => (0.0, 100.0),
            };
            let got: Vec<f64> = amounts.iter().map(|a| js::fixed(number(a, min, max), 4)).collect();
            let v = match kind {
                Geo::YesNo => (got[0] != 0.0).into(),
                Geo::Crop => {
                    if got[2] - got[0] < SMALLEST || got[3] - got[1] < SMALLEST {
                        late.push(place.problem("A crop goes from its top left corner to its bottom right one."));
                    }
                    got.into_iter().map(number_json).collect()
                }
                Geo::Number(..) if key == "turn" => {
                    if got[0] % 90.0 != 0.0 {
                        late.push(place.problem("\"turn\" is 0, 90, 180 or 270. For a little, use \"straighten\"."));
                    }
                    number_json(got[0].rem_euclid(360.0))
                }
                Geo::Number(..) if key == "longSide" => number_json(got[0].round()),
                Geo::Number(..) => number_json(got[0]),
            };
            geometry.insert(key.clone(), v);
        }
        if self.kind == Kind::Geometry || !geometry.is_empty() {
            look.insert("geometry".into(), geometry.into());
        }
        if let Some(kind) = self.shape.kind.filter(|_| mask) {
            let mut parts = vec![];
            for p in shapes(kind) {
                let v = match self.shape.parts.get(p.name) {
                    None => p.default.unwrap_or([0.0; 2]),
                    Some((nodes, _)) => {
                        let got: Vec<f64> = nodes.iter().map(|n| js::fixed(number(n, p.min, p.max), 4)).collect();
                        [got[0], *got.last().unwrap_or(&got[0])]
                    }
                };
                parts.push((p.name, if p.pair { Part::Pair(v) } else { Part::One(v[0]) }));
            }
            if kind == "linear" && parts[0].1 == parts[1].1 {
                if let Some((_, place)) = self.shape.parts.get("to") {
                    errors.push(place.problem("\"from\" and \"to\" are the same place."));
                }
            }
            errors.append(&mut late);
            let ok = errors.is_empty();
            return Rendered {
                look: ok.then_some(look),
                shape: ok.then_some(Shape {
                    kind,
                    parts,
                    invert: self.shape.invert,
                }),
                errors,
            };
        }

        errors.append(&mut late);
        Rendered {
            look: errors.is_empty().then_some(look),
            shape: None,
            errors,
        }
    }
}

/// What a formula can know. A fact of the wrong type counts as missing: photos often carry nonsense.
pub(crate) fn photo_facts(photo: &Json) -> Facts {
    let one = |(k, kind): (&str, Type)| {
        let v = Val::read(&photo[k]).filter(|v| v.kind() == kind && !matches!(v, Val::Number(n) if !n.is_finite()));
        (k.to_string(), v)
    };
    Facts {
        values: vec![],
        photo: PHOTO.map(one).into(),
    }
}

/// Four curves that change nothing.
pub fn straight() -> Map<String, Json> {
    CURVES.iter().map(|(_, c)| ((*c).to_string(), json!([[0, 0], [1, 1]]))).collect()
}
