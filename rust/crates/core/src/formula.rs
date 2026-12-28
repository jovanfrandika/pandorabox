//! Formulas: "= values.mood * 0.5". They have their own small parser. Types are
//! checked before anything is calculated, so a formula that compiles can only
//! fail by giving a number that is not finite.
use crate::js;
use crate::preset::Type;
use serde_json::Value as Json;

pub const MAX_LENGTH: usize = 500;
const MAX_DEPTH: usize = 32;

#[derive(Debug)]
pub struct FormulaError {
    pub message: String,
    /// In characters from the start of the formula.
    pub at: usize,
}
type Res<T> = Result<T, FormulaError>;
fn fail<T>(message: impl Into<String>, at: usize) -> Res<T> {
    Err(FormulaError { message: message.into(), at })
}

#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Number(f64),
    Text(String),
    YesNo(bool),
}
impl Val {
    pub fn read(v: &Json) -> Option<Val> {
        match v {
            Json::Number(n) => n.as_f64().map(Val::Number),
            Json::String(s) => Some(Val::Text(s.clone())),
            Json::Bool(b) => Some(Val::YesNo(*b)),
            _ => None,
        }
    }
    pub fn json(&self) -> Json {
        match self {
            Val::Number(n) => number_json(*n),
            Val::Text(s) => s.as_str().into(),
            Val::YesNo(b) => (*b).into(),
        }
    }
    pub fn kind(&self) -> Type {
        match self {
            Val::Number(_) => Type::Number,
            Val::Text(_) => Type::Text,
            Val::YesNo(_) => Type::YesNo,
        }
    }
}
/// Whole numbers without ".0".
pub fn number_json(n: f64) -> Json {
    if n.fract() == 0.0 && n.abs() < 9e15 {
        (n as i64).into()
    } else {
        n.into()
    }
}

/// Names and their types, in order.
pub struct Scope {
    pub values: Vec<(String, Type)>,
    pub photo: Vec<(String, Type)>,
}
/// What they are while a formula runs. A fact the photo does not say is None.
pub struct Facts {
    pub values: Vec<(String, Val)>,
    pub photo: Vec<(String, Option<Val>)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Func {
    Min,
    Max,
    Clamp,
    Round,
    Floor,
    Ceil,
    Abs,
    Sqrt,
    Log2,
    Mix,
    Ramp,
}
/// Name, how many numbers it takes, and whether that is only the least.
const TABLE: [(&str, usize, bool, Func); 11] = [
    ("min", 2, true, Func::Min),
    ("max", 2, true, Func::Max),
    ("clamp", 3, false, Func::Clamp),
    ("round", 1, false, Func::Round),
    ("floor", 1, false, Func::Floor),
    ("ceil", 1, false, Func::Ceil),
    ("abs", 1, false, Func::Abs),
    ("sqrt", 1, false, Func::Sqrt),
    ("log2", 1, false, Func::Log2),
    ("mix", 3, false, Func::Mix),
    ("ramp", 5, false, Func::Ramp),
];
pub fn functions() -> Vec<&'static str> {
    let mut out: Vec<_> = TABLE.iter().map(|t| t.0).chain(["if", "contains"]).collect();
    out.sort_unstable();
    out
}

fn call(f: Func, a: &[f64]) -> f64 {
    let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
    match f {
        Func::Min => a.iter().copied().fold(f64::INFINITY, js::min),
        Func::Max => a.iter().copied().fold(f64::NEG_INFINITY, js::max),
        Func::Clamp => js::clamp(a[0], a[1], a[2]),
        Func::Round => js::round(a[0]),
        Func::Floor => a[0].floor(),
        Func::Ceil => a[0].ceil(),
        Func::Abs => a[0].abs(),
        Func::Sqrt => a[0].sqrt(),
        Func::Log2 => a[0].log2(),
        Func::Mix => mix(a[0], a[1], a[2]),
        Func::Ramp => {
            let [x, from, to] = [a[0], a[1], a[2]];
            let t = if from == to {
                if x >= to {
                    1.0
                } else {
                    0.0
                }
            } else {
                js::clamp((x - from) / (to - from), 0.0, 1.0)
            };
            mix(a[3], a[4], t)
        }
    }
}

