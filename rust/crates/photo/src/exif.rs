//! EXIF: read from the original, rebuilt from an allow-list. Maker notes,
//! thumbnails and unknown tags are dropped. Every read is bounds-checked.
use serde_json::{json, Value as Json};
use std::collections::BTreeMap;

const MAX_VALUE: usize = 4096;
/// A JPEG segment holds just under 64 KB.
const MAX_EXIF: usize = 60_000;
const IFD0: [u16; 11] = [0x010e, 0x010f, 0x0110, 0x0112, 0x011a, 0x011b, 0x0128, 0x0131, 0x0132, 0x013b, 0x8298];
const EXIF: [u16; 46] = [
    0x829a, 0x829d, 0x8822, 0x8827, 0x8830, 0x8831, 0x8832, 0x9003, 0x9004, 0x9010, 0x9011, 0x9012, 0x9201, 0x9202, 0x9203, 0x9204, 0x9205, 0x9206, 0x9207,
    0x9208, 0x9209, 0x920a, 0x9286, 0x9290, 0x9291, 0x9292, 0xa20e, 0xa20f, 0xa210, 0xa215, 0xa217, 0xa401, 0xa402, 0xa403, 0xa404, 0xa405, 0xa406, 0xa408,
    0xa409, 0xa40a, 0xa40c, 0xa430, 0xa431, 0xa432, 0xa433, 0xa434,
];
const LENS_SERIAL: u16 = 0xa435;

#[derive(Debug, Clone, PartialEq)]
struct Tag {
    kind: u16,
    count: u32,
    /// Little-endian, whatever the file was.
    data: Vec<u8>,
}
type Tags = BTreeMap<u16, Tag>;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Exif {
    main: Tags,
    exif: Tags,
    gps: Tags,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Main,
    Exif,
    Gps,
}

struct Reader<'a> {
    b: &'a [u8],
    little: bool,
}
impl Reader<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        let b: [u8; 2] = self.b.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.little { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
    }
    fn u32(&self, at: usize) -> Option<usize> {
        let b: [u8; 4] = self.b.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) } as usize)
    }
    fn directory(&self, at: usize, part: Part, out: &mut Exif) -> Option<()> {
        if at < 8 {
            return None;
        }
        for i in 0..self.u16(at)?.min(512) as usize {
            let e = at + 2 + i * 12;
            let (tag, kind, count, place) = (self.u16(e)?, self.u16(e + 2)?, self.u32(e + 4)?, self.u32(e + 8)?);
            if part == Part::Main && (tag == 0x8769 || tag == 0x8825) {
                self.directory(place, if tag == 0x8769 { Part::Exif } else { Part::Gps }, out);
                continue;
            }
            let (allowed, into) = match part {
                Part::Main => (IFD0.contains(&tag), &mut out.main),
                Part::Exif => (EXIF.contains(&tag) || tag == LENS_SERIAL, &mut out.exif),
                Part::Gps => (tag <= 0x1f, &mut out.gps),
            };
            let (size, unit) = match kind {
                1 | 2 | 7 => (1, 1),
                3 => (2, 2),
                4 | 9 | 11 => (4, 4),
                5 | 10 => (8, 4),
                12 => (8, 8),
                _ => continue,
            };
            let len = count.saturating_mul(size);
            if !allowed || len == 0 || len > MAX_VALUE || into.contains_key(&tag) {
                continue;
            }
            let from = if len <= 4 { e + 8 } else { place };
            let Some(data) = from.checked_add(len).and_then(|to| self.b.get(from..to)) else {
                continue;
            };
            let mut data = data.to_vec();
            if !self.little {
                data.chunks_exact_mut(unit).for_each(<[u8]>::reverse);
            }
            into.insert(
                tag,
                Tag {
                    kind,
                    count: count as u32,
                    data,
                },
            );
        }
        Some(())
    }
}

fn number(t: Option<&Tag>) -> Option<f64> {
    let t = t?;
    let long = |at: usize| Some(f64::from(u32::from_le_bytes(t.data.get(at..at + 4)?.try_into().ok()?)));
    let n = match t.kind {
        3 => f64::from(u16::from_le_bytes(t.data.get(..2)?.try_into().ok()?)),
        4 => long(0)?,
        5 => long(0)? / long(4)?,
        _ => return None,
    };
    Some(n).filter(|n| n.is_finite() && *n > 0.0)
}
fn text(t: Option<&Tag>) -> Option<String> {
    let t = t.filter(|t| t.kind == 2)?;
    let end = t.data.iter().position(|c| *c == 0).unwrap_or(t.data.len());
    let s: String = String::from_utf8_lossy(&t.data[..end]).chars().filter(|c| !c.is_control()).collect();
    Some(s.trim().chars().take(200).collect()).filter(|s: &String| !s.is_empty())
}

