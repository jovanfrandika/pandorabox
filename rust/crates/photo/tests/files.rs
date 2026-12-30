use aureliano_colour::Space;
use aureliano_photo::{open, open_deep, open_raw, save, Exif, Format, Keep};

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

/// What a made-up camera writes: a DNG of w x h with 16 bits per place on its sensor.
struct Dng {
    w: u32,
    h: u32,
    turned: u16,
    /// 1: as they are. Others are unknown.
    packed: u16,
    /// The one that is upright, for programs that cannot read the sensor.
    preview: &'static [u8],
    dots: Vec<u16>,
}
impl Dng {
    /// at: red, green and blue of a place, 0 to 1.
    fn new(w: u32, h: u32, at: impl Fn(u32, u32) -> [f64; 3]) -> Dng {
        let dot = |i| {
            let (x, y) = (i % w, i / w);
            (at(x, y)[(x % 2 + y % 2) as usize] * 65535.0).round() as u16
        };
        Dng {
            w,
            h,
            turned: 1,
            packed: 1,
            preview: &[],
            dots: (0..w * h).map(dot).collect(),
        }
    }
    fn write(&self) -> Vec<u8> {
        type Tag = (u16, u16, u32, Vec<u8>);
        let short = |t: u16, v: &[u16]| -> Tag { (t, 3, v.len() as u32, v.iter().flat_map(|v| v.to_le_bytes()).collect()) };
        let long = |t: u16, v: u32| -> Tag { (t, 4, 1, v.to_le_bytes().into()) };
        let bytes = |t: u16, kind: u16, v: &[u8]| -> Tag { (t, kind, v.len() as u32, v.into()) };
        let parts = |t: u16, kind: u16, v: &[i32]| -> Tag {
            let v: Vec<u8> = v.iter().flat_map(|v| [v.to_le_bytes(), 10_000i32.to_le_bytes()].concat()).collect();
            (t, kind, v.len() as u32 / 8, v)
        };
        // A directory at `at`, and what does not fit in it right after.
        let dir = |at: usize, tags: &[Tag]| {
            let mut out = (tags.len() as u16).to_le_bytes().to_vec();
            let mut own: Vec<u8> = vec![];
            for (t, kind, count, v) in tags {
                out.extend([&t.to_le_bytes()[..], &kind.to_le_bytes(), &count.to_le_bytes()].concat());
                if v.len() <= 4 {
                    out.extend([&v[..], &[0; 4][v.len()..]].concat());
                } else {
                    out.extend(((at + 6 + tags.len() * 12 + own.len()) as u32).to_le_bytes());
                    own.extend(v);
                    own.resize(own.len() + own.len() % 2, 0);
                }
            }
            out.extend([0; 4]);
            out.extend(own);
            out
        };
        let make = |exif: usize, sensor: usize, preview: usize, dots: usize| {
            let own = [
                long(254, 0),
                long(256, self.w),
                long(257, self.h),
                short(258, &[16]),
                short(259, &[self.packed]),
                short(262, &[32803]),
                long(273, dots as u32),
                short(277, &[1]),
                long(278, self.h),
                long(279, self.dots.len() as u32 * 2),
                short(33421, &[2, 2]),
                bytes(33422, 1, &[0, 1, 1, 2]),
                long(50717, 65535),
            ];
            let mut camera = vec![
                bytes(271, 2, b"Testcam\0"),
                bytes(272, 2, b"R-1\0"),
                short(274, &[self.turned]),
                long(0x8769, exif as u32),
                bytes(50706, 1, &[1, 4, 0, 0]),
                bytes(50708, 2, b"Testcam R-1\0"),
                // From the eye's colours to those of sRGB: this sensor sees like a screen.
                parts(50721, 10, &[32406, -15372, -4986, -9689, 18758, 415, 557, -2040, 10570]),
                parts(50728, 5, &[10_000; 3]),
                short(50778, &[21]),
            ];
            // The sensor is beside the preview, or in its place when there is none.
            if self.preview.is_empty() {
                camera.extend(own.clone());
            } else {
                camera.extend([
                    long(254, 1),
                    long(256, 160),
                    long(257, 240),
                    short(258, &[8, 8, 8]),
                    short(259, &[7]),
                    short(262, &[6]),
                    long(273, preview as u32),
                    short(277, &[3]),
                    long(278, 240),
                    long(279, self.preview.len() as u32),
                    long(330, sensor as u32),
                ]);
            }
            camera.sort_by_key(|t| t.0);
            let first = dir(8, &camera);
            let second = dir(
                8 + first.len(),
                &[
                    parts(0x829a, 5, &[40]),
                    parts(0x829d, 5, &[18_000]),
                    short(0x8827, &[6400]),
                    parts(0x920a, 5, &[850_000]),
                    bytes(0xa434, 2, b"85mm\0"),
                ],
            );
            let third = dir(8 + first.len() + second.len(), &own);
            let ends = [8 + first.len(), 8 + first.len() + second.len(), 8 + first.len() + second.len() + third.len()];
            ([&b"II*\0\x08\0\0\0"[..], &first, &second, &third].concat(), ends)
        };
        let [exif, sensor, preview] = make(0, 0, 0, 0).1;
        let dots = preview + self.preview.len() + self.preview.len() % 2;
        let mut out = make(exif, sensor, preview, dots).0;
        out.extend(self.preview);
        out.resize(dots, 0);
        out.extend(self.dots.iter().flat_map(|v| v.to_le_bytes()));
        out
    }
}

