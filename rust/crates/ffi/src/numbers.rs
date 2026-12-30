//! What a shader needs, as 32-bit floats: see Look::numbers and Surroundings::numbers.
use crate::Bytes;
use aureliano_draw::{surroundings, Look, Photo};

fn bytes(v: &[f32]) -> Bytes {
    Bytes::from(v.iter().flat_map(|v| v.to_ne_bytes()).collect())
}

/// A finished look (JSON, with its masks) for a photo of w x h. Nothing when it is not a look.
///
/// # Safety
/// `ptr` has `len` bytes to read, and `out` is a place for the answer.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn aureliano_look(ptr: *const u8, len: usize, w: usize, h: usize, out: *mut Bytes) {
    let look = serde_json::from_slice(std::slice::from_raw_parts(ptr, len))
        .ok()
        .and_then(|v| Look::read(&v, w.max(1), h.max(1)).ok());
    out.write(bytes(&look.map(|l| l.numbers()).unwrap_or_default()));
}

/// The surroundings maps of a photo: w x h pixels of RGBA. Takes a moment, once per photo.
///
/// # Safety
/// `rgba` has w x h x 4 bytes to read, and `out` is a place for the answer.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn aureliano_maps(rgba: *const u8, w: usize, h: usize, out: *mut Bytes) {
    let maps = match w.checked_mul(h).and_then(|n| n.checked_mul(4)) {
        Some(n) if n > 0 => surroundings(&Photo::new(w, h, std::slice::from_raw_parts(rgba, n).to_vec())).numbers(),
        _ => vec![],
    };
    out.write(bytes(&maps));
}

#[cfg(test)]
#[allow(unsafe_code)]
mod tests {
    use super::*;
    use crate::aureliano_free;

    fn read(f: impl FnOnce(*mut Bytes)) -> Vec<f32> {
        let mut b = Bytes {
            ptr: std::ptr::null_mut(),
            len: 0,
        };
        f(&mut b);
        let v = unsafe { std::slice::from_raw_parts(b.ptr, b.len) }
            .chunks(4)
            .map(|c| f32::from_ne_bytes(c.try_into().unwrap()))
            .collect();
        unsafe { aureliano_free(b.ptr, b.len) };
        v
    }

    #[test]
    fn numbers_are_where_they_should_be() {
        let look = r#"{"contrast":50,"balance":0,"gradeBalance":-20,"satRed":30,"gradeGlobalLum":100,"curves":{"rgb":[[0,0],[1,0.5]]},
            "masks":[{"shape":{"type":"radial","at":[50,50],"size":[20,40],"turn":180,"feather":25,"invert":true},"look":{"sharpen":-10}}]}"#;
        let n = read(|out| unsafe { aureliano_look(look.as_ptr(), look.len(), 200, 100, out) });
        assert_eq!(n.len(), 256 + 4096);
        assert_eq!((n[1], n[21], n[29]), (0.5, -0.2, 0.3));
        assert_eq!(n[22..26], [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(n[61..64], [0.25; 3]);
        assert_eq!(n[64..72], [2.0, 1.0, std::f32::consts::PI, 0.25, 0.5, 0.25, 0.1, 0.2]);
        assert_eq!((n[84], n[88]), (-0.1, 0.0));
        assert_eq!(n[n.len() - 4..], [0.5, 0.5, 0.5, 1.0]);
        assert!(read(|out| unsafe { aureliano_look("{".as_ptr(), 1, 1, 1, out) }).is_empty());
    }

    #[test]
    fn maps_say_how_large_they_are() {
        let px = vec![200u8; 30 * 20 * 4];
        let n = read(|out| unsafe { aureliano_maps(px.as_ptr(), 30, 20, out) });
        assert_eq!(n[..4], [30.0, 20.0, 30.0, 20.0]);
        assert_eq!(n.len(), 8 + 2 * 30 * 20 * 4);
        assert!(read(|out| unsafe { aureliano_maps(px.as_ptr(), 0, 20, out) }).is_empty());
    }
}
