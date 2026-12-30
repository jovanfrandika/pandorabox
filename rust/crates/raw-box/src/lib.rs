//! RAW photos are opened by code that is large, young and partly `unsafe`. Here it runs
//! as WebAssembly that was translated to Rust without `unsafe`: its memory is one Vec,
//! every access to it is checked, and there is nothing in it to call. Whatever a photo
//! makes it do, it can only give a wrong picture, or be stopped.
#![forbid(unsafe_code)]
use aureliano_raw_facts::{Why, MAX_SENSOR};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

#[allow(warnings, clippy::all)]
mod guest {
    include!(concat!(env!("OUT_DIR"), "/guest/lib.rs"));
}

/// Loops, calls, and every 8 bytes that are copied or filled. The largest cameras need 50
/// for a pixel, so this is three times as much.
const FUEL: u64 = MAX_SENSOR * 150;
/// Some steps take much longer than others, so there is a clock too. The largest photos
/// take a tenth of this.
const TIME: Duration = Duration::from_secs(180);
/// 1000 calls inside each other fit in it.
const STACK: usize = 256 << 20;
/// Taken at once, so that it does not have to move while it grows. A system gives what is used.
const AT_FIRST: usize = 1 << 30;
const MAX_EXIF: usize = 64 << 20;

/// What a sensor saw, as the camera was held.
#[derive(Debug, PartialEq)]
pub struct Sensor {
    pub w: usize,
    pub h: usize,
    /// EXIF's number for how to turn it.
    pub how: u8,
    /// A TIFF block.
    pub exif: Option<Vec<u8>>,
    /// 65535 is the brightest the sensor can tell apart.
    pub rgba: Vec<[u16; 4]>,
}

/// wide: the colours of Rec. 2020, or else sRGB. With an error: how to turn it, if known.
pub fn read(bytes: &[u8], wide: bool) -> Result<Sensor, (Why, Option<u8>)> {
    run::<guest::Instance>(bytes, wide, FUEL, TIME)
}

/// A translated module, new for each photo.
trait Module {
    fn new() -> Self;
    fn memory(&mut self) -> &mut Vec<u8>;
    fn fuel(&mut self, n: u64);
    /// It stops when this is no longer 0.
    fn bell(&mut self) -> Arc<AtomicU64>;
    fn room(&mut self, len: u32) -> u32;
    fn open(&mut self, wide: bool) -> u32;
}

macro_rules! module {
    ($of:ident) => {
        impl Module for $of::Instance {
            fn new() -> Self {
                $of::Instance::new()
            }
            fn memory(&mut self) -> &mut Vec<u8> {
                self.memory()
            }
            fn fuel(&mut self, n: u64) {
                self.set_fuel(n)
            }
            fn bell(&mut self) -> Arc<AtomicU64> {
                self.set_epoch_deadline(1);
                self.epoch()
            }
            fn room(&mut self, len: u32) -> u32 {
                self.room(len as i32) as u32
            }
            fn open(&mut self, wide: bool) -> u32 {
                self.open(wide.into()) as u32
            }
        }
    };
}
module!(guest);

/// In a thread of its own: it has the stack it needs, and what stops it ends there.
fn run<M: Module>(bytes: &[u8], wide: bool, fuel: u64, time: Duration) -> Result<Sensor, (Why, Option<u8>)> {
    std::thread::scope(|s| {
        // This end closes when the thread is done, whatever the reason.
        let (tell, told) = mpsc::channel();
        let t = std::thread::Builder::new().stack_size(STACK).spawn_scoped(s, move || {
            let mut m = M::new();
            let _open = tell.send(m.bell()).map(|()| tell);
            inside(&mut m, bytes, wide, fuel)
        });
        if let Ok(bell) = told.recv() {
            if matches!(told.recv_timeout(time), Err(mpsc::RecvTimeoutError::Timeout)) {
                bell.store(1, Ordering::Relaxed);
            }
        }
        t.ok().and_then(|t| t.join().ok()).unwrap_or(Err((Why::Stopped, None)))
    })
}

fn inside<M: Module>(m: &mut M, bytes: &[u8], wide: bool, fuel: u64) -> Result<Sensor, (Why, Option<u8>)> {
    let _ = m.memory().try_reserve_exact(AT_FIRST);
    m.fuel(fuel);
    let len = u32::try_from(bytes.len()).map_err(|_| (Why::TooLarge, None))?;
    let at = m.room(len) as usize;
    let room = m.memory().get_mut(at..).and_then(|b| b.get_mut(..bytes.len()));
    room.ok_or((Why::Stopped, None))?.copy_from_slice(bytes);
    let at = m.open(wide);
    answer(m.memory(), at).unwrap_or(Err((Why::Stopped, None)))
}

