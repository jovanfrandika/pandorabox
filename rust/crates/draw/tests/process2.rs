//! What process 2 promises, measured on made-up pictures.
use aureliano_colour::{balance, between, decode, encode, keep_light, kept_light, times, Space, Tables, V3};
use aureliano_draw::{draw2, Deep, Look2};
use serde_json::{json, Value};

fn run(w: usize, h: usize, space: Space, out: Space, look: Value, px: impl Fn(usize, usize) -> V3) -> Vec<V3> {
    let own = (0..w * h).map(|i| {
        let [r, g, b] = px(i % w, i / w).map(|v| (v * 65535.0 + 0.5) as u16);
        [r, g, b, 65535]
    });
    let photo = Deep::new(w, h, space, own.collect());
    let px = draw2(&photo, &Look2::read(&look, w, h).unwrap(), out);
    px.iter().map(|p| [0, 1, 2].map(|c| f32::from(p[c]) / 65535.0)).collect()
}
/// Strength and hue (degrees) of a colour with the sRGB curve.
fn colour(space: Space, c: V3) -> (f32, f32) {
    let [_, a, b] = Tables::new(Space::Srgb).lab(times(&between(space, Space::Wide), c.map(decode)));
    ((a * a + b * b).sqrt(), b.atan2(a).to_degrees())
}
fn wheel(i: usize, s: f32, v: f32) -> V3 {
    [5.0, 3.0, 1.0].map(|n| {
        let k = (n + i as f32 / 4.0) % 6.0;
        v * (1.0 - s * k.min(4.0 - k).clamp(0.0, 1.0))
    })
}

#[test]
fn without_changes_the_photo_stays_as_it_is() {
    for space in [Space::Srgb, Space::P3] {
        let px = |x: usize, y: usize| [x as f32 / 63.0, y as f32 / 63.0, ((x * 7 + y * 13) % 64) as f32 / 63.0];
        for (i, c) in run(64, 64, space, space, json!({}), px).iter().enumerate() {
            for (a, b) in c.iter().zip(px(i % 64, i / 64)) {
                assert!((a - b).abs() < 0.0012, "{space:?} {i}: {a} {b}");
            }
        }
    }
}

#[test]
fn light_and_dark_never_swap_places() {
    let sliders = ["exposure", "brightness", "contrast", "highlights", "shadows", "whites", "blacks", "fade"];
    let mut looks: Vec<Value> = sliders.iter().flat_map(|s| [json!({ *s: 100 }), json!({ *s: -100 })]).collect();
    for a in [-100, 100] {
        for b in [-100, 100] {
            looks.push(json!({ "highlights": a, "shadows": b }));
            looks.push(json!({ "highlights": a, "shadows": b, "exposure": 80, "contrast": 50 }));
        }
    }
    for look in looks {
        // Wide steps, so that each is its own surroundings.
        let out = run(1024, 8, Space::Srgb, Space::Srgb, look.clone(), |x, _| [(x / 16) as f32 / 63.0; 3]);
        for x in 1..64 {
            let (a, b) = (out[x * 16 - 8][1], out[x * 16 + 8][1]);
            assert!(b >= a - 0.004, "{look}: step {x} goes from {a} to {b}");
        }
        assert!(out.iter().all(|c| (c[0] - c[2]).abs() < 0.001), "{look}: grey got a colour");
    }
}

#[test]
fn bright_places_stay_apart_when_the_exposure_goes_up() {
    let out = run(512, 8, Space::Srgb, Space::Srgb, json!({ "exposure": 60, "highlights": -100 }), |x, _| {
        [0.8 + (x / 64) as f32 * 0.028; 3]
    });
    for i in 1..8 {
        assert!(out[i * 64 + 32][0] > out[i * 64 - 32][0] + 0.004, "step {i}");
    }
    assert!(out[32][0] > 0.6, "and they stay bright");
}

