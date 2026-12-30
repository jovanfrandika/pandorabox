//! Finds the JPEG a camera stores inside a RAW file, without understanding the
//! rest of it: preview.js of the app.

/// One JPEG at `at`: where it ends and its pixels. None: not an ordinary one, given up there.
fn read_jpeg(b: &[u8], at: usize) -> (usize, usize) {
    let (mut p, mut pixels) = (at + 2, 0);
    while let Some(&[ff, m]) = b.get(p..p + 2).and_then(|x| x.first_chunk()) {
        match (ff, m) {
            (0xff, 0xff) => p += 1, // padding
            (0xff, 0xd9) => return (p + 2, pixels),
            (0xff, _) => {
                let Some(&[hi, lo]) = b.get(p + 2..p + 4).and_then(|x| x.first_chunk()) else {
                    return (p, 0);
                };
                let size = usize::from(u16::from_be_bytes([hi, lo]));
                let Some(part) = b.get(p + 4..p + 2 + size) else { return (p, 0) };
                if (0xc0..=0xcf).contains(&m) && ![0xc4, 0xc8, 0xcc].contains(&m) {
                    // Lossless JPEG (0xc3) is what a sensor saw, not a picture.
                    let (1..=0xc2, Some(&[8, a, b, c, d])) = (m, part.first_chunk()) else {
                        return (p, 0);
                    };
                    pixels = usize::from(u16::from_be_bytes([a, b])) * usize::from(u16::from_be_bytes([c, d]));
                }
                p += 2 + size;
                if m == 0xda {
                    // Up to the next marker that is not part of the picture.
                    loop {
                        match b.get(p..).and_then(|x| x.iter().position(|v| *v == 0xff)) {
                            Some(n) => p += n,
                            None => return (b.len(), 0),
                        }
                        match b.get(p + 1) {
                            Some(0 | 0xd0..=0xd7) => p += 2,
                            Some(_) => break,
                            None => return (b.len(), 0),
                        }
                    }
                }
            }
            _ => return (p, 0),
        }
    }
    (p.min(b.len()), 0)
}

/// The largest one.
pub(crate) fn find(b: &[u8]) -> Option<&[u8]> {
    let mut best: Option<(usize, &[u8])> = None;
    // A crafted file can hold millions of false starts that each lead through the
    // rest of it. Real ones have a few.
    let (mut left, mut tries, mut at) = (b.len().saturating_mul(10), 10_000, 0);
    while left > 0 && tries > 0 {
        at += b.get(at..)?.windows(3).position(|w| w == [0xff, 0xd8, 0xff]).unwrap_or(b.len());
        if at >= b.len() {
            break;
        }
        let (end, pixels) = read_jpeg(b, at);
        left = left.saturating_sub(end - at);
        tries -= 1;
        if pixels > best.map_or(0, |b| b.0) {
            best = Some((pixels, &b[at..end]));
        }
        at = if pixels > 0 { end } else { at + 1 };
    }
    best.map(|b| b.1)
}
