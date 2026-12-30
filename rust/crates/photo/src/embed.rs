//! A manifest stored inside a picture, as XMP: the place in JPEG, PNG, WebP and TIFF
//! files that is meant for text by programs. Diego Studio writes it the same way, byte
//! for byte. After "XMP Specification Part 3" (Adobe, 2020): a JPEG has room for 64 KB
//! in one piece, so more goes in several (ExtendedXMP, 1.1.3.1).
//!
//! Such a file can come from anyone. Everything read is inside the bytes there are, no
//! room is made for more than that, and nothing is followed twice.
use crate::save::Format;
use std::borrow::Cow;

const NS: &str = "https://diego.spelvia.com/ns/manifest/1.0/";
const NOTE: &str = "http://ns.adobe.com/xmp/note/";
const HEAD: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const MORE: &[u8] = b"http://ns.adobe.com/xmp/extension/\0";
/// Not compressed, and no language: a compressed one could grow without end.
const KEY: &[u8] = b"iTXtXML:com.adobe.xmp\0\0\0\0\0";
/// Bytes in a JPEG segment.
const ONE: usize = 65_502;
const PIECE: usize = 65_400;

fn tree(prefix: &str, ns: &str, name: &str, value: &str) -> String {
    format!("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" xmlns:{prefix}=\"{ns}\"><{prefix}:{name}>{value}</{prefix}:{name}></rdf:Description></rdf:RDF></x:xmpmeta>")
}
fn packet(s: &str) -> Vec<u8> {
    format!("<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>{s}<?xpacket end=\"r\"?>").into()
}
fn be4(n: usize) -> Result<[u8; 4], String> {
    u32::try_from(n)
        .map(u32::to_be_bytes)
        .map_err(|_| "This is too large to store in a photo.".into())
}

/// The same picture with a manifest in it: a JPEG or PNG as this crate writes them.
/// most: how long a manifest can be.
pub fn embed(file: &[u8], format: Format, text: &str, most: usize) -> Result<Vec<u8>, String> {
    // XML has no way to write these.
    if text.chars().any(|c| matches!(c, '\0'..='\u{8}' | '\u{b}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}')) {
        return Err("This manifest has letters that a photo cannot store.".into());
    }
    let inner = tree(
        "aureliano",
        NS,
        "Manifest",
        &text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"),
    );
    let all = packet(&inner);
    if all.len() > most.saturating_mul(2) {
        return Err("This manifest is too large to store in a photo.".into());
    }
    let broken = || "The manifest could not be stored in the photo.".to_string();
    let (at, new) = match format {
        Format::Jpeg => {
            // After the JFIF and EXIF headers.
            let mut at = 2;
            while let Some((kind, data, next)) = segment(file, at) {
                if kind != 0xe0 && !(kind == 0xe1 && data.starts_with(b"Exif\0\0")) {
                    break;
                }
                at = next;
            }
            let mut new = vec![];
            let mut add = |parts: &[&[u8]]| {
                let body = parts.concat();
                let len = u16::try_from(body.len() + 2).map_err(|_| broken())?;
                new.extend([&[0xff, 0xe1], &len.to_be_bytes()[..], &body].concat());
                Ok::<_, String>(())
            };
            if all.len() <= ONE {
                add(&[HEAD, &all])?;
            } else {
                let id = md5(inner.as_bytes());
                add(&[HEAD, &packet(&tree("xmpNote", NOTE, "HasExtendedXMP", &id))])?;
                let full = be4(inner.len())?;
                for (i, piece) in inner.as_bytes().chunks(PIECE).enumerate() {
                    add(&[MORE, id.as_bytes(), &full, &be4(i * PIECE)?, piece])?;
                }
            }
            (at, new)
        }
        Format::Png => {
            // Right after the header, which is always as long.
            let body = [KEY, &all].concat();
            (33, [&be4(body.len() - 4)?[..], &body, &crc32(&body).to_be_bytes()].concat())
        }
    };
    let (start, end) = file.split_at_checked(at).ok_or_else(broken)?;
    Ok([start, &new, end].concat())
}