#[derive(Debug, Clone)]
enum Expr {
    Is(Val),
    Value(String),
    Photo(String),
    Fallback(Box<Node>, Box<Node>),
    Two(&'static str, Box<Node>, Box<Node>),
    Minus(Box<Node>),
    Not(Box<Node>),
    If(Box<[Node; 3]>),
    Contains(Box<Node>, Box<Node>),
    Call(Func, Vec<Node>),
}

#[derive(Debug, Clone)]
pub struct Node {
    pub at: usize,
    end: usize,
    pub kind: Type,
    /// The result can be missing, because the photo does not say.
    pub maybe: bool,
    expr: Expr,
}

impl Node {
    pub fn number(&self, f: &Facts) -> f64 {
        match self.run(f) {
            Some(Val::Number(n)) => n,
            _ => f64::NAN,
        }
    }
    fn truth(&self, f: &Facts) -> bool {
        self.run(f) == Some(Val::YesNo(true))
    }
    pub fn run(&self, f: &Facts) -> Option<Val> {
        Some(match &self.expr {
            Expr::Is(v) => v.clone(),
            Expr::Value(k) => return f.values.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()),
            Expr::Photo(k) => return f.photo.iter().find(|(n, _)| n == k).and_then(|(_, v)| v.clone()),
            Expr::Fallback(a, b) => return a.run(f).or_else(|| b.run(f)),
            Expr::Minus(a) => Val::Number(-a.number(f)),
            Expr::Not(a) => Val::YesNo(!a.truth(f)),
            Expr::If(p) => return if p[0].truth(f) { p[1].run(f) } else { p[2].run(f) },
            Expr::Contains(a, b) => Val::YesNo(match (a.run(f), b.run(f)) {
                (Some(Val::Text(a)), Some(Val::Text(b))) => a.to_lowercase().contains(&b.to_lowercase()),
                _ => false,
            }),
            Expr::Call(func, args) => Val::Number(call(*func, &args.iter().map(|a| a.number(f)).collect::<Vec<_>>())),
            Expr::Two(op, a, b) => match *op {
                "||" => Val::YesNo(a.truth(f) || b.truth(f)),
                "&&" => Val::YesNo(a.truth(f) && b.truth(f)),
                "==" => Val::YesNo(a.run(f) == b.run(f)),
                "!=" => Val::YesNo(a.run(f) != b.run(f)),
                "<" | "<=" | ">" | ">=" => Val::YesNo(match (a.run(f), b.run(f)) {
                    (Some(Val::Number(a)), Some(Val::Number(b))) => match *op {
                        "<" => a < b,
                        "<=" => a <= b,
                        ">" => a > b,
                        _ => a >= b,
                    },
                    _ => false,
                }),
                _ => {
                    let (a, b) = (a.number(f), b.number(f));
                    Val::Number(match *op {
                        "+" => a + b,
                        "-" => a - b,
                        "*" => a * b,
                        "/" => a / b,
                        _ => a % b,
                    })
                }
            },
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Token {
    Number,
    Name,
    Text,
    Op,
    End,
}
struct Tok {
    kind: Token,
    text: String,
    at: usize,
    len: usize,
}
const OPS: [&str; 20] = [
    "??", "&&", "||", "==", "!=", "<=", ">=", "-", "+", "*", "/", "%", "<", ">", "!", "(", ")", ",", ".", "\0",
];

fn tokens(src: &[char]) -> Res<Vec<Tok>> {
    let (mut out, mut i) = (vec![], 0);
    loop {
        while i < src.len() && js::is_space(src[i]) {
            i += 1;
        }
        let Some(&c) = src.get(i) else { break };
        let start = i;
        let digit = |k: usize| src.get(k).is_some_and(char::is_ascii_digit);
        let kind = if c.is_ascii_digit() || (c == '.' && digit(i + 1)) {
            while digit(i) {
                i += 1;
            }
            if src.get(i) == Some(&'.') && digit(i + 1) {
                i += 1;
                while digit(i) {
                    i += 1;
                }
            }
            Token::Number
        } else if c.is_ascii_alphabetic() || c == '_' {
            while src.get(i).is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_') {
                i += 1;
            }
            Token::Name
        } else if c == '"' || c == '\'' {
            let Some(n) = src[i + 1..].iter().position(|q| *q == c) else {
                return fail("This text has no closing quote.", i);
            };
            i += n + 2;
            Token::Text
        } else {
            let Some(op) = OPS
                .iter()
                .find(|op| **op != "\0" && op.chars().enumerate().all(|(k, o)| src.get(i + k) == Some(&o)))
            else {
                return fail(format!("\"{c}\" cannot be used here."), i);
            };
            i += op.len();
            Token::Op
        };
        out.push(Tok {
            kind,
            text: src[start..i].iter().collect(),
            at: start,
            len: i - start,
        });
    }
    out.push(Tok {
        kind: Token::End,
        text: "the end".into(),
        at: src.len(),
        len: 7,
    });
    Ok(out)
}

const LEVELS: [&[&str]; 6] = [&["||"], &["&&"], &["==", "!="], &["<", "<=", ">", ">="], &["+", "-"], &["*", "/", "%"]];

struct Parser<'a> {
    src: &'a [char],
    list: Vec<Tok>,
    i: usize,
    depth: usize,
    scope: &'a Scope,
}

/// Formula text (without the "=") -> what to calculate.
pub fn compile_formula(text: &str, scope: &Scope) -> Res<Node> {
    if js::len(text) > MAX_LENGTH {
        return fail(format!("A formula can have at most {MAX_LENGTH} characters."), 0);
    }
    let src: Vec<char> = text.chars().collect();
    let mut p = Parser {
        src: &src,
        list: tokens(&src)?,
        i: 0,
        depth: 0,
        scope,
    };
    let out = p.fallback()?;
    if p.peek().kind != Token::End {
        return fail(format!("{} cannot be used here.", p.show()), p.peek().at);
    }
    Ok(out)
}

impl Parser<'_> {
    fn peek(&self) -> &Tok {
        &self.list[self.i]
    }
    fn is_op(&self, text: &str) -> bool {
        self.peek().kind == Token::Op && self.peek().text == text
    }
    fn show(&self) -> String {
        let t = self.peek();
        if t.kind == Token::End {
            t.text.clone()
        } else {
            format!("\"{}\"", t.text)
        }
    }
    fn expect(&mut self, text: &str) -> Res<()> {
        if !self.is_op(text) {
            return fail(format!("Expected \"{text}\" but found {}.", self.show()), self.peek().at);
        }
        self.i += 1;
        Ok(())
    }
    fn deeper<T>(&mut self, at: usize, f: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return fail("This formula is nested too deeply.", at);
        }
        let out = f(self)?;
        self.depth -= 1;
        Ok(out)
    }
    fn need(&self, n: &Node, kind: Type, what: &str) -> Res<()> {
        if n.kind == kind {
            Ok(())
        } else {
            fail(format!("{what} needs a {} but this is a {}.", kind.name(), n.kind.name()), n.at)
        }
    }
    fn sure(&self, n: &Node, kind: Type, what: &str) -> Res<()> {
        self.need(n, kind, what)?;
        if !n.maybe {
            return Ok(());
        }
        let own: String = self.src[n.at..n.end.min(self.src.len())].iter().collect();
        let instead = match kind {
            Type::Number => "100",
            Type::Text => "\"\"",
            _ => "false",
        };
        fail(format!("The photo may not say this. Add a fallback, like ({} ?? {instead}).", own.trim()), n.at)
    }
    fn node(&self, at: usize, kind: Type, maybe: bool, expr: Expr) -> Node {
        let last = &self.list[self.i - 1];
        Node {
            at,
            end: last.at + last.len,
            kind,
            maybe,
            expr,
        }
    }

