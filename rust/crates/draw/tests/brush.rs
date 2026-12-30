//! Masks painted with a brush.
use aureliano_colour::Space;
use aureliano_draw::{draw2, Deep, Look2, Painted};
use serde_json::{json, Value};

fn stroke(size: f64, soft: f64, erase: bool, path: &[f64]) -> Value {
    json!({ "size": size, "soft": soft, "erase": erase, "path": path })
}

#[test]
fn strokes_add_up_and_can_be_taken_away() {
    let at = |p: &Painted, x: f64, y: f64| p.px[(y * p.h as f64) as usize * p.w + (x * p.w as f64) as usize];
    let line = stroke(5.0, 0.0, false, &[20.0, 50.0, 80.0, 50.0]);
    let p = Painted::read(&json!([line]), 300, 150).unwrap();
    assert_eq!((p.w, p.h), (1024, 512));
    // 5% of the longer side is 10% of the height.
    assert_eq!([at(&p, 0.5, 0.5), at(&p, 0.5, 0.41), at(&p, 0.5, 0.39), at(&p, 0.1, 0.5)], [255, 255, 0, 0]);
    let hole = Painted::read(&json!([line, stroke(3.0, 0.0, true, &[50.0, 50.0])]), 300, 150).unwrap();
    assert_eq!([at(&hole, 0.5, 0.5), at(&hole, 0.4, 0.5)], [0, 255]);
    // Order matters: what is painted after the hole stays.
    let again = Painted::read(&json!([stroke(3.0, 0.0, true, &[50.0, 50.0]), line]), 300, 150).unwrap();
    assert_eq!(at(&again, 0.5, 0.5), 255);
    // A stroke over itself is no stronger, a second one is.
    let soft = |n: usize| {
        let there = stroke(10.0, 100.0, false, &[20.0, 50.0, 80.0, 50.0, 20.0, 50.0]);
        at(&Painted::read(&json!(vec![there; n]), 300, 150).unwrap(), 0.5, 0.4)
    };
    assert!((110..145).contains(&soft(1)) && soft(2) > 180, "{} {}", soft(1), soft(2));
}

#[test]
fn a_brush_changes_only_what_it_covers() {
    let (w, h) = (80, 60);
    let photo = Deep::new(w, h, Space::Srgb, vec![[20000, 20000, 20000, 65535]; w * h]);
    let draw = |invert: bool| {
        let shape = json!({ "type": "brush", "invert": invert, "strokes": [stroke(10.0, 0.0, false, &[25.0, 50.0])] });
        let look = json!({ "masks": [{ "name": "a", "shape": shape, "look": { "exposure": 40 } }] });
        draw2(&photo, &Look2::read(&look, w, h).unwrap(), Space::Srgb)
    };
    let (own, turned) = (draw(false), draw(true));
    let (inside, outside) = (30 * w + 20, 30 * w + 60);
    assert!(own[inside][0] > 24000 && own[outside][0].abs_diff(20000) < 30);
    assert_eq!((own[inside], own[outside]), (turned[outside], turned[inside]));
}

#[test]
fn strange_strokes_do_no_harm() {
    for (w, h) in [(1, 1), (3000, 1), (1, 3000), (40, 30)] {
        for path in [
            vec![0.0, 0.0],
            vec![-10000.0, 5.0, 10000.0, 5.0],
            vec![50.0, 50.0, 50.0, 50.0],
            vec![100.0, 100.0, 0.0, 0.0],
        ] {
            for size in [0.01, 100.0] {
                let list = json!([stroke(size, 0.0, false, &path), stroke(size, 100.0, true, &path)]);
                Painted::read(&list, w, h).unwrap();
            }
        }
    }
    // A file made to keep the computer busy is refused, before it starts.
    let busy: Vec<f64> = (0..4000).map(|i| f64::from(i * 37 % 100)).collect();
    let list = json!(vec![stroke(100.0, 100.0, false, &busy); 30]);
    let mask = json!({ "shape": { "type": "brush", "strokes": list }, "look": {} });
    let error = |n: usize| Look2::read(&json!({ "masks": vec![mask.clone(); n] }), 40, 30).err();
    assert!(error(2).unwrap().contains("too many big strokes"));
    assert!(Painted::read(&json!([]), 40, 30).unwrap().px.iter().all(|v| *v == 0));
    for wrong in [
        json!(null),
        json!([{}]),
        json!([stroke(1.0, 0.0, false, &[])]),
        json!([stroke(1.0, 0.0, false, &[5.0])]),
    ] {
        assert!(Painted::read(&wrong, 40, 30).is_err(), "{wrong}");
    }
}
