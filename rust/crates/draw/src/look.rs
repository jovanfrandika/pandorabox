//! What the engine gives for a photo, as the numbers the drawing needs:
//! setLook() in renderer.js, colour.js and curves.js.
use half::f16;
use serde_json::Value;

const COLOURS: [&str; 8] = ["Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple", "Magenta"];
const ZONES: [&str; 4] = ["Shadows", "Midtones", "Highlights", "Global"];
pub const MASKED: [&str; 13] = [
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
];

pub enum Shape {
    Linear { from: [f32; 2], to: [f32; 2] },
    Radial { at: [f32; 2], r: [f32; 2], turn: f32, feather: f32 },
}

pub struct Mask {
    pub shape: Shape,
    pub invert: bool,
    pub delta: [f32; 13],
}

pub struct Look {
    pub main: [f32; 13],
    pub brightness: f32,
    pub fade: f32,
    pub vibrance: f32,
    pub hue: f32,
    pub vignette: f32,
    pub grain: f32,
    pub noise: f32,
    pub noise_colour: f32,
    pub balance: f32,
    pub mix: Option<[[f32; 3]; 8]>,
    pub grade: Option<[[f32; 3]; 4]>,
    pub curves: Option<Vec<[f32; 3]>>,
    pub masks: Vec<Mask>,
}

fn num(v: &Value, key: &str) -> f64 {
    v[key].as_f64().unwrap_or(0.0)
}
fn slider(v: &Value, key: &str) -> f32 {
    (num(v, key).clamp(-100.0, 100.0) / 100.0) as f32
}

impl Look {
    pub fn read(v: &Value, w: usize, h: usize) -> Result<Look, String> {
        if !v.is_object() {
            return Err("The look is not an object.".into());
        }
        let mix = COLOURS.map(|c| ["hue", "sat", "lum"].map(|k| slider(v, &format!("{k}{c}"))));
        let grade = ZONES.map(|z| {
            let k = |n: &str| num(v, &format!("grade{z}{n}"));
            let (hue, s, lift) = (
                k("Hue").clamp(0.0, 360.0) % 360.0,
                k("Sat").clamp(0.0, 100.0) / 100.0,
                k("Lum").clamp(-100.0, 100.0) / 100.0 * 0.25,
            );
            let c = [5.0, 3.0, 1.0].map(|n| {
                let k = (n + hue / 60.0) % 6.0;
                1.0 - k.min(4.0 - k).clamp(0.0, 1.0)
            });
            let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
            c.map(|v| ((v - y) * s * 0.3) as f32 + lift as f32)
        });
        let masks = v["masks"]
            .as_array()
            .map(|l| l.iter().map(|m| read_mask(m, w, h)).collect())
            .unwrap_or_else(|| Ok(vec![]))?;
        Ok(Look {
            main: MASKED.map(|k| slider(v, k)),
            brightness: slider(v, "brightness"),
            fade: slider(v, "fade"),
            vibrance: slider(v, "vibrance"),
            hue: slider(v, "hue"),
            vignette: slider(v, "vignette"),
            grain: slider(v, "grain"),
            noise: slider(v, "noise"),
            noise_colour: slider(v, "noiseColour"),
            balance: slider(v, "gradeBalance"),
            mix: mix.iter().flatten().any(|v| *v != 0.0).then_some(mix),
            grade: grade.iter().flatten().any(|v| *v != 0.0).then_some(grade),
            curves: v["curves"].is_object().then(|| table(&v["curves"])).transpose()?,
            masks,
        })
    }
}

fn read_mask(m: &Value, w: usize, h: usize) -> Result<Mask, String> {
    let (s, long) = (&m["shape"], w.max(h) as f64);
    let pair = |k: &str| -> Result<[f64; 2], String> {
        let g = |i: usize| s[k][i].as_f64().ok_or(format!("A mask has no \"{k}\"."));
        Ok([g(0)?, g(1)?])
    };
    let place = |k: &str| pair(k).map(|[x, y]| [(x / 100.0 * w as f64 / long) as f32, (y / 100.0 * h as f64 / long) as f32]);
    let shape = match s["type"].as_str() {
        Some("linear") => Shape::Linear {
            from: place("from")?,
            to: place("to")?,
        },
        Some("radial") => Shape::Radial {
            at: place("at")?,
            r: pair("size")?.map(|v| (v / 200.0) as f32),
            turn: num(s, "turn").to_radians() as f32,
            feather: (num(s, "feather") / 100.0) as f32,
        },
        _ => return Err("A mask is linear or radial.".into()),
    };
    Ok(Mask {
        shape,
        invert: s["invert"].as_bool().unwrap_or(false),
        delta: MASKED.map(|k| slider(&m["look"], k)),
    })
}

fn points(v: &Value) -> Result<Vec<[f64; 2]>, String> {
    let Some(list) = v.as_array() else { return Ok(vec![[0.0, 0.0], [1.0, 1.0]]) };
    let p: Option<Vec<[f64; 2]>> = list.iter().map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect();
    p.filter(|p| p.len() >= 2 && p.windows(2).all(|w| w[1][0] > w[0][0]))
        .ok_or("A curve has wrong points.".into())
}

/// Monotone cubic through the points (Fritsch-Carlson).
fn curve(p: Vec<[f64; 2]>) -> impl Fn(f64) -> f64 {
    let n = p.len();
    let d: Vec<f64> = p.windows(2).map(|w| (w[1][1] - w[0][1]) / (w[1][0] - w[0][0])).collect();
    let mut m = vec![0.0; n];
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for i in 1..n - 1 {
        m[i] = if d[i - 1] * d[i] <= 0.0 { 0.0 } else { (d[i - 1] + d[i]) / 2.0 };
    }
    for i in 0..n - 1 {
        if d[i] == 0.0 {
            m[i] = 0.0;
            m[i + 1] = 0.0;
            continue;
        }
        let (a, b) = (m[i] / d[i], m[i + 1] / d[i]);
        let s = a * a + b * b;
        if s > 9.0 {
            let t = 3.0 / s.sqrt();
            m[i] = t * a * d[i];
            m[i + 1] = t * b * d[i];
        }
    }
    move |x| {
        if x <= p[0][0] {
            return p[0][1];
        }
        if x >= p[n - 1][0] {
            return p[n - 1][1];
        }
        let mut i = 0;
        while x > p[i + 1][0] {
            i += 1;
        }
        let h = p[i + 1][0] - p[i][0];
        let t = (x - p[i][0]) / h;
        let u = 1.0 - t;
        ((1.0 + 2.0 * t) * u * u * p[i][1] + t * u * u * h * m[i] + t * t * (3.0 - 2.0 * t) * p[i + 1][1] - t * t * u * h * m[i + 1]).clamp(0.0, 1.0)
    }
}

fn table(c: &Value) -> Result<Vec<[f32; 3]>, String> {
    let [all, r, g, b] = [points(&c["rgb"])?, points(&c["r"])?, points(&c["g"])?, points(&c["b"])?].map(curve);
    let keep = |v: f64| f16::from_f32(v as f32).to_f32();
    Ok((0..1024)
        .map(|i| {
            let v = all(i as f64 / 1023.0);
            [keep(r(v)), keep(g(v)), keep(b(v))]
        })
        .collect())
}
