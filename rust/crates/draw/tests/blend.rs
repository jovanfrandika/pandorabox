//! Two pictures into one: what the numbers have to be.
use aureliano_colour::{decode, encode, Space};
use aureliano_draw::{blend, Deep};
use serde_json::{json, Value};

fn plain(w: usize, h: usize, px: [u16; 4]) -> Deep {
    Deep::new(w, h, Space::Wide, vec![px; w * h])
}
fn run(a: [u16; 4], b: [u16; 4], amount: f32, mask: &Value) -> Vec<[u16; 4]> {
    blend(&plain(40, 20, a), &plain(40, 20, b), amount, mask).unwrap()
}
const TOP: [u16; 4] = [65535, 20000, 0, 65535];
const BASE: [u16; 4] = [0, 20000, 65535, 65535];

#[test]
fn light_is_mixed_not_the_numbers() {
    let half = (encode(0.5) * 65535.0 + 0.5) as u16;
    for px in run(BASE, TOP, 0.5, &Value::Null) {
        assert_eq!(px, [half, 20000, half, 65535]);
    }
    assert!(run(BASE, TOP, 0.0, &Value::Null).iter().all(|p| *p == BASE));
    assert!(run(BASE, TOP, 1.0, &Value::Null).iter().all(|p| *p == TOP));
}

#[test]
fn it_stays_between_the_two() {
    let px = |seed: usize| -> Vec<[u16; 4]> {
        (0..800)
            .map(|i| [0, 1, 2, 3].map(|c| if c == 3 { 65535 } else { (i * 7919 * (c + seed) % 65536) as u16 }))
            .collect()
    };
    let (a, b) = (px(1), px(5));
    let of = |p: &Vec<[u16; 4]>| Deep::new(40, 20, Space::Wide, p.clone());
    for (i, p) in blend(&of(&a), &of(&b), 0.3, &Value::Null).unwrap().iter().enumerate() {
        for c in 0..3 {
            assert!((a[i][c].min(b[i][c])..=a[i][c].max(b[i][c])).contains(&p[c]));
        }
    }
    assert_eq!(blend(&of(&a), &of(&a), 0.3, &Value::Null).unwrap(), a);
}

#[test]
fn a_mask_says_where() {
    let mask = |invert: bool| json!({ "type": "linear", "from": [0, 50], "to": [100, 50], "invert": invert });
    let (px, other) = (run(BASE, TOP, 1.0, &mask(false)), run(BASE, TOP, 1.0, &mask(true)));
    let row: Vec<u16> = px[..40].iter().map(|p| p[0]).collect();
    assert!(row[0] > 65000 && row[39] < 3000 && row.windows(2).all(|w| w[0] >= w[1]), "{row:?}");
    assert_eq!(px[..40], px[760..]);
    for (a, b) in px.iter().zip(&other) {
        let sum = decode(f32::from(a[0]) / 65535.0) + decode(f32::from(b[0]) / 65535.0);
        assert!((sum - 1.0).abs() < 0.0002, "{sum}");
    }
    let round = json!({ "type": "radial", "at": [50, 50], "size": [20, 20], "turn": 0, "feather": 0, "invert": false });
    let px = run(BASE, TOP, 1.0, &round);
    assert_eq!((px[0], px[10 * 40 + 20]), (BASE, TOP));
}

/// Where a picture was turned there is nothing in its corners, and that has no colour.
#[test]
fn nothing_has_no_colour() {
    let px = run([65535, 65535, 65535, 65535], [0, 0, 0, 0], 0.5, &Value::Null);
    assert_eq!(px[0], [65535, 65535, 65535, 32768]);
    assert_eq!(run([0; 4], [0, 0, 9, 0], 0.5, &Value::Null)[0][3], 0);
}

#[test]
fn what_does_not_fit_is_refused() {
    let a = plain(4, 3, BASE);
    let says = |b: &Deep, mask: &Value| blend(&a, b, 0.5, mask).unwrap_err();
    assert!(says(&plain(3, 4, TOP), &Value::Null).contains("4 x 3 and 3 x 4"));
    assert!(says(&Deep::new(4, 3, Space::Srgb, vec![TOP; 12]), &Value::Null).contains("finished"));
    assert!(says(&plain(4, 3, TOP), &json!({ "type": "brush" })).contains("linear or radial"));
}
