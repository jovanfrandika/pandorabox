//! Spots taken out, and the faults of a lens.
use aureliano_colour::Space;
use aureliano_draw::{draw_framed, heal, Deep, Frame, Look2};
use serde_json::{json, Value};

type Px = [u16; 4];
const W: usize = 200;
const H: usize = 120;

fn slope(x: usize, y: usize) -> f64 {
    20000.0 + 100.0 * x as f64 + 60.0 * y as f64
}
/// A slope with a dark spot at (60, 50).
fn photo() -> Vec<Px> {
    let one = |i: usize| {
        let (x, y) = (i % W, i / W);
        let there = (x as f64 + 0.5 - 60.0).hypot(y as f64 + 0.5 - 50.0) < 6.0;
        let v = if there { 3000 } else { slope(x, y) as u16 };
        [v, v, v / 2, 65535]
    };
    (0..W * H).map(one).collect()
}
fn spot(method: &str) -> Value {
    json!({ "at": [30, 41.666_666_666_666_67], "size": 4.5, "from": [60, 50], "method": method })
}

#[test]
fn a_healed_spot_is_gone_and_the_rest_is_untouched() {
    let (before, mut px) = (photo(), photo());
    heal(&mut px, W, H, &json!([spot("heal")]));
    for (i, p) in px.iter().enumerate() {
        let (x, y) = (i % W, i / W);
        // The source is 120 pixels of slope brighter: the correction takes that out.
        assert!((f64::from(p[0]) - slope(x, y)).abs() < 60.0, "{x} {y}: {}", p[0]);
        assert_eq!(p[3], 65535);
        if (x as f64 + 0.5 - 60.0).hypot(y as f64 + 0.5 - 50.0) >= 9.0 {
            assert_eq!(*p, before[i], "{x} {y}");
        }
    }
    let mut copy = photo();
    heal(&mut copy, W, H, &json!([spot("clone")]));
    assert_eq!(copy[50 * W + 60], before[60 * W + 120], "a clone is the other place");
}

#[test]
fn spots_go_in_order_and_strange_ones_do_no_harm() {
    let other = json!({ "at": [80, 80], "size": 3, "from": [30, 41.666_666_666_666_67], "method": "clone" });
    let run = |list: Value| {
        let mut px = photo();
        heal(&mut px, W, H, &list);
        px[96 * W + 160][0]
    };
    assert!(run(json!([other, spot("heal")])) < 4000, "copied while it was still there");
    assert!(run(json!([spot("heal"), other])) > 20000, "copied after it was healed");

    let edge = |at: Value, from: Value, size: f64| json!({ "at": at, "size": size, "from": from });
    for (w, h) in [(1, 1), (1, 40), (40, 1), (W, H)] {
        let mut px: Vec<Px> = photo()[..w * h].to_vec();
        for (at, from) in [([0, 0], [100, 100]), ([100, 100], [-400, 500]), ([500, 500], [0, 0]), ([-400, 50], [50, 50])] {
            for size in [0.1, 2.0, 15.0] {
                heal(&mut px, w, h, &json!([edge(json!(at), json!(from), size)]));
            }
        }
    }
    let mut px = photo();
    heal(&mut px, W, H, &Value::Null);
    heal(&mut px, W, H, &json!([{ "at": [1] }, 5]));
    assert_eq!(px, photo());
}

fn draw(px: Vec<Px>, look: Value, geometry: Value) -> (Frame, Vec<Px>) {
    let frame = Frame::read(&geometry, W, H);
    let out = draw_framed(&Deep::new(W, H, Space::Srgb, px), &Look2::read(&look, W, H).unwrap(), &frame, Space::Srgb);
    (frame, out)
}

#[test]
fn distortion_moves_the_corners_and_not_the_middle() {
    let dot = |x: usize, y: usize| {
        let one = |i: usize| {
            if (i % W).abs_diff(x) < 2 && (i / W).abs_diff(y) < 2 {
                [65535; 4]
            } else {
                [0, 0, 0, 65535]
            }
        };
        (0..W * H).map(one).collect::<Vec<Px>>()
    };
    let find = |by: f64, x, y| {
        let (f, px) = draw(dot(x, y), json!({}), json!({ "lensDistortion": by, "emptyEdges": true }));
        assert_eq!((f.w, f.h), (W, H));
        let (mut n, mut sx, mut sy) = (0.0, 0.0, 0.0);
        for (i, p) in px.iter().enumerate().filter(|(_, p)| p[0] > 20000) {
            (n, sx, sy) = (n + 1.0, sx + (i % W) as f64, sy + (i / W) as f64);
            assert_eq!(p[3], 65535);
        }
        (sx / n, sy / n)
    };
    for by in [-80.0, 80.0] {
        let (x, y) = find(by, 100, 60);
        assert!((x - 100.0).abs() < 1.0 && (y - 60.0).abs() < 1.0, "{x} {y}");
    }
    // Above 0 what a wide lens pressed together goes outwards again.
    let (out, inn) = (find(80.0, 160, 96).0, find(-80.0, 160, 96).0);
    assert!(out > 163.0 && inn < 158.0, "{out} {inn}");
    // Without empty corners, unless asked.
    let (f, px) = draw(photo(), json!({}), json!({ "lensDistortion": -80 }));
    assert!(f.w < W && px.iter().all(|p| p[3] == 65535));
}

#[test]
fn dark_corners_get_light_and_no_pixel_moves() {
    let grey = || vec![[20000, 20000, 20000, 65535]; W * H];
    let (f, px) = draw(grey(), json!({}), json!({ "lensDarkCorners": 50 }));
    assert_eq!((f.w, f.h), (W, H));
    assert!(
        px[0][0] > 24000 && px[60 * W + 100][0].abs_diff(20000) < 30,
        "{} {}",
        px[0][0],
        px[60 * W + 100][0]
    );
    // It belongs to the photo: a crop from the middle does not get its own.
    let (f, px) = draw(grey(), json!({}), json!({ "lensDarkCorners": 50, "crop": [40, 40, 60, 60] }));
    assert!(px.len() == f.w * f.h && px[0][0].abs_diff(20000) < 600);
}

#[test]
fn fringes_go_beside_hard_edges_only() {
    // Dark, two purple columns, white; and a purple field far from any edge.
    let px = || -> Vec<Px> {
        let one = |i: usize| match i % W {
            0..=59 => [40000, 20000, 42000, 65535],
            60..=98 => [2000, 2000, 2000, 65535],
            99 | 100 => [40000, 20000, 42000, 65535],
            _ => [62000, 62000, 62000, 65535],
        };
        (0..W * H).map(one).collect()
    };
    let purple = |p: Px| i32::from(p[0].min(p[2])) - i32::from(p[1]);
    for look in [json!({}), json!({ "noise": 1 })] {
        for geometry in [json!({ "lensPurpleFringes": 100 }), json!({ "lensPurpleFringes": 100, "flipVertical": true })] {
            let (_, out) = draw(px(), look.clone(), geometry);
            assert!(purple(out[60 * W + 99]) < 4000, "{:?}", out[60 * W + 99]);
            assert!(purple(out[60 * W + 20]) > 18000, "{:?}", out[60 * W + 20]);
        }
    }
    let (_, out) = draw(px(), json!({}), json!({ "lensGreenFringes": 100 }));
    assert!(purple(out[60 * W + 99]) > 15000, "green leaves purple alone");
    let (_, out) = draw(px(), json!({}), json!({ "lensPurpleFringes": 100, "straighten": 0.01, "emptyEdges": true }));
    assert!(purple(out[60 * W + 99]) < 6000, "also when the photo is turned a little");
}