/// Eight colours side by side, darker towards the bottom.
fn patches(x: u32, y: u32) -> [f64; 3] {
    let c = [
        [0.5, 0.5, 0.5],
        [0.6, 0.1, 0.1],
        [0.1, 0.6, 0.1],
        [0.1, 0.1, 0.6],
        [0.6, 0.6, 0.1],
        [0.1, 0.6, 0.6],
        [0.6, 0.1, 0.6],
        [0.02, 0.02, 0.02],
    ];
    c[(x / 16) as usize % 8].map(|v| v * if y < 32 { 1.0 } else { 0.25 })
}

/// The colours in the middle of the patches, and what LibRaw 0.22 in the app
/// (libraw-wasm 1.6.0) makes of the same file.
#[test]
fn raw_photos_start_as_in_the_app() {
    let dng = Dng::new(128, 64, patches).write();
    let (grey, dark) = ([[55923; 3], [39699; 3]], [[21909; 3], [11686; 3]]);
    let wide = [
        [[53489, 40476, 38189], [37722, 26771, 24734]],
        [[48043, 57411, 41206], [33237, 40899, 27412]],
        [[39414, 37947, 57123], [25827, 24515, 40667]],
        [[57846, 58211, 41802], [41248, 41542, 27932]],
        [[48975, 57546, 58155], [34011, 41007, 41496]],
        [[54137, 40917, 57320], [38250, 27159, 40825]],
    ];
    let (hi, lo) = ([58340, 41645], [37377, 23996]);
    let on = |r: bool, g: bool, b: bool| [0, 1].map(|k| [r, g, b].map(|on| if on { hi[k] } else { lo[k] }));
    let narrow = [
        on(true, false, false),
        on(false, true, false),
        on(false, false, true),
        on(true, true, false),
        on(false, true, true),
        on(true, false, true),
    ];
    for (space, colours) in [(Space::Wide, wide), (Space::Srgb, narrow)] {
        let p = open_raw(&dng, space, 2).unwrap();
        assert!((p.w, p.h) == (128, 64) && p.space == space && p.note.is_none());
        // The brightest colour is 0.6. With process 1, 1% of the picture is white.
        let start = if space == Space::Wide { 1.68..1.80 } else { 1.26..1.30 };
        assert!(p.raw.is_some_and(|g| start.contains(&g)), "{:?}", p.raw);
        for (x, want) in std::iter::once(grey).chain(colours).chain([dark]).enumerate() {
            for (k, y) in [16, 48].into_iter().enumerate() {
                let got = p.rgba[y * 128 + x * 16 + 8];
                assert!(
                    (0..3).all(|c| got[c].abs_diff(want[k][c]) <= 30) && got[3] == 65535,
                    "{x} {k}: {got:?}, not {:?}",
                    want[k]
                );
            }
        }
    }
    let p = open_deep(&dng, 2).unwrap();
    assert_eq!(p.space, Space::Wide);
    let f = p.facts();
    assert!(f["raw"] == true && f["iso"] == 6400.0 && f["shutter"] == 0.004 && f["aperture"] == 1.8 && f["focalLength"] == 85.0);
    assert!(f["camera"] == "Testcam R-1" && f["lens"] == "85mm" && f["width"] == 128 && f["height"] == 64);
    // 8 bits are for other photos.
    assert!(open(&dng).is_err() && open_deep(PICTURE, 2).unwrap().facts()["raw"] == false);
}

