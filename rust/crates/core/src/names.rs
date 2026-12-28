//! Names of presets, as in Kubernetes: a name says which one is meant, so
//! applying the same name again replaces it.
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

pub fn is_name(s: &str) -> bool {
    let edge = |c: Option<&u8>| c.is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    let b = s.as_bytes();
    b.len() <= 40 && edge(b.first()) && edge(b.last()) && b.iter().all(|c| edge(Some(c)) || *c == b'-')
}

/// Any text -> a name: "Night Street 2" -> "night-street-2".
pub fn to_name(v: &str) -> String {
    let plain = v.nfkd().filter(|c| !is_combining_mark(*c)).collect::<String>().to_lowercase();
    let mut out = String::new();
    for c in plain.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(40);
    let name = out.trim_end_matches('-');
    if name.is_empty() {
        "my-look".into()
    } else {
        name.into()
    }
}
