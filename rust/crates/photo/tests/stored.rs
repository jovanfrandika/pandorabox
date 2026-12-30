//! Manifests stored in photos. The files in test/stored were made by the web app's own
//! code (its embedManifest, tiffXmp and manifestFor, version 0.10.0), and so were the sums. The
//! names in them were changed for 0.18.0, by the same code with the new names.
use aureliano_photo::{embed, is_photo, manifest_in, open, Format};
use sha2::{Digest, Sha256};

const MOST: usize = 8 * 1024 * 1024;
const PHONE: &[u8] = include_bytes!("../../cli/tests/app/phone.jpg");
const PICTURE: &[u8] = include_bytes!("../../cli/tests/app/picture.png");
const APP: [(&str, &[u8]); 4] = [
    ("jpg", include_bytes!("../../../../test/stored/app.jpg")),
    ("png", include_bytes!("../../../../test/stored/app.png")),
    ("webp", include_bytes!("../../../../test/stored/app.webp")),
    ("tif", include_bytes!("../../../../test/stored/app.tif")),
];
fn long() -> String {
    format!("kind: Edit\n{}", "# <many> strokes é & more\n".repeat(9000))
}

#[test]
fn what_the_app_wrote_is_read() {
    for (kind, b) in APP {
        let text = manifest_in(b, MOST).expect(kind);
        assert!(text.starts_with("apiVersion: aureliano/v1\nkind: Edit\n"), "{kind}");
        assert!(text.contains("file: \"Phone é & <1>.jpg\""), "{kind}: {text}");
        assert_eq!(text.contains("iso: 400"), kind == "jpg", "only with the photo's details");
        assert!(is_photo(b));
        assert_eq!(manifest_in(b, text.chars().count() - 1), None, "longer than allowed");
    }
}

#[test]
fn written_like_the_app_does() {
    for (b, format, sum) in [
        (PHONE, Format::Jpeg, "62fb196db0f2c7f35c2f815e5642399e316562dca6c6f43f70187d9bfd1432f3"),
        (PICTURE, Format::Png, "3ed038e6ac56c17d817b6f3f09d3ee32beeb4054837255d407373b49cf463501"),
    ] {
        let out = embed(b, format, &long(), MOST).unwrap();
        let got: String = Sha256::digest(&out).iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(got, sum);
        assert_eq!(manifest_in(&out, MOST).unwrap(), long());
        assert_eq!(manifest_in(b, MOST), None);
        // The picture is the one it was.
        let (a, b) = (open(b).unwrap(), open(&out).unwrap());
        assert!(a.rgba == b.rgba && a.exif == b.exif);
    }
    // One of the app's own, from the picture without it.
    for (at, format) in [(0, Format::Jpeg), (1, Format::Png)] {
        let b = APP[at].1;
        let from = b.windows(4).position(|w| w == if at == 0 { b"http" } else { b"iTXt" }).unwrap() - 4;
        let len = if at == 0 {
            2 + usize::from(u16::from_be_bytes([b[from + 2], b[from + 3]]))
        } else {
            12 + u32::from_be_bytes(b[from..from + 4].try_into().unwrap()) as usize
        };
        let bare = [&b[..from], &b[from + len..]].concat();
        assert_eq!(manifest_in(&bare, MOST), None);
        assert!(embed(&bare, format, &manifest_in(b, MOST).unwrap(), MOST).unwrap() == b);
    }
}

#[test]
fn what_cannot_be_stored() {
    let no = |text: &str, most| embed(PHONE, Format::Jpeg, text, most).unwrap_err();
    for bad in ["a\0b", "\u{1b}[31m", "\u{fffe}", "\r"] {
        assert!(no(bad, MOST).contains("letters"), "{bad:?}");
    }
    assert!(no(&"&".repeat(1000), 1000).contains("too large"));
    assert!(embed(&[0xff], Format::Jpeg, "a", MOST).is_err() && embed(&[], Format::Png, "a", MOST).is_err());
}

const SCAN: &[u8] = &[0xff, 0xda, 0, 2, 1, 2, 3, 0xff, 0xd9];
fn segment(body: &[u8]) -> Vec<u8> {
    [&[0xff, 0xe1], &((body.len() + 2) as u16).to_be_bytes()[..], body].concat()
}
fn with(parts: &[Vec<u8>]) -> Vec<u8> {
    [&[0xff, 0xd8][..], &parts.concat(), SCAN].concat()
}
fn xmp(s: &str) -> Vec<u8> {
    segment(&[b"http://ns.adobe.com/xap/1.0/\0", s.as_bytes()].concat())
}
fn from(s: &str) -> Option<String> {
    manifest_in(&with(&[xmp(s)]), MOST)
}
const NS: &str = "https://diego.spelvia.com/ns/manifest/1.0/";

