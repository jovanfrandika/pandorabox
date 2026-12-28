//! Numbers and text the way JavaScript has them, so files give the same result
//! and the same messages as before.

/// A number as JavaScript writes it: 30, 0.5, 1e+21.
pub fn number(v: f64) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if v == 0.0 {
        return "0".into();
    }
    if (1e-6..1e21).contains(&v.abs()) {
        return format!("{v}");
    }
    let s = format!("{v:e}");
    if s.contains("e-") {
        s
    } else {
        s.replace('e', "e+")
    }
}

/// Math.round: halves go up.
pub fn round(v: f64) -> f64 {
    let f = v.floor();
    (if v - f >= 0.5 { f + 1.0 } else { f }) + 0.0
}

/// Number(v.toFixed(digits)) + 0: halves go away from zero.
pub fn fixed(v: f64, digits: usize) -> f64 {
    if !v.is_finite() || v.abs() >= 1e21 {
        return v;
    }
    let exact = format!("{:.1$}", v.abs(), digits + 80);
    let cut = exact.len() - 80;
    let mut short = exact[..cut].parse::<f64>().unwrap_or(0.0);
    if exact.as_bytes()[cut] >= b'5' {
        // One more in the last place, on whole numbers so that it is exact.
        let units: String = exact[..cut].chars().filter(|c| *c != '.').collect();
        let up = (units.parse::<u128>().unwrap_or(0) + 1).to_string();
        let up = format!("{up:0>0$}", digits + 1);
        let (whole, rest) = up.split_at(up.len() - digits);
        short = format!("{whole}.{rest}").parse().unwrap_or(short);
    }
    (if v < 0.0 { -short } else { short }) + 0.0
}

/// Math.min and Math.max: not a number wins.
pub fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}
pub fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}
pub fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    min(hi, max(lo, v))
}

/// Length as JavaScript counts it.
pub fn len(s: &str) -> usize {
    s.encode_utf16().count()
}
/// The first n characters.
pub fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
pub fn is_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn like_javascript() {
        for (v, s) in [
            (30.0, "30"),
            (0.1, "0.1"),
            (-0.0, "0"),
            (1e21, "1e+21"),
            (1.5e-7, "1.5e-7"),
            (123456789012.5, "123456789012.5"),
            (f64::NAN, "NaN"),
        ] {
            assert_eq!(number(v), s);
        }
        for (v, r) in [(0.5, 1.0), (-0.5, 0.0), (-1.5, -1.0), (2.5, 3.0), (0.49999999999999994, 0.0), (-0.2, 0.0)] {
            assert_eq!(round(v), r);
        }
        for (v, d, r) in [
            (0.03125, 4, 0.0313),
            (-0.03125, 4, -0.0313),
            (1.005, 2, 1.0),
            (9.99999, 4, 10.0),
            (0.00004, 4, 0.0),
            (50.0, 2, 50.0),
            (0.05, 1, 0.1),
            (12.345, 2, 12.35),
        ] {
            assert_eq!(fixed(v, d), r, "{v}");
        }
        assert!(min(f64::NAN, 1.0).is_nan());
        assert_eq!(clamp(5.0, 9.0, 1.0), 1.0);
    }
}
