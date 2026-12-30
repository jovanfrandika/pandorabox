//! The pictures in tests/app were drawn by the app on a graphics card. The same
//! Aureliano files have to give the same pictures here. To make them again, see
//! test/pixels in the app.
use aureliano_core::{apply, Input};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn check(photo: &str, only: &[&str], worst: u8, share: f64) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/app");
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples");
    let read = |name: &str| aureliano_photo::open(&fs::read(dir.join(name)).unwrap()).unwrap();
    let cases: Value = serde_json::from_str(&fs::read_to_string(dir.join("cases.json")).unwrap()).unwrap();
    let load = |p: &str| fs::read_to_string(examples.join(p)).ok();
    let mut count = 0;
    for (name, texts) in cases.as_object().unwrap().iter().filter(|(n, _)| only.is_empty() || only.contains(&n.as_str())) {
        let p = read(photo);
        let texts: Vec<&str> = texts.as_array().unwrap().iter().map(|t| t.as_str().unwrap()).collect();
        let files: Vec<String> = (0..texts.len()).map(|i| format!("{i}.yaml")).collect();
        let list: Vec<Input> = texts
            .iter()
            .zip(&files)
            .map(|(text, file)| Input {
                file,
                text,
                values: &Value::Null,
                load: &load,
            })
            .collect();
        let r = apply(&list, &json!({ "width": p.w, "height": p.h }));
        assert_eq!(r.errors, [], "{name}");
        let mut look = r.look.unwrap();
        look.insert(
            "masks".into(),
            r.masks.iter().map(|m| json!({ "shape": m.shape.json(), "look": m.look })).collect(),
        );
        let look = aureliano_draw::Look::read(&look.into(), p.w, p.h).unwrap();
        let got = aureliano_draw::draw(&aureliano_draw::Photo::new(p.w, p.h, p.rgba), &look);
        let want = read(&format!("{}-{name}.png", photo.split('.').next().unwrap()));
        assert_eq!((want.w, want.h), (p.w, p.h), "{name}");
        let off: Vec<u8> = got
            .chunks(4)
            .zip(want.rgba.chunks(4))
            .map(|(a, b)| (0..4).map(|c| a[c].abs_diff(b[c])).max().unwrap())
            .collect();
        let (max, over) = (off.iter().max().unwrap(), off.iter().filter(|d| **d > 1).count() as f64 / off.len() as f64);
        println!("{photo} {name}: worst {max}, {:.3}% off by 2 or more", over * 100.0);
        assert!(
            *max <= worst && over <= share,
            "{photo} {name}: worst {max}, {:.3}% off by 2 or more",
            over * 100.0
        );
        count += 1;
    }
    assert!(count >= only.len().max(1));
}

#[test]
fn every_kind_of_change() {
    check("picture.png", &[], 2, 0.001);
}

/// Held sideways, in Display P3, as a JPEG. Rounding in two colour conversions adds up.
#[test]
fn a_photo_from_a_phone() {
    check("phone.jpg", &["nothing", "mask"], 3, 0.03);
}