#[test]
fn a_colour_stays_the_same_colour() {
    for look in [
        json!({ "exposure": 50 }),
        json!({ "exposure": -50 }),
        json!({ "contrast": 70 }),
        json!({ "saturation": 80 }),
        json!({ "highlights": -80, "shadows": 80 }),
    ] {
        let px = |x: usize, _: usize| wheel(x / 8, 0.55, 0.6);
        let out = run(192, 8, Space::Srgb, Space::Srgb, look.clone(), px);
        for x in (4..192).step_by(8) {
            let (a, b) = (colour(Space::Srgb, px(x, 0)).1, colour(Space::Srgb, out[x]).1);
            let d = (a - b + 540.0).rem_euclid(360.0) - 180.0;
            assert!(d.abs() < 6.0, "{look}: hue {a} became {b}");
        }
    }
}

#[test]
fn p3_colours_are_kept_and_fitted_only_for_srgb() {
    let red = [1.0, 0.0, 0.0];
    let kept = run(4, 4, Space::P3, Space::P3, json!({ "contrast": 1 }), |_, _| red)[0];
    assert!(kept[0] > 0.999 && kept[1] < 0.02 && kept[2] < 0.02, "{kept:?}");
    let fitted = run(4, 4, Space::P3, Space::Srgb, json!({}), |_, _| red)[0];
    let (a, b) = (colour(Space::P3, red), colour(Space::Srgb, fitted));
    assert!(b.0 < a.0 && b.0 > a.0 * 0.75 && (a.1 - b.1).abs() < 1.5, "{a:?} {b:?}");
    // Two reds that sRGB cannot hold are still two reds.
    let two = run(64, 4, Space::P3, Space::P3, json!({ "saturation": 20 }), |x, _| {
        [0.8, if x < 32 { 0.1 } else { 0.2 }, 0.1]
    });
    assert!((two[8][1] - two[56][1]).abs() > 0.03);
}

#[test]
fn an_edge_gets_no_glow() {
    let edge = |x: usize, _: usize| [if x < 128 { 0.25 } else { 0.75 }; 3];
    for look in [
        json!({ "clarity": 80 }),
        json!({ "highlights": -100, "shadows": 100 }),
        json!({ "sharpen": 80 }),
        json!({ "dehaze": 80 }),
    ] {
        let out = run(256, 64, Space::Srgb, Space::Srgb, look.clone(), edge);
        let row = &out[256 * 32..256 * 33];
        for (part, far) in [(&row[60..128], row[2][1]), (&row[128..196], row[253][1])] {
            let worst = part.iter().map(|c| (c[1] - far).abs()).fold(0.0, f32::max);
            assert!(worst < 0.09, "{look}: {worst}");
        }
    }
}

#[test]
fn noise_goes_and_edges_stay() {
    let noise = |x: usize, y: usize| {
        let mut h = (x * 374_761_393 + y * 668_265_263) as u32;
        h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
        ((h ^ (h >> 16)) as f32 / u32::MAX as f32 - 0.5) * 0.16
    };
    let clean = |x: usize| if x < 64 { 0.3 } else { 0.6 };
    let far = |out: &[V3], from: usize, to: usize| {
        let d = (0..128 * 64)
            .filter(|i| (from..to).contains(&(i % 128)))
            .map(|i| (out[i][1] - clean(i % 128)).powi(2));
        let d: Vec<f32> = d.collect();
        (d.iter().sum::<f32>() / d.len() as f32).sqrt()
    };
    let px = |x: usize, y: usize| [clean(x) + noise(x, y); 3];
    let before = run(128, 64, Space::Srgb, Space::Srgb, json!({}), px);
    let after = run(128, 64, Space::Srgb, Space::Srgb, json!({ "noise": 60 }), px);
    assert!(
        far(&after, 0, 128) < far(&before, 0, 128) * 0.35,
        "{} {}",
        far(&before, 0, 128),
        far(&after, 0, 128)
    );
    assert!(far(&after, 62, 66) < far(&before, 62, 66) * 0.7, "the edge");
}