    fn fallback(&mut self) -> Res<Node> {
        let a = self.binary(0)?;
        if !self.is_op("??") {
            return Ok(a);
        }
        self.i += 1;
        let b = self.deeper(a.at, Self::fallback)?;
        self.need(&b, a.kind, "This fallback")?;
        Ok(self.node(a.at, a.kind, a.maybe && b.maybe, Expr::Fallback(Box::new(a), Box::new(b))))
    }

    fn binary(&mut self, level: usize) -> Res<Node> {
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut a = self.binary(level + 1)?;
        while self.peek().kind == Token::Op {
            let Some(op) = LEVELS[level].iter().copied().find(|op| *op == self.peek().text) else {
                break;
            };
            self.i += 1;
            let r = self.binary(level + 1)?;
            let what = format!("\"{op}\"");
            let kind = match op {
                "||" | "&&" => {
                    self.sure(&a, Type::YesNo, &what)?;
                    self.sure(&r, Type::YesNo, &what)?;
                    Type::YesNo
                }
                "==" | "!=" => {
                    self.need(&r, a.kind, &what)?;
                    Type::YesNo
                }
                "<" | "<=" | ">" | ">=" => {
                    self.need(&a, Type::Number, &what)?;
                    self.need(&r, Type::Number, &what)?;
                    Type::YesNo
                }
                _ => {
                    self.sure(&a, Type::Number, &what)?;
                    self.sure(&r, Type::Number, &what)?;
                    Type::Number
                }
            };
            a = self.node(a.at, kind, false, Expr::Two(op, Box::new(a), Box::new(r)));
        }
        Ok(a)
    }