#[test]
fn written_in_another_way_by_another_program() {
    assert_eq!(
        from(&format!("<r xmlns:ns1 = '{NS}'><ns1:Manifest>a&#10;b &#x41;&quot;&nope;</ns1:Manifest></r>")).unwrap(),
        "a\nb A\"&nope;"
    );
    assert_eq!(from(&format!("<r xmlns:q=\"{NS}\" q:Manifest=\"a&#xA;b\"/>")).unwrap(), "a\nb");
    let far = format!("xmlns:{}=\"{NS}\"", "a".repeat(60000));
    for s in [
        String::new(),
        NS.into(),
        far,
        format!("<r xmlns:q=\"{NS}\">"),
        format!("<r xmlns:é=\"{NS}\"><é:Manifest>x</é:Manifest>"),
        format!("<r xmlns:q=\"{NS}\"><q:Manifest>no end"),
        format!("<r xmlns:q=\"{NS}\"><q:Manifest></q:Manifest></r>"),
        "<r xmlns:q=\"other\"><q:Manifest>x</q:Manifest>".into(),
        // A small file that would become a very large one.
        format!("<!DOCTYPE r [<!ENTITY a \"ha\"><!ENTITY b \"&a;&a;\">]><r xmlns:q=\"{NS}\"><q:Manifest>&b;</q:Manifest></r>"),
    ] {
        assert_eq!(from(&s), None, "{}", &s[..s.len().min(90)]);
    }
}

/// A segment of the extended kind: name, full length, place, data.
fn piece(id: &str, full: usize, at: usize, data: &[u8]) -> Vec<u8> {
    segment(
        &[
            b"http://ns.adobe.com/xmp/extension/\0",
            id.as_bytes(),
            &(full as u32).to_be_bytes(),
            &(at as u32).to_be_bytes(),
            data,
        ]
        .concat(),
    )
}

#[test]
fn pieces_of_a_jpeg_have_to_fit() {
    let whole = format!("<r xmlns:q=\"{NS}\" q:Manifest=\"found\"/>");
    let (x, n) = (whole.as_bytes(), whole.len());
    let id = "3ED6E5E1F3B2A6D1F4B1F1B1C1D1E1F1"; // not its sum
    let main = |id: &str| xmp(&format!("<r xmlns:n=\"http://ns.adobe.com/xmp/note/\" n:HasExtendedXMP=\"{id}\"/>"));
    assert_eq!(manifest_in(&with(&[main(id), piece(id, n, 0, x)]), MOST), None, "a wrong sum");
    let id = SUM;
    let ok = Some("found".to_string());
    let get = |list: &[Vec<u8>]| manifest_in(&with(&[&[main(id)], list].concat()), MOST);
    assert_eq!(get(&[piece(id, n, 0, x)]), ok);
    assert_eq!(get(&[piece(id, n, 20, &x[20..]), piece(id, n, 0, &x[..20])]), ok, "in any order");
    let other = "0".repeat(32);
    assert_eq!(get(&[piece(&other, 9, 0, b"x"), piece(id, n, 0, x)]), ok, "a piece of something else");
    for (why, list) in [
        ("one is missing", vec![piece(id, n, 0, &x[..20])]),
        ("the first is missing", vec![piece(id, n, 20, &x[20..])]),
        ("a gap", vec![piece(id, n, 0, &x[..20]), piece(id, n, 21, &x[21..])]),
        ("on top of each other", vec![piece(id, n, 0, &x[..21]), piece(id, n, 20, &x[20..])]),
        ("twice", vec![piece(id, n, 0, x), piece(id, n, 0, x)]),
        ("two lengths", vec![piece(id, n, 0, &x[..20]), piece(id, n + 1, 20, &x[20..])]),
        ("longer than it says", vec![piece(id, n - 1, 0, x)]),
        ("shorter than it says", vec![piece(id, n + 1, 0, x)]),
        ("4 GB, it says", vec![piece(id, 0xffff_ffff, 0, x)]),
        ("empty", vec![piece(id, 0, 0, b"")]),
        ("empty ones without end", vec![piece(id, n, 0, b""); 5000]),
    ] {
        assert_eq!(get(&list), None, "{why}");
    }
    assert_eq!(manifest_in(&with(&[piece(id, n, 0, x)]), MOST), None, "nothing asks for it");
    assert_eq!(manifest_in(&with(&[main(&id.to_lowercase()), piece(id, n, 0, x)]), MOST), None);
}
/// The MD5 of the text in that test.
const SUM: &str = "43D9759BE9713806C31E81C04DC85F60";