#[test]
fn every_mask_has_its_own_look_and_their_order_does_not_matter() {
    let mask = |x: f64, look: Value| json!({ "shape": { "type": "radial", "at": [x, 50], "size": [30, 30], "turn": 0, "feather": 20, "invert": false }, "look": look });
    let a = mask(25.0, json!({ "mixer": 0, "satRed": -100, "hueBlue": 50 }));
    let b = mask(75.0, json!({ "gradeGlobalHue": 215, "gradeGlobalSat": 80 }));
    let c = mask(25.0, json!({ "curves": { "rgb": [[0, 0.3], [1, 1]] } }));
    let px = |_: usize, _: usize| [0.7, 0.3, 0.3];
    let draw = |m: Value| run(128, 32, Space::Srgb, Space::Srgb, json!({ "masks": m }), px);
    let at = |out: &[V3], x: usize| out[128 * 16 + x];
    let one = draw(json!([a, b]));
    assert!(colour(Space::Srgb, at(&one, 32)).0 < 0.02, "no red left in the first");
    assert!(at(&one, 96)[2] > 0.35, "the second is bluer");
    assert!((at(&one, 64)[0] - 0.7).abs() < 0.002, "nothing in between");
    assert_eq!(one, draw(json!([b, a])));
    assert!(at(&draw(json!([c])), 32)[1] > 0.45, "a curve of its own");
    let many: Vec<Value> = (0..32).map(|_| mask(25.0, json!({ "exposure": 2 }))).collect();
    let (many, single) = (draw(many.into()), draw(json!([mask(25.0, json!({ "exposure": 64 }))])));
    assert!((at(&many, 32)[0] - at(&single, 32)[0]).abs() < 0.001, "32 masks add up");
}

#[test]
fn grain_leaves_black_and_white_alone() {
    for (v, most) in [(0.0, 0.004), (1.0, 0.004), (0.5, 1.0)] {
        let out = run(256, 64, Space::Srgb, Space::Srgb, json!({ "grain": 80 }), |_, _| [v; 3]);
        let worst = out.iter().map(|c| (c[0] - v).abs()).fold(0.0, f32::max);
        assert!(worst <= most, "{v}: {worst}");
        assert!(v != 0.5 || worst > 0.05);
        assert!(out.iter().all(|c| (c[0] - c[1]).abs() < 0.001), "grey grain on grey");
    }
}

#[test]
fn kelvin_make_the_light_of_a_place_white() {
    // Paper in the light of a lamp of 3000 K, and in that of a blue sky.
    let t = Tables::new(Space::Srgb);
    for (kelvin, tint) in [(3000.0, [1.0, 0.0]), (9000.0, [0.0, 1.0])] {
        let stops = balance(kelvin);
        let eye = times(&t.lamp, [0.3; 3]);
        let lit = times(&t.lamp_back, [0, 1, 2].map(|i| eye[i] / stops[i].exp2()));
        let paper = times(&between(Space::Wide, Space::P3), lit).map(encode);
        assert!((paper[0] > paper[2]) == (tint[0] > tint[1]), "{kelvin}: {paper:?}");
        let out = run(8, 8, Space::P3, Space::P3, json!({ "kelvin": kelvin }), |_, _| paper)[9];
        assert!(out.iter().all(|v| (v - encode(0.3)).abs() < 0.001), "{kelvin}: {out:?}");
        // Without it, and with 6500, nothing changes: not even the last digit.
        let plain = run(8, 8, Space::P3, Space::P3, json!({}), |_, _| paper);
        assert_eq!(plain, run(8, 8, Space::P3, Space::P3, json!({ "kelvin": 6500 }), |_, _| paper));
    }
    // The sliders go along the same colours: 120 mired are 100%.
    let grey = |look| run(8, 8, Space::Srgb, Space::P3, look, |_, _| [0.5; 3])[9];
    let (a, b) = (grey(json!({ "kelvin": 3652 })), grey(json!({ "temperature": -100 })));
    assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.03), "{a:?} {b:?}");
}

#[test]
fn a_strong_blue_does_not_turn_black() {
    // Every sRGB blue and its neighbours, with the most blue there is.
    let px = |x: usize, y: usize| [x as f32 / 40.0, y as f32 / 40.0, 0.4 + x.min(y) as f32 / 60.0];
    for c in run(32, 32, Space::Srgb, Space::Srgb, json!({ "kelvin": 2000 }), px) {
        assert!(c[2] > 0.35, "{c:?}");
    }
}

