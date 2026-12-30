//! One file as YAML 1.2 with the core schema. Every node knows its place.
use crate::formula::Val;
use crate::js;
use crate::preset::{Problem, API_VERSION, LIMITS};
use saphyr_parser::{Event, Parser, ScalarStyle, Span};
use std::collections::HashSet;
use std::rc::Rc;

/// A place in a file, ready to be reported.
#[derive(Debug, Clone)]
pub struct Place {
    pub file: Rc<str>,
    pub line: usize,
    pub column: usize,
}
impl Place {
    pub fn problem(&self, message: impl Into<String>) -> Problem {
        Problem {
            message: message.into(),
            file: Some(self.file.to_string()),
            line: Some(self.line),
            column: Some(self.column),
        }
    }
}

#[derive(Debug)]
pub enum Kind {
    Null,
    Is(Val),
    Map(Vec<(Node, Node)>),
    Seq(Vec<Node>),
}
#[derive(Debug)]
pub struct Node {
    /// Characters from the start of the text.
    pub at: usize,
    pub end: usize,
    /// Written with brackets.
    pub flow: bool,
    pub kind: Kind,
}
impl Node {
    pub fn is_null(&self) -> bool {
        matches!(self.kind, Kind::Null)
    }
    pub fn scalar(&self) -> Option<&Val> {
        if let Kind::Is(v) = &self.kind {
            Some(v)
        } else {
            None
        }
    }
    pub fn is_scalar(&self) -> bool {
        matches!(self.kind, Kind::Is(_) | Kind::Null)
    }
    pub fn number(&self) -> Option<f64> {
        if let Kind::Is(Val::Number(n)) = self.kind {
            Some(n)
        } else {
            None
        }
    }
    pub fn text(&self) -> Option<&str> {
        if let Kind::Is(Val::Text(s)) = &self.kind {
            Some(s)
        } else {
            None
        }
    }
    pub fn map(&self) -> Option<&[(Node, Node)]> {
        if let Kind::Map(m) = &self.kind {
            Some(m)
        } else {
            None
        }
    }
    pub fn seq(&self) -> Option<&[Node]> {
        if let Kind::Seq(s) = &self.kind {
            Some(s)
        } else {
            None
        }
    }
    /// A key as text: 1 and null are fine, a list is not.
    pub fn key(&self) -> String {
        match &self.kind {
            Kind::Null => "null".into(),
            Kind::Is(Val::Text(s)) => s.clone(),
            Kind::Is(Val::Number(n)) => js::number(*n),
            Kind::Is(Val::YesNo(b)) => b.to_string(),
            _ => String::new(),
        }
    }
}

pub struct Source {
    pub chars: Vec<char>,
    /// Where each line starts.
    lines: Vec<usize>,
    file: Rc<str>,
    pub root: Option<Node>,
}

/// What is wrong, and where.
struct Wrong(String, usize);

impl Source {
    pub fn place(&self, at: usize) -> Place {
        let at = at.min(self.chars.len());
        let line = self.lines.partition_point(|start| *start <= at);
        Place {
            file: self.file.clone(),
            line,
            column: self.chars[self.lines[line - 1]..at].iter().map(|c| c.len_utf16()).sum::<usize>() + 1,
        }
    }
    pub fn open(text: &str, file: &str, errors: &mut Vec<Problem>) -> Source {
        Source::open_big(text, file, LIMITS.file_size, errors)
    }
    /// most: how many characters it can have.
    pub fn open_big(text: &str, file: &str, most: usize, errors: &mut Vec<Problem>) -> Source {
        let chars: Vec<char> = text.chars().collect();
        let mut src = Source {
            lines: line_starts(&chars),
            chars,
            file: file.into(),
            root: None,
        };
        match refuse(&src.chars, text, most).map_or_else(|| parse(text, &src.chars, &src.lines), |w| Err(vec![w])) {
            Ok(root) => src.root = root,
            Err(list) => errors.extend(list.iter().take(LIMITS.errors).map(|w| src.place(w.1).problem(w.0.clone()))),
        }
        if errors.is_empty() {
            match &src.root {
                Some(n) if n.is_null() => src.root = None,
                Some(n) if n.map().is_none() => {
                    errors.push(src.place(n.at).problem(format!("An Aureliano file starts with \"apiVersion: {API_VERSION}\".")));
                    src.root = None;
                }
                _ => {}
            }
        }
        src
    }
}