impl Exif {
    /// From a TIFF block, as it is inside a JPEG or PNG.
    pub fn read(b: &[u8]) -> Option<Exif> {
        let little = match b.get(..2)? {
            b"II" => true,
            b"MM" => false,
            _ => return None,
        };
        let r = Reader { b, little };
        let mut out = Exif::default();
        r.directory(r.u32(4)?, Part::Main, &mut out);
        Some(out).filter(|o| *o != Exif::default())
    }
    /// How the camera was held; 1 is upright.
    pub fn orientation(&self) -> u8 {
        self.main.get(&0x0112).filter(|t| t.kind == 3).map_or(1, |t| t.data[0])
    }
    pub fn has_location(&self) -> bool {
        self.gps.contains_key(&2) && self.gps.contains_key(&4)
    }
    /// What formulas can ask about a photo of this size.
    pub fn facts(me: Option<&Exif>, w: usize, h: usize) -> Json {
        let empty = Exif::default();
        let me = me.unwrap_or(&empty);
        let x = |t: u16| me.exif.get(&t);
        let camera = [0x010f, 0x0110].into_iter().filter_map(|t| text(me.main.get(&t))).collect::<Vec<_>>().join(" ");
        json!({
            "iso": number(x(0x8827)), "aperture": number(x(0x829d)), "shutter": number(x(0x829a)), "focalLength": number(x(0x920a)),
            "camera": Some(camera).filter(|c| !c.is_empty()), "lens": text(x(0xa434)), "width": w, "height": h, "raw": false,
        })
    }

    /// A fresh little-endian block for an upright picture of w x h, or None when it is too large.
    pub fn write(&self, location: bool, w: usize, h: usize) -> Option<Vec<u8>> {
        let short = |n: u16| Tag {
            kind: 3,
            count: 1,
            data: n.to_le_bytes().into(),
        };
        let long = |n: usize| Tag {
            kind: 4,
            count: 1,
            data: (n as u32).to_le_bytes().into(),
        };
        let (mut main, mut exif, gps) = (self.main.clone(), self.exif.clone(), if location { self.gps.clone() } else { Tags::new() });
        main.insert(0x0112, short(1));
        exif.insert(
            0x9000,
            Tag {
                kind: 7,
                count: 4,
                data: b"0232".into(),
            },
        );
        exif.insert(0xa001, short(1)); // sRGB
        exif.insert(0xa002, long(w));
        exif.insert(0xa003, long(h));
        main.insert(0x8769, long(0));
        if !gps.is_empty() {
            main.insert(0x8825, long(0));
        }
        let even = |n: usize| n + (n & 1);
        let length = |t: &Tags| 6 + t.values().map(|t| 12 + if t.data.len() > 4 { even(t.data.len()) } else { 0 }).sum::<usize>();
        let at_exif = 8 + length(&main);
        let at_gps = at_exif + length(&exif);
        main.insert(0x8769, long(at_exif));
        if !gps.is_empty() {
            main.insert(0x8825, long(at_gps));
        }
        let mut out: Vec<u8> = vec![0x49, 0x49, 42, 0, 8, 0, 0, 0];
        for tags in [&main, &exif, &gps] {
            if tags.is_empty() {
                continue;
            }
            let mut data = out.len() + 6 + tags.len() * 12;
            let mut after = vec![];
            out.extend((tags.len() as u16).to_le_bytes());
            for (tag, t) in tags {
                out.extend(tag.to_le_bytes());
                out.extend(t.kind.to_le_bytes());
                out.extend(t.count.to_le_bytes());
                if t.data.len() <= 4 {
                    let mut v = t.data.clone();
                    v.resize(4, 0);
                    out.extend(v);
                } else {
                    out.extend((data as u32).to_le_bytes());
                    after.extend(&t.data);
                    after.resize(even(after.len()), 0);
                    data += even(t.data.len());
                }
            }
            out.extend([0; 4]);
            out.extend(after);
        }
        (out.len() <= MAX_EXIF).then_some(out)
    }
}