#[test]
fn no_kelvin_break_the_picture() {
    let mask = |k: Value| json!({ "shape": { "type": "radial", "at": [50, 50], "size": [90, 90], "turn": 0, "feather": 50, "invert": false }, "look": { "kelvin": k } });
    let px = |x: usize, y: usize| [x as f32 / 31.0, y as f32 / 31.0, 1.0 - x as f32 / 31.0];
    let whole = |look: Value| run(32, 32, Space::P3, Space::P3, look, px);
    for k in [json!(-1e300), json!(0), json!(1e-300), json!(1e300), json!("a"), json!(null), json!([1])] {
        let out = whole(json!({ "kelvin": k, "exposure": 100, "saturation": 100 }));
        assert!(out.iter().flatten().all(|v| v.is_finite()), "{k}");
    }
    // What is outside the range is its end.
    assert_eq!(whole(json!({ "kelvin": 1 })), whole(json!({ "kelvin": 2000 })));
    // Many masks go no further than the end, and do not overflow.
    for k in [2000, 12000] {
        let many: Vec<Value> = (0..32).map(|_| mask(json!(k))).collect();
        let out = whole(json!({ "kelvin": k, "masks": many }));
        assert!(out.iter().any(|c| c[0] > 0.2) && out.iter().any(|c| c[2] > 0.2), "{k}");
    }
    // In a mask it comes on top of that of the photo.
    let one = whole(json!({ "kelvin": 4000, "masks": [mask(json!(6500))] }));
    assert_eq!(one, whole(json!({ "kelvin": 4000 })));
}

#[test]
fn half_way_bright_is_one_stop() {
    let out = run(8, 8, Space::Srgb, Space::Srgb, json!({ "exposure": -50 }), |_, _| [encode(0.4); 3]);
    assert!((decode(out[0][0]) - 0.2).abs() < 0.002);
}

#[test]
fn a_curve_of_one_colour_leaves_the_others_alone() {
    for (i, name) in ["r", "g", "b"].into_iter().enumerate() {
        let look = json!({ "curves": { name: [[0, 0], [0.5, 0.7], [1, 1]] } });
        for c in run(64, 8, Space::Srgb, Space::Srgb, look, |_, _| [0.4, 0.5, 0.45]) {
            for (k, was) in [0.4, 0.5, 0.45].into_iter().enumerate() {
                let by = c[k] - was;
                assert!(if k == i { by > 0.1 } else { by.abs() < 0.004 }, "{name}: {c:?}");
            }
        }
    }
    // And a colour outside sRGB stays there.
    let look = json!({ "curves": { "b": [[0, 0], [0.5, 0.6], [1, 1]] } });
    let c = run(8, 8, Space::P3, Space::P3, look, |_, _| [1.0, 0.0, 0.0])[9];
    assert!(c[0] > 0.98 && c[1] < 0.03, "{c:?}");
}

/// The same light as a RAW photo keeps it: with a curve of its own, and `gain` times darker.
fn raw(gain: f32, look: Value, px: &[V3]) -> Vec<V3> {
    raw_as(2, gain, look, px)
}
/// develop: 1 as before 0.16, when it was kept with gamma 2.2.
fn raw_as(develop: u8, gain: f32, look: Value, px: &[V3]) -> Vec<V3> {
    let keep = |v: f64| if develop > 1 { keep_light(v) } else { v.powf(1.0 / 2.2) };
    let own = px.iter().map(|c| {
        let [r, g, b] = c.map(|v| (keep(f64::from(v / gain)) * 65535.0 + 0.5) as u16);
        [r, g, b, 65535]
    });
    let photo = Deep::new(px.len(), 1, Space::Wide, own.collect()).developed(Some(gain), develop);
    let out = draw2(&photo, &Look2::read(&look, px.len(), 1).unwrap(), Space::Srgb);
    out.iter().map(|p| [0, 1, 2].map(|c| f32::from(p[c]) / 65535.0)).collect()
}