fn line_starts(chars: &[char]) -> Vec<usize> {
    let after = |(i, c): (usize, &char)| (*c == '\n').then_some(i + 1);
    std::iter::once(0).chain(chars.iter().enumerate().filter_map(after)).collect()
}

/// Files that would only cost time.
fn refuse(chars: &[char], text: &str, most: usize) -> Option<Wrong> {
    if js::len(text) > most {
        return Some(Wrong(format!("This file is too big. The limit is {} KB.", most / 1024), 0));
    }
    let mut level = 0usize;
    for (i, c) in chars.iter().enumerate() {
        match c {
            '[' | '{' => {
                level += 1;
                if level > LIMITS.nesting {
                    return Some(Wrong("Too many brackets inside each other.".into(), i));
                }
            }
            ']' | '}' => level = level.saturating_sub(1),
            '\0' => return Some(Wrong("This file has a character that cannot be in a text.".into(), i)),
            _ => {}
        }
    }
    for line in text.split(['\n', '\r']) {
        let rest = line.trim_start_matches([' ', '\t']);
        let mut left = rest;
        let mut marks = 0;
        while let Some(r) = left.strip_prefix(['-', '?', ':']).filter(|r| r.starts_with([' ', '\t'])) {
            left = r.trim_start_matches([' ', '\t']);
            marks += 1;
        }
        if marks >= 20 || line.len() - rest.len() >= 200 {
            return Some(Wrong("This file is nested too deeply.".into(), 0));
        }
    }
    None
}

enum Open {
    /// Its entries, the key that waits for its value, and all keys so far.
    Map(Vec<(Node, Node)>, Option<Node>, HashSet<Key>),
    Seq(Vec<Node>),
}

