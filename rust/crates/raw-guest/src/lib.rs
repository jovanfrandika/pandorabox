//! What the host may ask: room for a file, and to read it. One file per instance.
#![cfg(target_arch = "wasm32")]
#![allow(unsafe_code, static_mut_refs)]
use aureliano_raw::read;

static mut FILE: Vec<u8> = Vec::new();
static mut REST: (Vec<u8>, Vec<u16>) = (Vec::new(), Vec::new());
/// error, wide, high, how to turn it, and where the EXIF and the numbers are, with their bytes.
static mut ANSWER: [u32; 8] = [0; 8];

/// Where the host puts `len` bytes.
#[no_mangle]
pub extern "C" fn room(len: usize) -> *mut u8 {
    unsafe {
        FILE = vec![0; len];
        FILE.as_mut_ptr()
    }
}

#[no_mangle]
pub extern "C" fn open(wide: u32) -> *const u32 {
    unsafe {
        ANSWER = match read(std::mem::take(&mut FILE), wide != 0) {
            Err((why, how)) => [why as u32, 0, 0, how.unwrap_or(0).into(), 0, 0, 0, 0],
            Ok(s) => {
                REST = (s.exif.unwrap_or_default(), s.rgb);
                let (x, p) = &REST;
                let places = [x.as_ptr() as u32, x.len() as u32, p.as_ptr() as u32, p.len() as u32 * 2];
                [0, s.w as u32, s.h as u32, s.how.into(), places[0], places[1], places[2], places[3]]
            }
        };
        ANSWER.as_ptr()
    }
}