#[test]
fn raw_photos_are_developed() {
    let greys: Vec<V3> = [0.0, 0.01, 0.05, 0.18, 0.5, 1.0].map(|v| [v; 3]).into();
    // Without room above white only the curve of a sensor is on it.
    for (own, out) in greys.iter().zip(raw(1.0, json!({}), &greys)) {
        let g = encode(own[0]).powf(1.33);
        let want = g + 0.7 * g * (1.0 - g);
        assert!(out.iter().all(|v| (v - want).abs() < 0.002), "{own:?}: {out:?}, not {want}");
    }
    // A part of what is above white is seen, and less highlights brings back more.
    let bright: Vec<V3> = [0.9, 1.5, 2.5, 3.9].map(|v| [v; 3]).into();
    let (plain, less) = (raw(4.0, json!({}), &bright), raw(4.0, json!({ "highlights": -100 }), &bright));
    let apart = |p: &[V3]| p[3][0] - p[0][0];
    assert!(plain[0][0] < plain[1][0] && plain[1][0] < 1.0, "{plain:?}");
    assert!(less.windows(2).all(|p| p[1][0] > p[0][0]) && apart(&less) > apart(&plain), "{less:?}");
    // A look goes on top of it.
    let more = raw(1.0, json!({ "contrast": 50 }), &greys);
    let usual = raw(1.0, json!({}), &greys);
    assert!(more[2][0] < usual[2][0] && more[4][0] > usual[4][0], "{more:?} {usual:?}");
}

/// RAW photos that were edited before `develop: 2` keep the curve they were edited with.
#[test]
fn raw_photos_from_before_are_developed_as_before() {
    let greys: Vec<V3> = [0.0, 0.01, 0.05, 0.18, 0.5, 1.0].map(|v| [v; 3]).into();
    for (own, out) in greys.iter().zip(raw_as(1, 1.0, json!({}), &greys)) {
        let g = encode(own[0]).powf(1.75);
        let want = g + 0.35 * g * g * (1.0 - g);
        assert!(out.iter().all(|v| (v - want).abs() < 0.002), "{own:?}: {out:?}, not {want}");
    }
}

/// The numbers are from src/raw/light.js in the app.
#[test]
fn light_is_kept_as_in_the_app() {
    for (light, kept) in [
        (0.0, 0.0),
        (0.001, 0.0857587),
        (0.018_053_968, 0.3194830),
        (0.02, 0.3342837),
        (0.18, 0.6659433),
        (0.5, 0.8533299),
        (1.0, 1.0),
    ] {
        assert!((keep_light(light) - kept).abs() < 1e-6, "{light}: {}", keep_light(light));
        assert!((f64::from(kept_light(kept as f32)) - light).abs() < 1e-6, "{kept}: {}", kept_light(kept as f32));
    }
}

#[test]
fn raw_photos_with_the_old_process() {
    use aureliano_draw::{draw, Look, Photo};
    let run = |gain: f32, look: Value| {
        let light = [0.01f32, 0.18, 0.9, 1.5, 3.9];
        let px = light.iter().flat_map(|v| {
            let v = ((v / gain).powf(1.0 / 2.2).min(1.0) * 65535.0 + 0.5) as u16;
            [v, v, v, 65535]
        });
        let photo = Photo::developed(light.len(), 1, px.collect(), Some(gain));
        draw(&photo, &Look::read(&look, light.len(), 1).unwrap())
            .chunks(4)
            .map(|p| p[0])
            .collect::<Vec<_>>()
    };
    let g = |v: f32| {
        let g = v.powf(1.75 / 2.2);
        ((g + 0.35 * g * g * (1.0 - g)) * 255.0 + 0.5) as u8
    };
    let plain = run(4.0, json!({}));
    assert!(
        (0..3).all(|i| plain[i].abs_diff(g([0.01, 0.18, 0.9][i])) <= 1) && plain[3..] == [255, 255],
        "{plain:?}"
    );
    // What was white has detail again.
    let less = run(4.0, json!({ "highlights": -70 }));
    assert!(less[3] < 250 && less[4] < 250 && less[3] != less[4], "{less:?}");
}