/// Text -> the tree of its one document.
fn parse(text: &str, chars: &[char], lines: &[usize]) -> Result<Option<Node>, Vec<Wrong>> {
    let mut wrong = vec![];
    // Where each one starts, and whether it has brackets.
    let mut stack: Vec<(usize, bool, Open)> = vec![];
    let mut root = None;
    let mut documents = 0;
    for event in Parser::new_from_str(text) {
        if wrong.len() >= LIMITS.errors {
            return Err(wrong);
        }
        let (event, span): (Event, Span) = match event {
            Ok(e) => e,
            Err(e) => {
                let at = e.marker().index().min(chars.len());
                wrong.push(Wrong(explain(e.info(), chars, at), at));
                return Err(wrong);
            }
        };
        let (at, end) = (span.start.index().min(chars.len()), span.end.index().min(chars.len()));
        let (anchor, tag) = match &event {
            Event::Alias(_) => (true, false),
            Event::Scalar(_, _, a, t) => (*a > 0, t.is_some()),
            Event::SequenceStart(a, t) | Event::MappingStart(a, t) => (*a > 0, t.is_some()),
            _ => (false, false),
        };
        if anchor {
            wrong.push(Wrong("Anchors and aliases (& and *) are not supported. Use values instead.".into(), at));
        } else if tag {
            wrong.push(Wrong("Tags (!) are not supported.".into(), at));
        }
        let done = match event {
            Event::DocumentStart(_) => {
                documents += 1;
                if documents > 1 {
                    // The place of its "---", which can be before what the parser says.
                    wrong.push(Wrong(
                        "One preset or mask per file. Put the part after \"---\" in a file of its own.".into(),
                        at,
                    ));
                    return Err(wrong);
                }
                if chars[..at].iter().collect::<String>().lines().any(|l| l.starts_with("...")) {
                    wrong.push(Wrong("The file ends before it starts. Remove the \"...\".".into(), 0));
                }
                continue;
            }
            Event::Scalar(v, ScalarStyle::Plain, ..) if v.is_empty() && at >= end => {
                // A key that is not there is where its colon is.
                let key = matches!(stack.last(), Some((_, _, Open::Map(_, None, _))));
                let at = if key { at } else { nothing(chars, at) };
                Node {
                    at,
                    end: at,
                    flow: false,
                    kind: Kind::Null,
                }
            }
            Event::Scalar(v, style, ..) => Node {
                at,
                end: quote_end(chars, at).unwrap_or(end),
                flow: false,
                kind: if style == ScalarStyle::Plain {
                    plain(&v)
                } else {
                    Kind::Is(Val::Text(v.into_owned()))
                },
            },
            Event::Alias(_) => Node {
                at,
                end,
                flow: false,
                kind: Kind::Null,
            },
            Event::MappingStart(..) => {
                stack.push((at, end > at, Open::Map(vec![], None, HashSet::new())));
                continue;
            }
            Event::SequenceStart(..) => {
                // Without spaces in front, it gives the place of the first item, not of its dash.
                let own = end > at || (chars.get(at) == Some(&'-') && chars.get(at + 1).is_none_or(|c| js::is_space(*c)));
                let dash = if own {
                    None
                } else {
                    chars[..at].iter().rposition(|c| !js::is_space(*c)).filter(|p| chars[*p] == '-')
                };
                stack.push((dash.unwrap_or(at), end > at, Open::Seq(vec![])));
                continue;
            }
            Event::MappingEnd | Event::SequenceEnd => {
                let Some((start, flow, open)) = stack.pop() else { continue };
                // The parser counts spaces and comments after the bracket too.
                let end = if flow && matches!(chars.get(at), Some(']' | '}')) { at + 1 } else { end };
                let kind = match open {
                    Open::Map(m, ..) => Kind::Map(m),
                    Open::Seq(s) => Kind::Seq(s),
                };
                Node { at: start, end, flow, kind }
            }
            _ => continue,
        };
        let quoted = matches!(chars.get(done.at), Some('"' | '\'')) && done.is_scalar();
        let in_brackets = stack.iter().any(|(_, flow, _)| *flow);
        if (done.flow || quoted) && !in_brackets {
            // The parser is less strict here than YAML is.
            let parent = match stack.last() {
                Some((_, _, Open::Map(m, key, _))) => m.first().map(|(k, _)| k.at).or(key.as_ref().map(|k| k.at)),
                Some((at, _, Open::Seq(_))) => Some(*at),
                None => None,
            };
            if let Some(at) = parent.and_then(|p| loose_line(chars, p, done.at, done.end)) {
                wrong.push(Wrong("All lines of this part need more spaces in front.".into(), at));
            }
        }
        match stack.last_mut() {
            None => root = Some(done),
            Some((_, _, Open::Seq(s))) => s.push(done),
            Some((_, _, Open::Map(m, key, all))) => match key.take() {
                Some(k) => m.push((k, done)),
                None => {
                    let line = lines[lines.partition_point(|start| *start <= done.at) - 1];
                    let front = &chars[line..done.at];
                    if front.contains(&'\t') && front.iter().all(|c| matches!(c, ' ' | '\t')) && !in_brackets {
                        wrong.push(Wrong("Use spaces, not tabs, in front of a line.".into(), done.at));
                    }
                    if Key::of(&done).is_some_and(|k| !all.insert(k)) {
                        wrong.push(Wrong("Map keys must be unique.".into(), done.at));
                    }
                    *key = Some(done);
                }
            },
        }
    }
    if wrong.is_empty() {
        Ok(root)
    } else {
        Err(wrong)
    }
}

/// The place of a value that is not there: after the colon and its spaces.
fn nothing(chars: &[char], at: usize) -> usize {
    let at = if matches!(chars.get(at), Some(':' | '-')) { at + 1 } else { at };
    at + chars[at..].iter().take_while(|c| matches!(c, ' ' | '\t')).count()
}

