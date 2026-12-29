//! Damaged manifests: read or refused, never a crash, and what is read is written back the same.
use pandora_core::Manifest;

const HEALED: &str = include_str!("../../../../test/made/healed.yaml");

#[test]
fn damaged_manifests_do_no_harm() {
    const BITS: [&str; 22] = [
        "%", "-", "9", "0", ".", "[", "]", ",", ": ", "\n", "  ", "- ", "=", "1e999", "null", "é", "heal", "clone", "101%", "-400%", "{", "#",
    ];
    let mut seed = 5u64;
    let mut pick = |n: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % n
    };
    // Mostly in the spots, which are what this file is about.
    let (from, to) = (HEALED.find("  heal:").unwrap(), HEALED.find("  look:").unwrap());
    let mut fine = 0;
    for _ in 0..20_000 {
        let mut text: Vec<char> = HEALED.chars().collect();
        let gentle = pick(2) == 0;
        for _ in 0..=pick(2) {
            let at = if pick(4) == 0 { pick(text.len()) } else { from + pick(to - from) };
            // Only another number, half of the time: more of those can still be read.
            if gentle {
                if text[at].is_ascii_digit() {
                    text[at] = char::from(b'0' + pick(10) as u8);
                }
                continue;
            }
            let end = (at + pick(4)).min(text.len());
            text.splice(at..end, BITS[pick(BITS.len())].chars());
        }
        let text: String = text.into_iter().collect();
        match Manifest::read(&text, "a.yaml") {
            Err(e) => assert!(!e.is_empty()),
            Ok(m) => {
                fine += 1;
                for s in &m.heal {
                    assert!((0.1..=15.0).contains(&s.size), "{s:?}");
                    assert!(s.at.iter().chain(&s.from).all(|v| (-400.0..=500.0).contains(v)), "{s:?}");
                }
                let again = Manifest::read(&m.write(), "a.yaml").unwrap();
                assert_eq!(again.heal, m.heal);
                assert_eq!(again.geometry, m.geometry);
                assert_eq!(again.output, m.output);
            }
        }
    }
    assert!(fine > 1000, "{fine} is too few to mean anything");
}