/// Whether these are the first bytes of a kind of photo that can hold a manifest.
pub fn is_photo(b: &[u8]) -> bool {
    b.starts_with(&[0xff, 0xd8, 0xff]) || b.starts_with(b"\x89PNG") || is_webp(b) || b.starts_with(b"II*\0") || b.starts_with(b"MM\0*")
}
fn is_webp(b: &[u8]) -> bool {
    b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP")
}

/// The text of the manifest in a photo, of at most `most` letters. It is as untrusted as
/// any file.
pub fn manifest_in(b: &[u8], most: usize) -> Option<String> {
    let room = most.saturating_mul(2);
    let list = if b.starts_with(&[0xff, 0xd8]) {
        from_jpeg(b, room)
    } else if b.starts_with(b"\x89PNG") {
        from_png(b, room).into_iter().collect()
    } else if is_webp(b) {
        from_webp(b, room).into_iter().collect()
    } else if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") {
        from_tiff(b, room).into_iter().collect()
    } else {
        vec![]
    };
    list.iter()
        .filter_map(|x| property(x, NS, "Manifest"))
        .find(|t| !t.is_empty() && t.encode_utf16().count() <= most)
}

/// The kind of a JPEG segment, what is in it, and where the next one starts. None where
/// the picture itself begins.
fn segment(b: &[u8], mut at: usize) -> Option<(u8, &[u8], usize)> {
    while b.get(at..at.checked_add(2)?)? == [0xff, 0xff] {
        at += 1;
    }
    let [0xff, kind, hi, lo] = *b.get(at..at.checked_add(4)?)? else { return None };
    if matches!(kind, 0xda | 0xd9) {
        return None;
    }
    let next = at + 2 + usize::from(u16::from_be_bytes([hi, lo]));
    Some((kind, b.get(at + 4..next)?, next))
}
fn number(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}
fn some(b: &[u8], at: usize, len: usize, room: usize) -> Option<Cow<'_, [u8]>> {
    b.get(at..at.checked_add(len)?).filter(|x| !x.is_empty() && x.len() <= room).map(Cow::Borrowed)
}

struct Piece<'a> {
    at: usize,
    full: usize,
    data: &'a [u8],
}
fn from_jpeg(b: &[u8], room: usize) -> Vec<Cow<'_, [u8]>> {
    let (mut main, mut pieces, mut at) = (None, vec![], 2);
    while let Some((kind, data, next)) = segment(b, at) {
        if kind == 0xe1 {
            if let Some(x) = data.strip_prefix(HEAD) {
                main = main.or(Some(x));
            } else if let Some(x) = data.strip_prefix(MORE) {
                if let (Some(id), Some(full), Some(at), Some(data)) = (x.get(..32), number(x, 32), number(x, 36), x.get(40..)) {
                    pieces.push((id, Piece { at, full, data }));
                }
            }
        }
        at = next;
    }
    let Some(main) = main else { return vec![] };
    let more = property(main, NOTE, "HasExtendedXMP").and_then(|id| whole(&id, pieces, room));
    [Some(Cow::Borrowed(main)), more.map(Cow::Owned)].into_iter().flatten().collect()
}
/// The pieces with this name as one, only when all of them are there, each once.
fn whole(id: &str, pieces: Vec<(&[u8], Piece<'_>)>, room: usize) -> Option<Vec<u8>> {
    let mut mine: Vec<Piece> = pieces.into_iter().filter(|(i, _)| *i == id.as_bytes()).map(|(_, p)| p).collect();
    mine.sort_by_key(|p| p.at);
    let full = mine.first()?.full;
    if full == 0 || full > room {
        return None;
    }
    let mut out = vec![];
    for p in &mine {
        if p.at != out.len() || p.full != full || p.data.is_empty() || p.data.len() > full - out.len() {
            return None;
        }
        out.extend(p.data);
    }
    (out.len() == full && md5(&out) == id).then_some(out)
}
fn from_png(b: &[u8], room: usize) -> Option<Cow<'_, [u8]>> {
    let mut at = 8;
    loop {
        let len = number(b, at)?;
        let rest = b.get(at + 4..)?;
        if rest.starts_with(KEY) {
            return some(b, at + 4 + KEY.len(), (len + 4).checked_sub(KEY.len())?, room);
        }
        if rest.starts_with(b"IEND") {
            return None;
        }
        at = at.checked_add(12)?.checked_add(len)?;
    }
}
fn from_webp(b: &[u8], room: usize) -> Option<Cow<'_, [u8]>> {
    let mut at = 12;
    loop {
        let len = u32::from_le_bytes(b.get(at + 4..at + 8)?.try_into().ok()?) as usize;
        if b.get(at..at + 4)? == b"XMP " {
            return some(b, at + 8, len, room);
        }
        at = at.checked_add(8)?.checked_add(len)?.checked_add(len & 1)?;
    }
}
/// Only the first directory, so there is no chain that could be a circle.
fn from_tiff(b: &[u8], room: usize) -> Option<Cow<'_, [u8]>> {
    let little = b[0] == b'I';
    let two = |at: usize| -> Option<u16> {
        let x: [u8; 2] = b.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if little { u16::from_le_bytes(x) } else { u16::from_be_bytes(x) })
    };
    let four = |at: usize| -> Option<usize> {
        let x: [u8; 4] = b.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if little { u32::from_le_bytes(x) } else { u32::from_be_bytes(x) } as usize)
    };
    let first = four(4)?;
    (0..usize::from(two(first)?))
        .map_while(|i| first.checked_add(2 + i * 12).filter(|e| e.checked_add(12).is_some_and(|z| z <= b.len())))
        .find(|e| two(*e) == Some(700) && matches!(two(e + 2), Some(1 | 7)))
        .and_then(|e| some(b, four(e + 8)?, four(e + 4)?, room))
}

