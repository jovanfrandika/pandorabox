//! One function for other languages: a question as JSON in, the answer as JSON
//! out. This is the only place in the engine with unsafe code.
mod ask;
#[cfg(feature = "draw")]
mod numbers;
pub use ask::ask;

/// Bytes that the caller owns until aureliano_free.
#[repr(C)]
pub struct Bytes {
    pub ptr: *mut u8,
    pub len: usize,
}

impl Bytes {
    fn from(v: Vec<u8>) -> Bytes {
        let v = v.into_boxed_slice();
        Bytes {
            len: v.len(),
            ptr: Box::into_raw(v).cast(),
        }
    }
}

/// Room for `len` bytes, all zero.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn aureliano_alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}

/// # Safety
/// `ptr` and `len` are exactly what aureliano_alloc or aureliano_ask gave, once.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn aureliano_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)));
    }
}

/// Writes the answer to `out`. Free it with aureliano_free.
///
/// # Safety
/// `ptr` has `len` bytes to read, and `out` is a place for the answer.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn aureliano_ask(ptr: *const u8, len: usize, out: *mut Bytes) {
    let question = if len == 0 { &[] } else { std::slice::from_raw_parts(ptr, len) };
    out.write(Bytes::from(ask(question)));
}