#[test]
fn other_files_that_lie() {
    let chunk = |len: u32, body: &[u8]| [&PICTURE[..33], &len.to_be_bytes(), body, &[0; 4]].concat();
    let text = format!("<r xmlns:q=\"{NS}\" q:Manifest=\"found\"/>");
    let good = [b"iTXtXML:com.adobe.xmp\0\0\0\0\0", text.as_bytes()].concat();
    let len = good.len() as u32 - 4;
    assert_eq!(manifest_in(&chunk(len, &good), MOST).unwrap(), "found");
    for len in [0xffff_ffff, 0x7fff_ffff, len + 5, 3, 0] {
        assert_eq!(manifest_in(&chunk(len, &good), MOST), None, "{len}");
    }
    // A compressed one is not opened at all, so it cannot grow.
    let mut packed = good.clone();
    packed[22] = 1;
    assert_eq!(manifest_in(&chunk(len, &packed), MOST), None);

    let tiff = |big: bool, first: u32, tag: u16, kind: u16, len: u32, at: u32| {
        let (n2, n4) = (
            |n: u16| if big { n.to_be_bytes() } else { n.to_le_bytes() },
            |n: u32| if big { n.to_be_bytes() } else { n.to_le_bytes() },
        );
        let head = if big { b"MM\0*" } else { b"II*\0" };
        [&head[..], &n4(first), &n2(1), &n2(tag), &n2(kind), &n4(len), &n4(at), &n4(8), text.as_bytes()].concat()
    };
    let n = text.len() as u32;
    for big in [true, false] {
        assert_eq!(manifest_in(&tiff(big, 8, 700, 1, n, 26), MOST).unwrap(), "found");
        for (first, tag, kind, len, at) in [
            (8, 700, 1, n + 1, 26),
            (8, 700, 2, n, 26),
            (8, 701, 1, n, 26),
            (8, 700, 1, 0xffff_ffff, 26),
            (8, 700, 1, n, 0xffff_ffff),
            (0xffff_fff0, 700, 1, n, 26),
            (8, 700, 1, 0, 26),
        ] {
            assert_eq!(manifest_in(&tiff(big, first, tag, kind, len, at), MOST), None);
        }
    }
    for b in [
        &b""[..],
        b"\xff\xd8",
        b"\xff\xd8\xff",
        b"\x89PNG",
        b"II*\0",
        b"MM\0*\xff\xff\xff\xff",
        b"RIFF....WEBP",
        b"RIFF....WEBPXMP \xff\xff\xff\xff",
        b"RIFF....WEBPxxxx\xff\xff\xff\xff",
    ] {
        assert_eq!(manifest_in(b, MOST), None);
    }
}

#[test]
fn damaged_files_give_nothing_or_a_text() {
    let mut seed = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(7u64);
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % n
    };
    let runs = std::env::var("RUNS").ok().and_then(|s| s.parse().ok()).unwrap_or(2000);
    let split = embed(APP[0].1, Format::Jpeg, &"# a < b\n".repeat(9000), MOST).unwrap();
    let (mut found, mut nothing) = (0, 0);
    for i in 0..runs {
        for b in APP.iter().map(|a| a.1).chain([&split[..]]) {
            let mut b = b.to_vec();
            for _ in 0..=next(5) {
                let at = if next(3) > 0 { next(b.len().min(700)) } else { next(b.len()) };
                match next(5) {
                    0 if next(4) == 0 => b.truncate(at.max(1)),
                    1 => b[at] = [0, 255, 1, 127, b'<', b'&', b'"', b':'][next(8)],
                    2 => {
                        b.remove(at);
                    }
                    3 => {
                        let to = (at + next(80)).min(b.len());
                        let copy = b[at..to].to_vec();
                        b.splice(at..at, copy);
                    }
                    _ => b[at] ^= 1 << next(8),
                }
                if b.is_empty() {
                    b.push(0);
                }
            }
            match manifest_in(&b, 100_000) {
                Some(t) => {
                    assert!(!t.is_empty() && t.len() <= 300_000, "run {i}");
                    found += 1;
                }
                None => nothing += 1,
            }
        }
    }
    assert!(found > 0 && nothing > 0, "{found} found, {nothing} not");
}
