//! `kind: Geometry`: the faults of the lens, and how the photo is turned,
//! straightened, cropped and made smaller. Every part can be a formula.
use crate::js;
use crate::settings::ShapePart;
use serde_json::{Map, Value as Json};
use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Number(f64, f64),
    YesNo,
    /// Two corners, in % of the turned photo.
    Crop,
}
/// The path in YAML, the name in a finished look, and what it is.
pub const GEOMETRY: [(&[&str], &str, Kind); 13] = [
    (&["lens", "distortion"], "lensDistortion", Kind::Number(-100.0, 100.0)),
    (&["lens", "darkCorners"], "lensDarkCorners", Kind::Number(-100.0, 100.0)),
    (&["lens", "purpleFringes"], "lensPurpleFringes", Kind::Number(0.0, 100.0)),
    (&["lens", "greenFringes"], "lensGreenFringes", Kind::Number(0.0, 100.0)),
    (&["turn"], "turn", Kind::Number(-270.0, 270.0)),
    (&["flip", "horizontal"], "flipHorizontal", Kind::YesNo),
    (&["flip", "vertical"], "flipVertical", Kind::YesNo),
    (&["straighten"], "straighten", Kind::Number(-45.0, 45.0)),
    (&["perspective", "vertical"], "perspectiveVertical", Kind::Number(-100.0, 100.0)),
    (&["perspective", "horizontal"], "perspectiveHorizontal", Kind::Number(-100.0, 100.0)),
    (&["crop"], "crop", Kind::Crop),
    (&["emptyEdges"], "emptyEdges", Kind::YesNo),
    (&["longSide"], "longSide", Kind::Number(0.0, 65535.0)),
];

const CORNER: ShapePart = ShapePart {
    name: "from",
    min: 0.0,
    max: 100.0,
    percent: true,
    pair: true,
    one: false,
    default: Some([0.0, 0.0]),
};
pub(crate) const CORNERS: [ShapePart; 2] = [
    CORNER,
    ShapePart {
        name: "to",
        default: Some([100.0, 100.0]),
        ..CORNER
    },
];
/// A crop is at least this wide and high, in %.
pub(crate) const SMALLEST: f64 = 0.5;

/// Whether this part leaves the photo as it is.
fn nothing(key: &str, v: &Json) -> bool {
    match key {
        "crop" => (0..4).all(|i| v[i].as_f64() == Some(if i < 2 { 0.0 } else { 100.0 })),
        _ => v == &Json::Bool(false) || v.as_f64() == Some(0.0) || v.is_null(),
    }
}
/// Only the parts that do something.
pub(crate) fn plain(g: &Json) -> Map<String, Json> {
    let all = g.as_object().into_iter().flatten().filter(|(k, v)| !nothing(k, v));
    all.map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// As YAML, for a manifest. Empty when nothing is changed.
pub(crate) fn write(g: &Map<String, Json>) -> String {
    let (mut out, mut open) = (String::new(), "");
    for (path, key, kind) in &GEOMETRY {
        let Some(v) = g.get(*key).filter(|v| !nothing(key, v)) else { continue };
        if out.is_empty() {
            out += "  geometry:\n";
        }
        if path.len() > 1 && open != path[0] {
            let _ = writeln!(out, "    {}:", path[0]);
        }
        open = path[0];
        let (step, name) = ("  ".repeat(path.len() + 1), path[path.len() - 1]);
        let n = |v: &Json| js::number(v.as_f64().unwrap_or(0.0));
        let _ = match kind {
            Kind::Crop => writeln!(
                out,
                "{step}crop:\n{step}  from: [{}%, {}%]\n{step}  to: [{}%, {}%]",
                n(&v[0]),
                n(&v[1]),
                n(&v[2]),
                n(&v[3])
            ),
            Kind::YesNo => writeln!(out, "{step}{name}: true"),
            Kind::Number(..) => writeln!(out, "{step}{name}: {}", n(v)),
        };
    }
    out
}
