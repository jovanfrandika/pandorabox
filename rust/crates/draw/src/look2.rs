//! A finished look for process 2. A mask can have every setting the photo has,
//! but the vignette: that one is about the whole photo.
use crate::brush::{Painted, MOST};
use crate::look::{curve, num, points, read_shape, slider, Shape, COLOURS, ZONES};
use aureliano_colour::{balance, between, decode, times, Space, Tables, V3};
use serde_json::Value;

macro_rules! settings {
    ($($name:ident: $key:literal $min:literal),* $(,)?) => {
        /// The numbers of a look, 0 when they do nothing. They add up.
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct Settings {
            $(pub $name: f32,)*
            /// Hue, saturation and brightness of each colour.
            pub mix: [[f32; 3]; 8],
            /// Grading: colour (Oklab a and b) and brightness for each zone.
            pub zones: [[f32; 3]; 4],
            /// White balance in Kelvin, as stops for the three colours of `lamp`.
            pub light: V3,
        }
        impl Settings {
            fn sliders(v: &Value) -> Settings {
                Settings { $($name: slider(v, $key),)* ..Settings::default() }
            }
            pub fn add(&mut self, o: &Settings, k: f32) {
                $(self.$name += o.$name * k;)*
                for (a, b) in self.mix.as_flattened_mut().iter_mut().zip(o.mix.as_flattened()) {
                    *a += b * k;
                }
                for (a, b) in self.zones.as_flattened_mut().iter_mut().zip(o.zones.as_flattened()) {
                    *a += b * k;
                }
                for (a, b) in self.light.iter_mut().zip(o.light) {
                    *a += b * k;
                }
            }
            /// Several masks together cannot go further than one slider can.
            pub fn limit(&mut self) {
                $(self.$name = self.$name.clamp($min, 1.0);)*
                self.mix.as_flattened_mut().iter_mut().for_each(|v| *v = v.clamp(-1.0, 1.0));
                self.light = self.light.map(|v| v.clamp(-4.0, 4.0));
            }
        }
    };
}
settings! {
    exposure: "exposure" -1.0, brightness: "brightness" -1.0, contrast: "contrast" -1.0,
    highlights: "highlights" -1.0, shadows: "shadows" -1.0, whites: "whites" -1.0, blacks: "blacks" -1.0,
    fade: "fade" 0.0, temperature: "temperature" -1.0, tint: "tint" -1.0, saturation: "saturation" -1.0,
    vibrance: "vibrance" -1.0, hue: "hue" -1.0, texture: "texture" -1.0, clarity: "clarity" -1.0,
    dehaze: "dehaze" -1.0, grain: "grain" 0.0, sharpen: "sharpen" 0.0, noise: "noise" 0.0,
    noise_colour: "noiseColour" 0.0, balance: "gradeBalance" -1.0,
}

impl Settings {
    fn read(v: &Value) -> Settings {
        let t = Tables::new(Space::Srgb);
        let zones = ZONES.map(|z| {
            let k = |n: &str| num(v, &format!("grade{z}{n}"));
            let hue = (k("Hue").clamp(0.0, 360.0) % 360.0) as f32;
            // The colour at that place of the wheel, as an amount of colour in Oklab.
            let c = [5.0, 3.0, 1.0].map(|n| {
                let k = (n + hue / 60.0) % 6.0;
                decode(1.0 - k.min(4.0 - k).clamp(0.0, 1.0))
            });
            let [_, a, b] = t.lab(times(&between(Space::Srgb, Space::Wide), c));
            let n = (k("Sat").clamp(0.0, 100.0) / 100.0) as f32 * 0.13 / (a * a + b * b).sqrt();
            [a * n, b * n, (k("Lum").clamp(-100.0, 100.0) / 100.0) as f32 * 0.25]
        });
        Settings {
            mix: COLOURS.map(|c| ["hue", "sat", "lum"].map(|k| slider(v, &format!("{k}{c}")))),
            zones,
            light: v["kelvin"].as_f64().map_or([0.0; 3], |k| balance(k.clamp(2000.0, 12000.0))),
            ..Settings::sliders(v)
        }
    }
    /// Whether what is around a pixel matters.
    pub fn looks_around(&self) -> bool {
        [self.highlights, self.shadows, self.texture, self.clarity, self.dehaze]
            .iter()
            .any(|v| *v != 0.0)
    }
    pub fn recolours(&self) -> bool {
        [self.saturation, self.vibrance, self.hue, self.grain].iter().any(|v| *v != 0.0) || self.mix != [[0.0; 3]; 8] || self.zones != [[0.0; 3]; 4]
    }
}

pub struct Curves {
    pub all: Option<Vec<f32>>,
    /// Red, green and blue.
    pub each: Option<Vec<[f32; 3]>>,
}

impl Curves {
    fn read(c: &Value) -> Result<Option<Curves>, String> {
        let list = ["rgb", "r", "g", "b"].map(|k| points(&c[k]));
        let [all, r, g, b] = list;
        let (all, each) = (all?, [r?, g?, b?]);
        let bent = |p: &Vec<[f64; 2]>| *p != [[0.0, 0.0], [1.0, 1.0]];
        let x = |i: usize| i as f64 / 1023.0;
        let each = each.iter().any(bent).then(|| {
            let f = each.map(curve);
            (0..1024).map(|i| [0, 1, 2].map(|k| f[k](x(i)) as f32)).collect()
        });
        let all = bent(&all).then(|| {
            let f = curve(all);
            (0..1024).map(|i| f(x(i)) as f32).collect()
        });
        Ok((all.is_some() || each.is_some()).then_some(Curves { all, each }))
    }
}

pub enum Area {
    Drawn(Shape),
    Painted(Painted),
}

pub struct Mask2 {
    pub area: Area,
    pub invert: bool,
    pub delta: Settings,
    pub curves: Option<Curves>,
}

pub struct Look2 {
    pub main: Settings,
    pub vignette: f32,
    pub curves: Option<Curves>,
    pub masks: Vec<Mask2>,
}

impl Look2 {
    pub fn read(v: &Value, w: usize, h: usize) -> Result<Look2, String> {
        if !v.is_object() {
            return Err("The look is not an object.".into());
        }
        let mut left = MOST;
        let mask = |m: &Value| {
            Ok(Mask2 {
                area: match &m["shape"] {
                    s if s["type"] == "brush" => Area::Painted(Painted::read_some(&s["strokes"], w, h, &mut left)?),
                    s => Area::Drawn(read_shape(s, w, h)?),
                },
                invert: m["shape"]["invert"] == true,
                delta: Settings::read(&m["look"]),
                curves: Curves::read(&m["look"]["curves"])?,
            })
        };
        Ok(Look2 {
            main: Settings::read(v),
            vignette: slider(v, "vignette"),
            curves: Curves::read(&v["curves"])?,
            masks: v["masks"]
                .as_array()
                .map_or(Ok(vec![]), |l| l.iter().map(mask).collect::<Result<_, String>>())?,
        })
    }
}
