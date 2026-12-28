use pandora_photo::{open, save, Exif, Format, Keep};

const PHONE: &[u8] = include_bytes!("../../cli/tests/app/phone.jpg");
const PICTURE: &[u8] = include_bytes!("../../cli/tests/app/picture.png");

/// A TIFF block with a camera, a lens, a maker note and a place, in either byte order.
fn block(little: bool) -> Vec<u8> {
    let (n2, n4) = (
        |n: u16| if little { n.to_le_bytes() } else { n.to_be_bytes() },
        |n: u32| if little { n.to_le_bytes() } else { n.to_be_bytes() },
    );
    let mut out = [if little { &b"II"[..] } else { b"MM" }, &n2(42), &n4(8)].concat();
    let mut data = vec![];
    let mut dir = |out: &mut Vec<u8>, tags: &[(u16, u16, u32, Vec<u8>)], links: &[(u16, u32)]| {
        let after = 200 + data.len() as u32;
        let mut own: Vec<u8> = vec![];
        out.extend(n2((tags.len() + links.len()) as u16));
        for (t, kind, count, v) in tags {
            out.extend([&n2(*t)[..], &n2(*kind), &n4(*count)].concat());
            if v.len() <= 4 {
                out.extend([&v[..], &[0; 4][v.len()..]].concat());
            } else {
                out.extend(n4(after + own.len() as u32));
                own.extend(v);
            }
        }
        for (t, to) in links {
            out.extend([&n2(*t)[..], &n2(4), &n4(1), &n4(*to)].concat());
        }
        out.extend([0; 4]);
        data.extend(own);
    };
    let two = |a: u32, b: u32| [n4(a), n4(b)].concat();
    dir(
        &mut out,
        &[
            (0x010f, 2, 5, b"SONY\0".into()),
            (0x0110, 2, 10, b"ILCE-7M4 \0".into()),
            (0x0112, 3, 1, n2(1).into()),
        ],
        &[(0x8769, 74), (0x8825, 74 + 78)],
    );
    dir(
        &mut out,
        &[
            (0x829a, 5, 1, two(1, 250)),
            (0x829d, 5, 1, two(18, 10)),
            (0x8827, 3, 1, n2(6400).into()),
            (0x920a, 5, 1, two(85, 1)),
            (0x927c, 7, 8, b"SECRETS!".into()),
            (0xa434, 2, 5, b"85mm\0".into()),
        ],
        &[],
    );
    dir(
        &mut out,
        &[
            (2, 5, 3, [two(6, 1), two(10, 1), two(0, 1)].concat()),
            (4, 5, 3, [two(106, 1), two(49, 1), two(0, 1)].concat()),
        ],
        &[],
    );
    assert!(out.len() <= 200);
    out.resize(200, 0);
    out.extend(data);
    out
}

#[test]
fn facts_in_both_byte_orders() {
    for little in [true, false] {
        let x = Exif::read(&block(little)).unwrap();
        let f = Exif::facts(Some(&x), 30, 20);
        assert_eq!(
            f,
            serde_json::json!({ "iso": 6400.0, "aperture": 1.8, "shutter": 0.004, "focalLength": 85.0, "camera": "SONY ILCE-7M4", "lens": "85mm", "width": 30, "height": 20, "raw": false })
        );
        assert!(x.has_location());
    }
}

#[test]
fn only_what_was_asked_for_is_kept() {
    let x = Exif::read(&block(false)).unwrap();
    let has = |b: &[u8], s: &[u8]| b.windows(s.len()).any(|w| w == s);
    for format in [Format::Jpeg, Format::Png] {
        let file = |keep| save(4, 2, vec![9; 32], format, 90, Some(&x), keep).unwrap();
        let (none, some, all) = (file(Keep::Nothing), file(Keep::NoLocation), file(Keep::All));
        assert!(open(&none).unwrap().exif.is_none() && !has(&none, b"SONY"));
        let kept = open(&some).unwrap().exif.unwrap();
        assert!(!kept.has_location() && has(&some, b"SONY"));
        let kept = open(&all).unwrap().exif.unwrap();
        assert!(kept.has_location());
        assert_eq!(Exif::facts(Some(&kept), 4, 2)["lens"], "85mm");
        assert!([none, some, all].iter().all(|f| !has(f, b"SECRETS!")), "maker notes never leave");
    }
}

#[test]
fn see_through_becomes_white_in_a_jpeg() {
    let b = save(8, 8, [0, 0, 0, 0].repeat(64), Format::Jpeg, 90, None, Keep::Nothing).unwrap();
    assert!(open(&b).unwrap().rgba.iter().all(|v| *v >= 254));
}

#[test]
fn a_huge_picture_is_refused_before_it_takes_memory() {
    let mut b = PICTURE.to_vec();
    b[16..24].copy_from_slice(&[0, 1, 0, 0, 0, 1, 0, 0]);
    // The checksum of the header, so that only the size is wrong.
    let mut c = !0u32;
    for x in &b[12..29] {
        c ^= u32::from(*x);
        for _ in 0..8 {
            c = (c >> 1) ^ if c & 1 == 1 { 0xedb8_8320 } else { 0 };
        }
    }
    b[29..33].copy_from_slice(&(!c).to_be_bytes());
    assert!(open(&b).err().unwrap().contains("too large"));
}

#[test]
fn damaged_files_never_crash_it() {
    let mut seed = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(7u64);
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % n
    };
    let runs = std::env::var("RUNS").ok().and_then(|s| s.parse().ok()).unwrap_or(400);
    let exif = block(true);
    let (mut good, mut bad) = (0, 0);
    for i in 0..runs {
        for file in [PHONE, PICTURE, &exif] {
            let mut b = file.to_vec();
            for _ in 0..=next(6) {
                // Mostly near the start, where the headers are.
                let at = if next(3) > 0 { next(b.len().min(900)) } else { next(b.len()) };
                match next(4) {
                    0 => b.truncate(at.max(1)),
                    1 => b[at] = [0, 255, 1, 127][next(4)],
                    2 => {
                        b.remove(at);
                    }
                    _ => b[at] ^= 1 << next(8),
                }
                if b.is_empty() {
                    b.push(0);
                }
            }
            if file == &exif[..] {
                if let Some(x) = Exif::read(&b) {
                    Exif::facts(Some(&x), 1, 1);
                    x.write(true, 1, 1);
                }
            } else if let Ok(p) = open(&b) {
                assert_eq!(p.rgba.len(), p.w * p.h * 4, "run {i}");
                good += 1;
            } else {
                bad += 1;
            }
        }
    }
    assert!(good > 0 && bad > 0, "{good} opened, {bad} refused");
}