#[test]
fn raw_photos_are_turned_upright() {
    let bright = |x: u32, y: u32| [if x < 16 && y < 16 { 0.7 } else { 0.1 }; 3];
    // Where the bright corner of the sensor goes.
    for (turned, w, right, bottom) in [(1, 64, false, false), (3, 64, true, true), (6, 48, true, false), (8, 48, false, true)] {
        let mut d = Dng::new(64, 48, bright);
        d.turned = turned;
        let p = open_deep(&d.write(), 2).unwrap();
        assert_eq!((p.w, p.h), (w, 112 - w), "{turned}");
        let at = |x: usize, y: usize| p.rgba[y * p.w + x][1] > 40_000;
        for (r, b) in [(false, false), (true, false), (false, true), (true, true)] {
            let there = at(if r { p.w - 8 } else { 8 }, if b { p.h - 8 } else { 8 });
            assert_eq!(there, (r, b) == (right, bottom), "{turned} {r} {b}");
        }
        // The new file is upright: nothing turns it again.
        assert_eq!(Exif::read(&p.exif.unwrap().write(false, 1, 1).unwrap()).unwrap().orientation(), 1);
    }
}

#[test]
fn a_dark_raw_photo_starts_brighter() {
    let gain = |v: f64, space, develop| {
        let p = open_raw(&Dng::new(64, 48, |_, _| [v; 3]).write(), space, develop).unwrap();
        assert_eq!(p.develop, if space == Space::Wide { develop } else { 1 });
        p.raw.unwrap()
    };
    // Eight times is the most, in process 1 and in process 2 as it was.
    for (space, develop) in [(Space::Srgb, 1), (Space::Srgb, 2), (Space::Wide, 1)] {
        let old = |v| gain(v, space, develop);
        assert!(old(0.98) < 1.05 && (1.5..3.0).contains(&old(0.3)) && old(0.0) == 8.0);
    }
    // `develop: 2` does not make all photos as bright. Twelve times is the most.
    let new = |v| gain(v, Space::Wide, 2);
    for v in [0.98, 0.5, 0.25, 0.05] {
        let want = 1.25 * (v as f32).powf(-0.65);
        assert!((new(v) / want - 1.0).abs() < 0.02, "{v}: {}, not {want}", new(v));
    }
    assert_eq!(new(0.0), 12.0);
}

#[test]
fn a_sensor_nobody_can_read_leaves_the_preview() {
    let mut d = Dng::new(64, 48, patches);
    (d.packed, d.preview, d.turned) = (60_000, PHONE, 1);
    let own = open_deep(PHONE, 2).unwrap();
    let p = open_deep(&d.write(), 2).unwrap();
    assert!(p.raw.is_none() && p.note.is_some_and(|n| n.contains("JPEG inside")) && p.facts()["raw"] == false);
    assert!((p.w, p.h) == (own.w, own.h) && p.rgba == own.rgba);
    // The same for process 1.
    assert_eq!(open(&d.write()).unwrap().rgba, open(PHONE).unwrap().rgba);
    // This one says itself how it was held.
    d.turned = 8;
    assert_eq!(open_deep(&d.write(), 2).unwrap().rgba, own.rgba);
    // One that does not is turned like the photo.
    let plain = open(PHONE).unwrap();
    let plain = save(plain.w, plain.h, plain.rgba, Format::Jpeg, 90, None, Keep::Nothing).unwrap();
    d.preview = Box::leak(plain.into_boxed_slice());
    let p = open_deep(&d.write(), 2).unwrap();
    assert!((p.w, p.h) == (own.h, own.w) && p.original == (p.w, p.h));
    d.preview = &[];
    let no = open_deep(&d.write(), 2).err().unwrap();
    assert!(no.contains("not supported"), "{no}");
}

#[test]
fn raw_photos_have_limits() {
    let mut d = Dng::new(64, 48, patches);
    for (w, h) in [(60_000, 60_000), (u32::MAX, u32::MAX), (200_000, 1), (0, 48)] {
        (d.w, d.h) = (w, h);
        assert!(open_deep(&d.write(), 2).is_err(), "{w} x {h}");
    }
    // A short one is damaged, not half a photo.
    let all = Dng::new(64, 48, patches).write();
    assert!(open_deep(&all[..all.len() - 500], 2).is_err());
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
    let raw = Dng::new(64, 48, patches).write();
    let (mut good, mut bad) = (0, 0);
    for i in 0..runs {
        for file in [PHONE, PICTURE, &exif, &raw] {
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
            } else if file == &raw[..] {
                match open_deep(&b, 2) {
                    Ok(p) => assert_eq!(p.rgba.len(), p.w * p.h, "run {i}"),
                    Err(e) => assert!(!e.is_empty()),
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