/// A property of some XMP as text. Other programs may have written it in another way.
fn property(bytes: &[u8], ns: &str, name: &str) -> Option<String> {
    let s = String::from_utf8_lossy(bytes);
    // XMP has no such thing. In other XML it can make a small file endless.
    if s.contains("<!DOCTYPE") || s.contains("<!ENTITY") {
        return None;
    }
    let p = prefix(&s[..s.find(ns)?])?;
    let open = format!("<{p}:{name}>");
    if let Some(from) = s.find(&open).map(|a| a + open.len()) {
        if let Some(len) = s[from..].find(&format!("</{p}:{name}>")) {
            return Some(plain(&s[from..from + len]));
        }
    }
    ['"', '\''].into_iter().find_map(|q| {
        let start = format!("{p}:{name}={q}");
        let from = s.find(&start)? + start.len();
        Some(plain(&s[from..from + s[from..].find(q)?]))
    })
}
/// `aureliano` in: xmlns:aureliano = "
fn prefix(before: &str) -> Option<&str> {
    let gap = |s: &'_ str| -> usize { s.chars().rev().take(9).take_while(|c| c.is_whitespace()).map(char::len_utf8).sum() };
    let s = before.strip_suffix(['"', '\''])?;
    let s = s[..s.len() - gap(s)].strip_suffix('=')?;
    let s = &s[..s.len() - gap(s)];
    let long = s.bytes().rev().take(41).take_while(|c| c.is_ascii_alphanumeric() || b"_.-".contains(c)).count();
    let (rest, p) = s.split_at(s.len() - long);
    ((1..=40).contains(&long) && rest.ends_with("xmlns:")).then_some(p)
}
/// The five names every XML has, and letters by number. Anything else stays as it is.
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.bytes().take(10).position(|c| c == b';');
        match end.and_then(|end| Some((letter(&rest[1..end])?, end))) {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}
fn letter(name: &str) -> Option<char> {
    let code = |digits: &str, base: u32| {
        let all = !digits.is_empty() && digits.chars().all(|c| c.is_digit(base));
        u32::from_str_radix(digits, base).ok().filter(|_| all).and_then(char::from_u32)
    };
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => match name.strip_prefix('#')?.strip_prefix(['x', 'X']) {
            Some(hex) => code(hex, 16)?,
            None => code(&name[1..], 10)?,
        },
    })
}

fn crc32(b: &[u8]) -> u32 {
    !b.iter().fold(!0u32, |c, x| {
        (0..8).fold(c ^ u32::from(*x), |c, _| (c >> 1) ^ if c & 1 == 1 { 0xedb8_8320 } else { 0 })
    })
}