    fn unary(&mut self) -> Res<Node> {
        let at = self.peek().at;
        for (op, kind) in [("-", Type::Number), ("!", Type::YesNo)] {
            if self.is_op(op) {
                self.i += 1;
                let n = self.deeper(at, Self::unary)?;
                self.sure(&n, kind, &format!("\"{op}\""))?;
                let n = Box::new(n);
                return Ok(self.node(at, kind, false, if op == "-" { Expr::Minus(n) } else { Expr::Not(n) }));
            }
        }
        self.atom()
    }

    fn atom(&mut self) -> Res<Node> {
        let shown = self.show();
        let (kind, text, at) = {
            let t = self.peek();
            (t.kind, t.text.clone(), t.at)
        };
        if kind == Token::End {
            return fail(
                if self.list.len() == 1 {
                    "This formula is empty."
                } else {
                    "This formula stops too early."
                },
                at,
            );
        }
        self.i += 1;
        let is = |s: &Self, v: Val| Ok(s.node(at, v.kind(), false, Expr::Is(v)));
        match kind {
            Token::Number => return is(self, Val::Number(text.parse().unwrap_or(f64::NAN))),
            Token::Text => return is(self, Val::Text(text[1..text.len() - 1].into())),
            Token::Op if text == "(" => {
                let n = self.deeper(at, Self::fallback)?;
                self.expect(")")?;
                return Ok(self.node(at, n.kind, n.maybe, n.expr));
            }
            Token::Name => {}
            _ => return fail(format!("{shown} cannot be used here."), at),
        }
        if text == "true" || text == "false" {
            return is(self, Val::YesNo(text == "true"));
        }
        if self.is_op("(") {
            return self.call(&text, at);
        }
        let has = |list: &[(String, Type)]| list.iter().any(|(k, _)| *k == text);
        if text != "values" && text != "photo" {
            return fail(
                if has(&self.scope.values) {
                    format!("Write values.{text}.")
                } else if has(&self.scope.photo) {
                    format!("Write photo.{text}.")
                } else {
                    format!("Unknown name \"{text}\". Use values.… or photo.…")
                },
                at,
            );
        }
        self.expect(".")?;
        let name = self.peek();
        if name.kind != Token::Name {
            return fail(format!("Expected a name after \"{text}.\""), name.at);
        }
        let (key, key_at) = (name.text.clone(), name.at);
        self.i += 1;
        let photo = text == "photo";
        let list = if photo { &self.scope.photo } else { &self.scope.values };
        let Some((_, kind)) = list.iter().find(|(k, _)| *k == key) else {
            return fail(
                format!("There is no {text}.{key}.{}", suggest(&key, list.iter().map(|(k, _)| k.as_str()))),
                key_at,
            );
        };
        Ok(self.node(at, *kind, photo, if photo { Expr::Photo(key) } else { Expr::Value(key) }))
    }

