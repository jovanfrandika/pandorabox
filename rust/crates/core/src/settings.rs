//! Every setting of an Aureliano file. `path` is how it is written in YAML, `key`
//! is its name in a finished look, which is flat.
use crate::preset::Type;
use serde_json::{Map, Value as Json};
use std::sync::LazyLock;

#[derive(Debug)]
pub struct Setting {
    pub path: Vec<&'static str>,
    pub key: String,
    pub min: f64,
    pub max: f64,
    /// What it is when it does nothing.
    pub rest: f64,
    /// The first process that has it.
    pub process: u8,
}
impl Setting {
    /// Its number in a finished look. One that is not there does nothing.
    pub fn of(&self, look: &Map<String, Json>) -> f64 {
        look.get(&self.key).and_then(Json::as_f64).unwrap_or(self.rest)
    }
    /// Only in a look when a file sets it: looks from before it are as they were.
    pub fn is_new(&self) -> bool {
        self.process > 1
    }
}
const PLAIN: Setting = Setting {
    path: vec![],
    key: String::new(),
    min: -100.0,
    max: 100.0,
    rest: 0.0,
    process: 1,
};
/// White balance: the colour of the light that has to become white, and its limits. The
/// white of a finished photo is that of daylight, 6500 K, so with that nothing changes.
pub const KELVIN: (f64, f64, f64) = (2000.0, 6500.0, 12000.0);

const BASIC: [(&str, f64); 21] = [
    ("exposure", -100.0),
    ("brightness", -100.0),
    ("contrast", -100.0),
    ("highlights", -100.0),
    ("shadows", -100.0),
    ("whites", -100.0),
    ("blacks", -100.0),
    ("fade", 0.0),
    ("temperature", -100.0),
    ("tint", -100.0),
    ("saturation", -100.0),
    ("vibrance", -100.0),
    ("hue", -100.0),
    ("texture", -100.0),
    ("clarity", -100.0),
    ("dehaze", -100.0),
    ("vignette", -100.0),
    ("grain", 0.0),
    ("sharpen", 0.0),
    ("noise", 0.0),
    ("noiseColour", 0.0),
];
const COLOURS: [(&str, &str); 8] = [
    ("red", "Red"),
    ("orange", "Orange"),
    ("yellow", "Yellow"),
    ("green", "Green"),
    ("aqua", "Aqua"),
    ("blue", "Blue"),
    ("purple", "Purple"),
    ("magenta", "Magenta"),
];
const ZONES: [(&str, &str); 4] = [
    ("shadows", "Shadows"),
    ("midtones", "Midtones"),
    ("highlights", "Highlights"),
    ("all", "Global"),
];

static SETTINGS: LazyLock<Vec<Setting>> = LazyLock::new(|| {
    let mut out: Vec<Setting> = BASIC
        .iter()
        .map(|(k, min)| Setting {
            path: vec![k],
            key: (*k).into(),
            min: *min,
            ..PLAIN
        })
        .collect();
    for (c, name) in COLOURS {
        for (part, short) in [("hue", "hue"), ("saturation", "sat"), ("brightness", "lum")] {
            out.push(Setting {
                path: vec!["mixer", c, part],
                key: format!("{short}{name}"),
                ..PLAIN
            });
        }
    }
    for (z, name) in ZONES {
        for (part, short, min, max) in [
            ("hue", "Hue", 0.0, 360.0),
            ("strength", "Sat", 0.0, 100.0),
            ("brightness", "Lum", -100.0, 100.0),
        ] {
            out.push(Setting {
                path: vec!["grading", z, part],
                key: format!("grade{name}{short}"),
                min,
                max,
                ..PLAIN
            });
        }
    }
    out.push(Setting {
        path: vec!["grading", "balance"],
        key: "gradeBalance".into(),
        ..PLAIN
    });
    out.push(Setting {
        path: vec!["kelvin"],
        key: "kelvin".into(),
        min: KELVIN.0,
        rest: KELVIN.1,
        max: KELVIN.2,
        process: 2,
    });
    out
});
static MASK_SETTINGS: LazyLock<Vec<Setting>> = LazyLock::new(|| {
    [
        "exposure",
        "contrast",
        "highlights",
        "shadows",
        "whites",
        "blacks",
        "temperature",
        "tint",
        "saturation",
        "texture",
        "clarity",
        "dehaze",
        "sharpen",
    ]
    .map(|k| Setting {
        path: vec![k],
        key: k.into(),
        ..PLAIN
    })
    .into()
});

/// With process 2 a mask has all settings, but the one that is about the whole photo.
static MASK_SETTINGS_2: LazyLock<Vec<Setting>> = LazyLock::new(|| {
    let own = |s: &&Setting| s.key != "vignette";
    let all = SETTINGS.iter().filter(own).map(|s| Setting {
        path: s.path.clone(),
        key: s.key.clone(),
        // What is added can also be less.
        min: if s.key.ends_with("Hue") || s.key.ends_with("Sat") || s.is_new() {
            s.min
        } else {
            -100.0
        },
        ..*s
    });
    all.collect()
});

pub fn settings() -> &'static [Setting] {
    &SETTINGS
}
/// What a mask can change in its area. These add to the settings of the photo.
pub fn mask_settings(process: u8) -> &'static [Setting] {
    if process > 1 {
        &MASK_SETTINGS_2
    } else {
        &MASK_SETTINGS
    }
}

/// Curves: YAML name -> name in a finished look.
pub const CURVES: [(&str, &str); 4] = [("rgb", "rgb"), ("red", "r"), ("green", "g"), ("blue", "b")];

/// What a formula can ask about the photo. Any of them can be missing.
pub const PHOTO: [(&str, Type); 9] = [
    ("iso", Type::Number),
    ("aperture", Type::Number),
    ("shutter", Type::Number),
    ("focalLength", Type::Number),
    ("width", Type::Number),
    ("height", Type::Number),
    ("camera", Type::Text),
    ("lens", Type::Text),
    ("raw", Type::YesNo),
];

/// One part of a mask's shape. Places are [across, down] in % of the photo's
/// width and height; a size is in % of its longer side.
#[derive(Debug, Clone, Copy)]
pub struct ShapePart {
    pub name: &'static str,
    pub min: f64,
    pub max: f64,
    pub percent: bool,
    pub pair: bool,
    /// One number is fine too.
    pub one: bool,
    pub default: Option<[f64; 2]>,
}

const PLACE: ShapePart = ShapePart {
    name: "",
    min: -400.0,
    max: 500.0,
    percent: true,
    pair: true,
    one: false,
    default: None,
};
const LINEAR: [ShapePart; 2] = [ShapePart { name: "from", ..PLACE }, ShapePart { name: "to", ..PLACE }];
const RADIAL: [ShapePart; 4] = [
    ShapePart {
        name: "at",
        default: Some([50.0, 50.0]),
        ..PLACE
    },
    ShapePart {
        name: "size",
        min: 0.4,
        max: 1600.0,
        one: true,
        ..PLACE
    },
    ShapePart {
        name: "turn",
        min: -360.0,
        max: 360.0,
        percent: false,
        pair: false,
        one: false,
        default: Some([0.0, 0.0]),
    },
    ShapePart {
        name: "feather",
        min: 0.0,
        max: 100.0,
        percent: false,
        pair: false,
        one: false,
        default: Some([50.0, 50.0]),
    },
];
pub const SHAPE_NAMES: [&str; 2] = ["linear", "radial"];

pub fn shapes(kind: &str) -> &'static [ShapePart] {
    match kind {
        "linear" => &LINEAR,
        "radial" => &RADIAL,
        _ => &[],
    }
}