/// MD5, as the format asks. Only a name for the pieces of a JPEG: it guards nothing.
fn md5(b: &[u8]) -> String {
    let mut s = [0x6745_2301u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    let mut all = b.to_vec();
    all.push(0x80);
    all.resize((b.len() + 8) / 64 * 64 + 56, 0);
    all.extend((b.len() as u64).wrapping_mul(8).to_le_bytes());
    for part in all.chunks_exact(64) {
        let m: Vec<u32> = part.chunks_exact(4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]])).collect();
        let [mut p, mut q, mut r, mut t] = s;
        for i in 0..64 {
            let (f, at) = match i / 16 {
                0 => ((q & r) | (!q & t), i),
                1 => ((t & q) | (!t & r), 5 * i + 1),
                2 => (q ^ r ^ t, 3 * i + 5),
                _ => (r ^ (q | !t), 7 * i),
            };
            let n = p.wrapping_add(f).wrapping_add(SINE[i]).wrapping_add(m[at % 16]);
            (p, t, r) = (t, r, q);
            q = q.wrapping_add(n.rotate_left(TURN[i / 16][i % 4]));
        }
        for (s, v) in s.iter_mut().zip([p, q, r, t]) {
            *s = s.wrapping_add(v);
        }
    }
    s.iter().flat_map(|v| v.to_le_bytes()).map(|v| format!("{v:02X}")).collect()
}
const TURN: [[u32; 4]; 4] = [[7, 12, 17, 22], [5, 9, 14, 20], [4, 11, 16, 23], [6, 10, 15, 21]];
#[rustfmt::skip]
const SINE: [u32; 64] = [
    0xd76a_a478, 0xe8c7_b756, 0x2420_70db, 0xc1bd_ceee, 0xf57c_0faf, 0x4787_c62a, 0xa830_4613, 0xfd46_9501,
    0x6980_98d8, 0x8b44_f7af, 0xffff_5bb1, 0x895c_d7be, 0x6b90_1122, 0xfd98_7193, 0xa679_438e, 0x49b4_0821,
    0xf61e_2562, 0xc040_b340, 0x265e_5a51, 0xe9b6_c7aa, 0xd62f_105d, 0x0244_1453, 0xd8a1_e681, 0xe7d3_fbc8,
    0x21e1_cde6, 0xc337_07d6, 0xf4d5_0d87, 0x455a_14ed, 0xa9e3_e905, 0xfcef_a3f8, 0x676f_02d9, 0x8d2a_4c8a,
    0xfffa_3942, 0x8771_f681, 0x6d9d_6122, 0xfde5_380c, 0xa4be_ea44, 0x4bde_cfa9, 0xf6bb_4b60, 0xbebf_bc70,
    0x289b_7ec6, 0xeaa1_27fa, 0xd4ef_3085, 0x0488_1d05, 0xd9d4_d039, 0xe6db_99e5, 0x1fa2_7cf8, 0xc4ac_5665,
    0xf429_2244, 0x432a_ff97, 0xab94_23a7, 0xfc93_a039, 0x655b_59c3, 0x8f0c_cc92, 0xffef_f47d, 0x8584_5dd1,
    0x6fa8_7e4f, 0xfe2c_e6e0, 0xa301_4314, 0x4e08_11a1, 0xf753_7e82, 0xbd3a_f235, 0x2ad7_d2bb, 0xeb86_d391,
];

#[cfg(test)]
mod tests {
    use super::{md5, plain};
    #[test]
    fn names_of_pieces() {
        let many = "1234567890".repeat(8);
        for (text, want) in [
            ("", "D41D8CD98F00B204E9800998ECF8427E"),
            ("abc", "900150983CD24FB0D6963F7D28E17F72"),
            (&"a".repeat(55), "EF1772B6DFF9A122358552954AD0DF65"),
            (&"a".repeat(56), "3B0C8AC703F828B04C6C197006D17218"),
            (&many, "57EDF4A22BE3C955AC49DA2E2107B67A"),
        ] {
            assert_eq!(md5(text.as_bytes()), want);
        }
    }
    #[test]
    fn letters_by_name_and_number() {
        assert_eq!(plain("a&#10;b &#x41;&quot;&apos;&amp;lt; é&"), "a\nb A\"'&lt; é&");
        for s in ["&nope;", "&#x110000;", "&#9999999;", "&#xd800;", "&#;", "&#x;", "&;", "&#+5;", "&#x+5;", "&é;"] {
            assert_eq!(plain(s), s);
        }
    }
}