    fn call(&mut self, name: &str, at: usize) -> Res<Node> {
        self.i += 1;
        let mut args = self.deeper(at, |p| {
            let mut args = vec![];
            while !p.is_op(")") {
                if !args.is_empty() {
                    p.expect(",")?;
                }
                args.push(p.fallback()?);
            }
            Ok(args)
        })?;
        self.i += 1;
        let given = args.len();
        let count = |n: usize| {
            if given == n {
                Ok(())
            } else {
                fail(format!("{name}() needs {n} {}, not {given}.", if n == 1 { "part" } else { "parts" }), at)
            }
        };
        if name == "if" {
            count(3)?;
            self.sure(&args[0], Type::YesNo, "if()")?;
            self.need(&args[2], args[1].kind, "The last part of if()")?;
            let (kind, maybe) = (args[1].kind, args[1].maybe || args[2].maybe);
            let parts: [Node; 3] = args.try_into().map_err(|_| FormulaError { message: String::new(), at })?;
            return Ok(self.node(at, kind, maybe, Expr::If(Box::new(parts))));
        }
        if name == "contains" {
            count(2)?;
            self.need(&args[0], Type::Text, "contains()")?;
            self.need(&args[1], Type::Text, "contains()")?;
            let (b, a) = (args.remove(1), args.remove(0));
            return Ok(self.node(at, Type::YesNo, false, Expr::Contains(Box::new(a), Box::new(b))));
        }
        let Some((_, n, many, f)) = TABLE.iter().find(|t| t.0 == name) else {
            return fail(format!("There is no function {name}().{}", suggest(name, functions().into_iter())), at);
        };
        if !many {
            count(*n)?;
        } else if given < *n {
            return fail(format!("{name}() needs at least {n} parts."), at);
        }
        for a in &args {
            self.sure(a, Type::Number, &format!("{name}()"))?;
        }
        Ok(self.node(at, Type::Number, false, Expr::Call(*f, args)))
    }
}

/// ' Did you mean "x"?' for a small spelling mistake, or ''.
pub fn suggest<'a>(word: &str, known: impl Iterator<Item = &'a str>) -> String {
    let n = js::len(word);
    if n > 40 {
        return String::new();
    }
    let (mut best, mut least) = (None, (n / 3).max(1) + 1);
    let word: Vec<char> = word.to_lowercase().chars().collect();
    for k in known {
        let d = distance(&word, &k.to_lowercase().chars().collect::<Vec<_>>());
        if d < least {
            (best, least) = (Some(k), d);
        }
    }
    best.map(|b| format!(" Did you mean \"{b}\"?")).unwrap_or_default()
}

fn distance(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut next = vec![i + 1];
        for (j, y) in b.iter().enumerate() {
            next.push((next[j] + 1).min(row[j + 1] + 1).min(row[j] + usize::from(x != y)));
        }
        row = next;
    }
    row[b.len()]
}
