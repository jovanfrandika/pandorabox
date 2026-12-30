//! Turning, cropping, straightening and making smaller.
use aureliano_colour::Space;
use aureliano_draw::{draw_framed, Deep, Frame, Look2};
use serde_json::{json, Value};

type Px = [u16; 4];

fn run(w: usize, h: usize, look: Value, geometry: Value, px: impl Fn(usize, usize) -> [u16; 3]) -> (usize, usize, Vec<Px>) {
    let own = (0..w * h).map(|i| {
        let [r, g, b] = px(i % w, i / w);
        [r, g, b, 65535]
    });
    let photo = Deep::new(w, h, Space::Srgb, own.collect());
    let frame = Frame::read(&geometry, w, h);
    let out = draw_framed(&photo, &Look2::read(&look, w, h).unwrap(), &frame, Space::Srgb);
    assert_eq!(out.len(), frame.out.0 * frame.out.1);
    (frame.out.0, frame.out.1, out)
}
/// Every place has a grey of its own.
fn own(x: usize, y: usize) -> [u16; 3] {
    [(6000 + y * 5000 + x * 700) as u16; 3]
}
/// Which place of the photo each pixel came from.
fn places(px: &[Px]) -> Vec<(usize, usize)> {
    px.iter().map(|p| p[0] as usize - 6000 + 350).map(|v| ((v % 5000) / 700, v / 5000)).collect()
}

#[test]
fn turns_flips_and_crops_move_pixels_and_change_none() {
    let to = |g: Value| {
        let (w, h, px) = run(4, 3, json!({}), g, own);
        (w, h, places(&px))
    };
    assert_eq!(to(json!({})).2[..5], [(0, 0), (1, 0), (2, 0), (3, 0), (0, 1)]);
    // Clockwise: the bottom left corner goes to the top left.
    assert_eq!(
        to(json!({ "turn": 90 })),
        (
            3,
            4,
            vec![(0, 2), (0, 1), (0, 0), (1, 2), (1, 1), (1, 0), (2, 2), (2, 1), (2, 0), (3, 2), (3, 1), (3, 0)]
        )
    );
    assert_eq!(to(json!({ "turn": 180 })).2[..4], [(3, 2), (2, 2), (1, 2), (0, 2)]);
    assert_eq!(to(json!({ "turn": 270 })).2[..3], [(3, 0), (3, 1), (3, 2)]);
    assert_eq!(to(json!({ "flipHorizontal": true })).2[..4], [(3, 0), (2, 0), (1, 0), (0, 0)]);
    assert_eq!(to(json!({ "flipVertical": true })).2[..4], [(0, 2), (1, 2), (2, 2), (3, 2)]);
    // First turned, then flipped.
    assert_eq!(to(json!({ "turn": 90, "flipHorizontal": true })).2[..3], [(0, 0), (0, 1), (0, 2)]);
    assert_eq!(to(json!({ "crop": [25, 33.3333, 75, 100] })), (2, 2, vec![(1, 1), (2, 1), (1, 2), (2, 2)]));
    assert_eq!(to(json!({ "turn": 90, "crop": [0, 0, 33.3333, 25] })), (1, 1, vec![(0, 2)]));
    for (w, h) in [(1, 1), (1, 5), (5, 1)] {
        for turn in [0, 90, 180, 270] {
            let g = json!({ "turn": turn, "straighten": if w == h { 10 } else { 0 }, "longSide": 3 });
            run(w, h, json!({ "clarity": 40 }), g, own);
        }
    }
}

#[test]
fn a_straightened_photo_has_no_empty_edges_unless_asked() {
    let white = |_: usize, _: usize| [60000; 3];
    for g in [
        json!({ "straighten": 12 }),
        json!({ "perspectiveVertical": 60, "perspectiveHorizontal": -30, "straighten": -7, "turn": 90 }),
    ] {
        let (w, h, px) = run(120, 80, json!({}), g.clone(), white);
        assert!(w < 120 && h < 120 && w > 30 && h > 30, "{w} {h}");
        assert!(px.iter().all(|p| p[3] == 65535 && p[0].abs_diff(60000) < 40), "{g}");
        if g["turn"].is_null() {
            let (.., px) = run(120, 80, json!({}), json!({ "straighten": 12, "emptyEdges": true }), white);
            assert_eq!(px[0], [0; 4], "the corner is empty");
        }
        let mut open = g.clone();
        open["emptyEdges"] = true.into();
        let (w, h, px) = run(120, 80, json!({}), open, white);
        assert_eq!(w * h, 120 * 80);
        assert!(px.contains(&[0; 4]));
        assert_eq!(px[h / 2 * w + w / 2][3], 65535);
    }
}

#[test]
fn straightening_turns_clockwise_around_the_middle() {
    // A line that rises to the right by 10 degrees gets level.
    let line = |x: usize, y: usize| {
        let d = (y as f64 - 100.0) + (x as f64 - 100.0) * 10f64.to_radians().tan();
        [if d.abs() < 3.0 { 65535 } else { 0 }; 3]
    };
    let (w, h, px) = run(201, 201, json!({}), json!({ "straighten": 10 }), line);
    let bright = |x: usize| (0..h).filter(|y| px[y * w + x][0] > 40000).sum::<usize>() as f64 / (0..h).filter(|y| px[y * w + x][0] > 40000).count() as f64;
    assert!((bright(5) - bright(w - 6)).abs() < 1.0, "{} {}", bright(5), bright(w - 6));
}

#[test]
fn smaller_is_even_and_keeps_the_light() {
    let (w, h, px) = run(300, 200, json!({}), json!({ "longSide": 100 }), |_, _| [30000; 3]);
    assert_eq!((w, h), (100, 67));
    assert!(px.iter().all(|p| p[0].abs_diff(30000) < 30 && p[3] == 65535));
    // Black and white lines have half the light of white: 0.735 on a screen.
    let (.., px) = run(300, 200, json!({}), json!({ "longSide": 50 }), |x, _| [if x % 2 == 0 { 65535 } else { 0 }; 3]);
    assert!(
        (f64::from(px[33 * 50 / 2 + 25][0]) / 65535.0 - 0.735).abs() < 0.02,
        "{}",
        px[33 * 50 / 2 + 25][0]
    );
    assert_eq!(run(30, 20, json!({}), json!({ "longSide": 100 }), own).0, 30, "never larger");
}

#[test]
fn a_mask_stays_on_its_place_and_the_vignette_on_the_picture() {
    let half = json!({ "masks": [{ "shape": { "type": "linear", "from": [49, 50], "to": [51, 50] }, "look": { "exposure": 50 } }] });
    let grey = |_: usize, _: usize| [20000; 3];
    let (w, h, px) = run(100, 60, half, json!({ "flipHorizontal": true }), grey);
    assert!(
        px[h / 2 * w + 5][0] < 21000 && px[h / 2 * w + w - 5][0] > 25000,
        "the left half is on the right now"
    );
    let (w, _, px) = run(100, 60, json!({ "vignette": 80 }), json!({ "crop": [50, 0, 100, 100] }), grey);
    assert!(px[0][0] < 19000 && px[w - 1][0].abs_diff(px[0][0]) < 60, "all corners of the crop are darker");
}
