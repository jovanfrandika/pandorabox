//! Damaged manifests: read or refused, never a crash, and what is read is written back the same.
use aureliano_core::Manifest;

const HEALED: &str = include_str!("../../../../test/made/healed.yaml");
const PAINTED: &str = include_str!("../../../../test/made/painted.yaml");

/// With jobs that do not just follow each other.
fn blended() -> String {
    let (head, rest) = HEALED.split_at(HEALED.find("  heal:").unwrap());
    let end = &rest[rest.find("  output:").unwrap()..];
    let jobs = r#"  jobs:
    - name: "bright"
      look:
        exposure: 30
    - name: "dark"
      from: null
      look:
        exposure: -40
    - name: "both"
      from: "bright"
      blend:
        with: "dark"
        amount: 80
        mask:
          radial:
            at: [50%, 10%]
            size: [80%, 45%]
            turn: 5
            feather: 60
          invert: true
    - name: "again"
      blend:
        with: null
        amount: 25
"#;
    format!("{head}{jobs}{end}")
}

#[test]
fn a_blend_is_written_as_it_was_read() {
    let text = blended();
    let m = Manifest::read(&text, "a.yaml").unwrap();
    assert_eq!(
        (0..4).map(|n| m.inputs(n)).collect::<Vec<_>>(),
        [(None, None), (None, None), (Some(0), Some(Some(1))), (Some(2), Some(None))]
    );
    let jobs = |t: &str| t[t.find("    - name").unwrap()..t.find("  output:").unwrap()].to_string();
    assert_eq!(jobs(&m.write()), jobs(&text));
    let again = Manifest::read(&Manifest::write_json(&m.json()).unwrap(), "a.yaml").unwrap();
    assert!(again.same_look(&m));
    assert_eq!(again.jobs, m.jobs);
    for (from, to, says) in [
        ("from: \"bright\"", "from: \"again\"", "no job \"again\" before this one"),
        ("with: \"dark\"", "with: \"both\"", "no job \"both\" before this one"),
        ("with: \"dark\"", "with: \"bright\"", "No other job uses \"dark\""),
        ("amount: 80", "amount: 101", "0 to 100"),
        ("amount: 80", "amount: 8.5", "whole number"),
        ("        with: \"dark\"\n", "", "needs \"with\""),
        (
            "      blend:\n        with: null",
            "      look: {}\n      blend:\n        with: null",
            "no look, masks or geometry",
        ),
        ("          radial:", "          brush: []\n          radial:", "brush"),
    ] {
        let e = Manifest::read(&text.replacen(from, to, 1), "a.yaml").unwrap_err();
        assert!(e.iter().any(|e| e.message.contains(says)), "{to}: {e:?}");
    }
}

#[test]
fn damaged_manifests_do_no_harm() {
    damage(HEALED, "  heal:", "  look:");
    damage(PAINTED, "  masks:", "  output:");
    damage(&blended(), "  jobs:", "  output:");
}

fn damage(whole: &str, from: &str, to: &str) {
    const BITS: [&str; 22] = [
        "%", "-", "9", "0", ".", "[", "]", ",", ": ", "\n", "  ", "- ", "=", "1e999", "null", "é", "heal", "clone", "101%", "-400%", "{", "#",
    ];
    let mut seed = 5u64;
    let mut pick = |n: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % n
    };
    // Mostly in the part between these two.
    let from = whole.find(from).unwrap();
    let to = from + whole[from..].find(to).unwrap();
    let mut fine = 0;
    for _ in 0..10_000 {
        let mut text: Vec<char> = whole.chars().collect();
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
                assert_eq!(again.jobs.len(), m.jobs.len());
                assert!(again.same_look(&m), "{text}");
                assert_eq!(again.geometry, m.geometry);
                assert_eq!(again.output, m.output);
            }
        }
    }
    assert!(fine > 500, "{fine} is too few to mean anything");
}