/// Where a text in quotes ends. The parser counts what comes after it too.
fn quote_end(chars: &[char], at: usize) -> Option<usize> {
    let quote = *chars.get(at).filter(|c| matches!(c, '"' | '\''))?;
    let mut i = at + 1;
    while i < chars.len() {
        if quote == '"' && chars[i] == '\\' || quote == '\'' && chars[i] == quote && chars.get(i + 1) == Some(&quote) {
            i += 1;
        } else if chars[i] == quote {
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

/// A line inside brackets or quotes that starts too far to the left.
fn loose_line(chars: &[char], parent: usize, from: usize, to: usize) -> Option<usize> {
    let start = chars[..parent].iter().rposition(|c| *c == '\n').map_or(0, |p| p + 1);
    let least = parent - start;
    (from..to).filter(|i| chars[*i] == '\n').find_map(|i| {
        let spaces = chars[i + 1..].iter().take_while(|c| **c == ' ').count();
        let first = i + 1 + spaces;
        (first < to && spaces <= least && !matches!(chars[first], '\n' | '\r' | '#')).then_some(first)
    })
}

/// A key, to find the same one again.
#[derive(PartialEq, Eq, Hash)]
enum Key {
    Null,
    Text(String),
    Number(u64),
    YesNo(bool),
}
impl Key {
    /// None for a map or a list, and for a number that is not one: it is never the same.
    fn of(n: &Node) -> Option<Key> {
        Some(match &n.kind {
            Kind::Null => Key::Null,
            Kind::Is(Val::Text(s)) => Key::Text(s.clone()),
            Kind::Is(Val::Number(n)) if n.is_nan() => return None,
            Kind::Is(Val::Number(n)) => Key::Number((n + 0.0).to_bits()), // -0 is 0
            Kind::Is(Val::YesNo(b)) => Key::YesNo(*b),
            _ => return None,
        })
    }
}

/// The parser's message as a sentence, with a hint when the line is a formula.
fn explain(info: &str, chars: &[char], at: usize) -> String {
    let mut out: String = info.chars().take(1).flat_map(char::to_uppercase).chain(info.chars().skip(1)).collect();
    if !out.ends_with('.') {
        out.push('.');
    }
    // The parser can notice a mistake at the start of the next line.
    let formula = |at: usize| {
        let start = chars[..at].iter().rposition(|c| *c == '\n').map_or(0, |p| p + 1);
        let line: String = chars[start..].iter().take_while(|c| **c != '\n').collect();
        let before = line.split('#').next().unwrap_or("");
        before.match_indices(':').any(|(i, _)| before[i + 1..].trim_start().starts_with('='))
    };
    if formula(at) {
        out.push_str(" If the formula contains \": \" or \" #\", put quotes around all of it.");
    }
    out
}

/// A scalar without quotes, by the core schema.
pub fn plain(s: &str) -> Kind {
    let number = |n: f64| Kind::Is(Val::Number(n));
    match s {
        "" | "~" | "null" | "Null" | "NULL" => return Kind::Null,
        "true" | "True" | "TRUE" => return Kind::Is(Val::YesNo(true)),
        "false" | "False" | "FALSE" => return Kind::Is(Val::YesNo(false)),
        ".nan" | ".NaN" | ".NAN" => return number(f64::NAN),
        _ => {}
    }
    for (prefix, base) in [("0x", 16), ("0o", 8)] {
        if let Some(d) = s.strip_prefix(prefix).filter(|d| !d.is_empty() && d.chars().all(|c| c.is_digit(base))) {
            return number(d.chars().fold(0.0, |n, c| n * f64::from(base) + f64::from(c.to_digit(base).unwrap_or(0))));
        }
    }
    let (sign, body) = match s.as_bytes()[0] {
        b'-' => (-1.0, &s[1..]),
        b'+' => (1.0, &s[1..]),
        _ => (1.0, s),
    };
    if matches!(body, ".inf" | ".Inf" | ".INF") {
        return number(sign * f64::INFINITY);
    }
    let digits = |d: &str| d.bytes().all(|c| c.is_ascii_digit());
    let (mantissa, power) = body.split_once(['e', 'E']).map_or((body, None), |(m, p)| (m, Some(p)));
    let (whole, part) = mantissa.split_once('.').map_or((mantissa, None), |(w, p)| (w, Some(p)));
    let power_ok = power.is_none_or(|p| {
        let p = p.strip_prefix(['-', '+']).unwrap_or(p);
        !p.is_empty() && digits(p)
    });
    let some = !whole.is_empty() || part.is_some_and(|p| !p.is_empty());
    if some && digits(whole) && part.is_none_or(digits) && power_ok {
        if let Ok(n) = body.parse::<f64>() {
            return number(sign * n);
        }
    }
    Kind::Is(Val::Text(s.into()))
}
