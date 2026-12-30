//! What a photo could make a decoder do that has a hole in it. The first byte of the
//! "file" says what. It has the same doors as raw-guest.
#![cfg(target_arch = "wasm32")]
#![allow(unsafe_code, static_mut_refs, unconditional_recursion)]
use std::hint::black_box;

static mut FILE: Vec<u8> = Vec::new();
static mut ANSWER: [u32; 8] = [0; 8];
static mut ASKED: u32 = 0;
static PIXEL: [u16; 3] = [1, 2, 3];

#[no_mangle]
pub extern "C" fn room(len: usize) -> *mut u8 {
    unsafe {
        FILE = vec![0; len];
        FILE.as_mut_ptr()
    }
}

fn deeper(n: u64) -> u64 {
    black_box(deeper(black_box(n + 1))) + 1
}

#[no_mangle]
pub extern "C" fn open(_wide: u32) -> *const u32 {
    unsafe {
        ASKED += 1;
        let honest = [0, 1, 1, 1, 0, 0, PIXEL.as_ptr() as u32, 6];
        ANSWER = honest;
        match FILE[0] {
            b'w' => (black_box(0xffff_fff0u32) as *mut u32).write_volatile(1),
            b'r' => ANSWER[1] = (black_box(0xffff_fff0u32) as *const u32).read_volatile(),
            b'l' => loop {
                (&raw mut ASKED).write_volatile(ASKED.wrapping_add(1));
            },
            b'm' => loop {
                std::mem::forget(black_box(vec![1u8; 64 << 20]));
            },
            // Little to count, much to do: half of its memory, moved again and again.
            b'b' => {
                let mut v = vec![1u8; 1 << 30];
                loop {
                    black_box(&mut v).copy_within(1.., 0);
                }
            }
            b'f' => {
                let mut v = vec![1u8; 1 << 30];
                loop {
                    black_box(&mut v).fill(2);
                }
            }
            // More memory, in the smallest steps there are.
            b'g' => loop {
                black_box(core::arch::wasm32::memory_grow(0, 1));
            },
            // Every step waits for memory that is far from the last.
            b'j' => {
                let v = vec![1u8; 1 << 30];
                let mut at = 1usize;
                loop {
                    at = at.wrapping_mul(1_664_525).wrapping_add(1_013_904_223 + usize::from(v[at % v.len()]));
                    black_box(at);
                }
            }
            b'd' => ANSWER[1] = deeper(0) as u32,
            b'c' => {
                let f: extern "C" fn(u64, u64) -> u64 = std::mem::transmute(black_box(0x7fff_0000usize));
                ANSWER[1] = f(1, 2) as u32;
            }
            // Everything it has, its own stack too.
            b'o' => std::ptr::write_bytes(black_box(16) as *mut u8, 0xff, core::arch::wasm32::memory_size(0) * 65536 - 16),
            b'a' => return 0xffff_fff0 as *const u32,
            b'p' => ANSWER[6] = 0xffff_fff0,
            b'e' => (ANSWER[4], ANSWER[5]) = (0xffff_fff0, 0xffff_ffff),
            b's' => (ANSWER[1], ANSWER[2]) = (0xffff_ffff, 0xffff_ffff),
            b'n' => (ANSWER[1], ANSWER[7]) = (0, 0),
            b'x' => ANSWER[0] = 77,
            b'h' => ANSWER[3] = 200,
            _ => ANSWER[3] = ASKED,
        }
        ANSWER.as_ptr()
    }
}