/// Nothing it says is believed: None if it cannot be so.
fn answer(memory: &[u8], at: u32) -> Option<Result<Sensor, (Why, Option<u8>)>> {
    let part = |at: u32, len: usize| memory.get(at as usize..)?.get(..len);
    let mut a = [0u32; 8];
    for (to, b) in a.iter_mut().zip(part(at, 32)?.chunks_exact(4)) {
        *to = u32::from_le_bytes(b.try_into().ok()?);
    }
    let [error, w, h, how, exif, exif_len, rgb, rgb_len] = a;
    let how = u8::try_from(how).ok().filter(|h| *h <= 8)?;
    if error != 0 {
        let why = [Why::Format, Why::Camera, Why::TooLarge, Why::Damaged]
            .into_iter()
            .find(|w| *w as u32 == error)?;
        return Some(Err((why, (how != 0).then_some(how))));
    }
    let pixels = u64::from(w) * u64::from(h);
    if pixels == 0 || pixels > MAX_SENSOR || u64::from(rgb_len) != pixels * 6 || exif_len as usize > MAX_EXIF {
        return None;
    }
    let two = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]);
    let rgba = part(rgb, rgb_len as usize)?
        .chunks_exact(6)
        .map(|p| [two(p), two(&p[2..]), two(&p[4..]), 65535]);
    let exif = if exif_len == 0 { None } else { Some(part(exif, exif_len as usize)?.to_vec()) };
    Some(Ok(Sensor {
        w: w as usize,
        h: h as usize,
        how,
        exif,
        rgba: rgba.collect(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_as_without_a_sandbox() {
        let file = include_bytes!("../../cli/tests/app/raw.dng");
        for wide in [false, true] {
            let (a, b) = (read(file, wide).unwrap(), aureliano_raw::read(file.to_vec(), wide).unwrap());
            assert_eq!((a.w, a.h, a.how, a.exif), (b.w, b.h, b.how, b.exif));
            assert!(a.rgba.iter().flat_map(|p| &p[..3]).eq(&b.rgb));
        }
    }

    #[test]
    fn what_is_not_a_photo() {
        for bad in [&b""[..], b"II*\0", b"FUJIFILM", &[7; 5000]] {
            assert_eq!(read(bad, true).unwrap_err(), aureliano_raw::read(bad.to_vec(), true).unwrap_err());
        }
    }

    #[cfg(feature = "broken")]
    mod broken {
        use super::super::*;
        #[allow(warnings, clippy::all)]
        mod module {
            include!(concat!(env!("OUT_DIR"), "/broken/lib.rs"));
        }
        module!(module);

        const LITTLE: u64 = 1_000_000_000;
        const LONG: Duration = Duration::from_secs(60);

        /// Why it was stopped, if it was, and how much memory it had then.
        fn trap(what: &[u8]) -> (Option<module::Wasm2RsTrap>, usize) {
            std::thread::scope(|s| {
                let t = std::thread::Builder::new().stack_size(STACK).spawn_scoped(s, || {
                    let mut m = module::Instance::new();
                    m.set_fuel(LITTLE);
                    let at = m.room(1) as usize;
                    m.memory()[at] = what[0];
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Module::open(&mut m, true)));
                    (r.err().map(|e| *e.downcast::<module::Wasm2RsTrap>().unwrap()), m.memory().len())
                });
                t.unwrap().join().unwrap()
            })
        }

        #[test]
        fn a_broken_decoder_is_stopped() {
            use module::Wasm2RsTrap::*;
            for (what, why) in [
                (b"w", OutOfBoundsMemoryAccess),
                (b"r", OutOfBoundsMemoryAccess),
                (b"l", OutOfFuel),
                (b"b", OutOfFuel),
                (b"f", OutOfFuel),
                (b"m", Unreachable),
                (b"d", CallStackExhausted),
                (b"c", OutOfBoundsTableAccess),
            ] {
                let (got, memory) = trap(what);
                assert_eq!(got, Some(why), "{}", what[0] as char);
                assert!(memory <= 3 << 30 && (what != b"m" || memory > 2 << 30), "{memory}");
                assert_eq!(run::<module::Instance>(what, true, LITTLE, LONG), Err((Why::Stopped, None)));
            }
        }

        #[test]
        fn the_clock_stops_it_too() {
            for what in [b"l", b"b", b"j"] {
                let start = std::time::Instant::now();
                assert_eq!(
                    run::<module::Instance>(what, true, u64::MAX, Duration::from_millis(300)),
                    Err((Why::Stopped, None))
                );
                let took = start.elapsed();
                assert!(took >= Duration::from_millis(300) && took < Duration::from_secs(20), "{took:?}");
            }
        }

        /// How long the worst can take: cargo test ... -- --ignored --nocapture
        #[test]
        #[ignore = "minutes"]
        fn the_longest() {
            for what in [b"l", b"b", b"f", b"g", b"j"] {
                let start = std::time::Instant::now();
                assert_eq!(run::<module::Instance>(what, true, FUEL, TIME), Err((Why::Stopped, None)));
                println!("{}: {:?}", what[0] as char, start.elapsed());
            }
        }

        #[test]
        fn its_lies_are_not_believed() {
            for what in [b"o", b"a", b"p", b"e", b"s", b"n", b"x", b"h"] {
                assert_eq!(trap(what).0, None, "{}", what[0] as char);
                assert_eq!(
                    run::<module::Instance>(what, true, LITTLE, LONG),
                    Err((Why::Stopped, None)),
                    "{}",
                    what[0] as char
                );
            }
        }

        #[test]
        fn nothing_is_left_for_the_next_photo() {
            for _ in 0..3 {
                let s = run::<module::Instance>(b"-", true, LITTLE, LONG).unwrap();
                assert_eq!((s.w, s.h, s.how, s.exif, s.rgba), (1, 1, 1, None, vec![[1, 2, 3, 65535]]));
            }
        }
    }
}
