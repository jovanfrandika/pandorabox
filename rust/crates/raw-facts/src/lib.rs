//! What the inside and the outside of the RAW sandbox agree on.

/// The largest cameras have 150 million pixels. More than MAX_PIXELS is made smaller.
pub const MAX_SENSOR: u64 = 160_000_000;

/// Why there is no picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Why {
    /// Not a RAW photo that is known.
    Format = 1,
    /// Its camera, or the way it packs its numbers, is not known.
    Camera = 2,
    TooLarge = 3,
    Damaged = 4,
    /// The sandbox stopped it.
    Stopped = 5,
}

/// Reads numbers in either byte order, never outside of what it was given.
pub struct Reader<'a> {
    pub b: &'a [u8],
    pub little: bool,
}
impl<'a> Reader<'a> {
    /// Of a TIFF block.
    pub fn new(b: &'a [u8]) -> Option<Self> {
        let little = match b.get(..2)? {
            b"II" => true,
            b"MM" => false,
            _ => return None,
        };
        Some(Reader { b, little })
    }
    /// Where a tag of the directory at `at` has its data, or the number it holds when
    /// that is a place, and how many bytes.
    pub fn find(&self, at: usize, tag: u16) -> Option<(usize, usize)> {
        for i in 0..usize::from(self.u16(at)?).min(512) {
            let e = at.checked_add(2 + i * 12)?;
            if self.u16(e)? == tag {
                let one = match self.u16(e + 2)? {
                    1 | 2 | 6 | 7 => 1,
                    3 | 8 => 2,
                    5 | 10 | 12 => 8,
                    _ => 4,
                };
                let size = self.u32(e + 4)?.checked_mul(one)?;
                return Some((self.u32(e + 8)?, size));
            }
        }
        None
    }
    pub fn u16(&self, at: usize) -> Option<u16> {
        let b: [u8; 2] = self.b.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.little { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
    }
    pub fn u32(&self, at: usize) -> Option<usize> {
        let b: [u8; 4] = self.b.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) } as usize)
    }
}
