//! Colour maths. From `libm`, not from the system: every computer has
//! to give the same picture, to the last bit.
pub type V3 = [f32; 3];
pub type M3 = [V3; 3];

pub fn exp2(x: f32) -> f32 {
    libm::exp2f(x)
}
pub fn log2(x: f32) -> f32 {
    libm::log2f(x)
}
pub fn log2_exact(x: f64) -> f64 {
    libm::log2(x)
}
pub fn exp(x: f32) -> f32 {
    libm::expf(x)
}
pub fn pow(x: f32, y: f32) -> f32 {
    libm::powf(x, y)
}
pub fn power(x: f64, y: f64) -> f64 {
    libm::pow(x, y)
}
pub fn sin_cos(x: f64) -> (f64, f64) {
    libm::sincos(x)
}
pub fn angle(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}
pub fn cbrt(x: f32) -> f32 {
    libm::cbrtf(x)
}
pub fn sin(x: f32) -> f32 {
    libm::sinf(x)
}
pub fn cos(x: f32) -> f32 {
    libm::cosf(x)
}
pub fn atan2(y: f32, x: f32) -> f32 {
    libm::atan2f(y, x)
}
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
pub fn smoothstep(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn times(m: &M3, v: V3) -> V3 {
    [dot(m[0], v), dot(m[1], v), dot(m[2], v)]
}

/// Light (0..1) to the sRGB curve, which Display P3 has too, and back.
pub fn encode(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * pow(v, 1.0 / 2.4) - 0.055
    }
}
pub fn decode(v: f32) -> f32 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        pow((v + 0.055) / 1.055, 2.4)
    }
}

/// Light in Rec. 2020 colours is what everything is worked out in: it holds all
/// of P3 and Adobe RGB. How bright such a colour is:
pub const LUMA: V3 = [0.262_700_2, 0.677_998_1, 0.059_301_7];

/// Bends 0..1 with the slope `s` at 0 and 1/s at 1. Its ends stay where they are.
pub fn bend(t: f32, s: f32) -> f32 {
    s * t / (1.0 + (s - 1.0) * t)
}

type D3 = [[f64; 3]; 3];
fn mul(a: &D3, b: &D3) -> D3 {
    let mut o = [[0.0; 3]; 3];
    for (i, row) in o.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    o
}
pub fn inverse(m: &D3) -> D3 {
    let c = |a: usize, b: usize, d: usize, e: usize| m[a][b] * m[d][e] - m[a][e] * m[d][b];
    let k = 1.0 / (m[0][0] * c(1, 1, 2, 2) - m[0][1] * c(1, 0, 2, 2) + m[0][2] * c(1, 0, 2, 1));
    [
        [c(1, 1, 2, 2) * k, -c(0, 1, 2, 2) * k, c(0, 1, 1, 2) * k],
        [-c(1, 0, 2, 2) * k, c(0, 0, 2, 2) * k, -c(0, 0, 1, 2) * k],
        [c(1, 0, 2, 1) * k, -c(0, 0, 2, 1) * k, c(0, 0, 1, 1) * k],
    ]
}
fn small(m: &D3) -> M3 {
    m.map(|r| r.map(|v| v as f32))
}

/// Light in colours with these corners (x, y) and a D65 white, to XYZ.
fn to_xyz(p: [[f64; 2]; 3]) -> D3 {
    let c = p.map(|[x, y]| [x / y, 1.0, (1.0 - x - y) / y]);
    let m = [0, 1, 2].map(|i| [c[0][i], c[1][i], c[2][i]]);
    let white = [0.3127 / 0.3290, 1.0, (1.0 - 0.3127 - 0.3290) / 0.3290];
    let inv = inverse(&m);
    let s = [0, 1, 2].map(|i| (0..3).map(|k| inv[i][k] * white[k]).sum::<f64>());
    m.map(|r| [r[0] * s[0], r[1] * s[1], r[2] * s[2]])
}

/// The colours a photo is stored in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Space {
    Srgb,
    P3,
    Wide,
}
impl Space {
    /// How bright each of its colours is.
    pub fn luma(self) -> V3 {
        self.xyz()[1].map(|v| v as f32)
    }
    fn xyz(self) -> D3 {
        to_xyz(match self {
            Space::Srgb => [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06]],
            Space::P3 => [[0.68, 0.32], [0.265, 0.69], [0.15, 0.06]],
            Space::Wide => [[0.708, 0.292], [0.17, 0.797], [0.131, 0.046]],
        })
    }
}

/// Björn Ottosson's Oklab: equal steps look equally large.
const LMS: D3 = [
    [0.818_933_010_1, 0.361_866_742_4, -0.128_859_713_7],
    [0.032_984_543_6, 0.929_311_871_5, 0.036_145_638_7],
    [0.048_200_301_8, 0.264_366_269_1, 0.633_851_707_0],
];
const LAB: D3 = [
    [0.210_454_255_3, 0.793_617_785_0, -0.004_072_046_8],
    [1.977_998_495_1, -2.428_592_205_0, 0.450_593_709_9],
    [0.025_904_037_1, 0.782_771_766_2, -0.808_675_766_0],
];

/// Three colours close to those of the eye, from XYZ (Bradford, as in ICC profiles). White
/// balance in Kelvin happens in them. In those of CAT16 blue counts against brightness, and
/// the many stops of blue for a lamp would turn strong blues black.
const BRADFORD: D3 = [[0.8951, 0.2664, -0.1614], [-0.7502, 1.7135, 0.0367], [0.0389, -0.0685, 1.0296]];

/// The colour (x, y) of light of this many Kelvin: daylight (CIE) from 5000 on, a glowing
/// body, like a lamp or a candle, up to 4000 (Krystek 1985), and in between some of both.
pub fn light_of(kelvin: f64) -> [f64; 2] {
    let k = kelvin;
    let (u, v) = (
        (0.860_117_757 + 1.541_182_54e-4 * k + 1.286_412_12e-7 * k * k) / (1.0 + 8.424_202_35e-4 * k + 7.081_451_63e-7 * k * k),
        (0.317_398_726 + 4.228_062_45e-5 * k + 4.204_816_91e-8 * k * k) / (1.0 - 2.897_418_16e-5 * k + 1.614_560_53e-7 * k * k),
    );
    let d = 2.0 * u - 8.0 * v + 4.0;
    let body = [3.0 * u / d, 2.0 * v / d];
    let k = kelvin.max(4000.0);
    let x = if k <= 7000.0 {
        0.244_063 + 99.11 / k + 2.9678e6 / (k * k) - 4.607e9 / (k * k * k)
    } else {
        0.237_04 + 247.48 / k + 1.9018e6 / (k * k) - 2.0064e9 / (k * k * k)
    };
    let day = [x, -3.0 * x * x + 2.87 * x - 0.275];
    let share = ((250.0 - 1e6 / kelvin) / 50.0).clamp(0.0, 1.0);
    [0, 1].map(|i| body[i] + (day[i] - body[i]) * share)
}
/// What makes light of this many Kelvin as white as that of 6500: stops for each of the
/// three colours of `lamp`.
pub fn balance(kelvin: f64) -> V3 {
    let eye = |k| {
        let [x, y] = light_of(k);
        BRADFORD.map(|r| (r[0] * x + r[1] * y + r[2] * (1.0 - x - y)) / y)
    };
    let (from, to) = (eye(kelvin), eye(6500.0));
    [0, 1, 2].map(|i| log2_exact(to[i] / from[i]) as f32)
}

/// The tables that go from one kind of colour to another.
pub struct Tables {
    pub lms: M3,
    pub lab: M3,
    pub lab_back: M3,
    pub lms_back: M3,
    /// Work to the colours of the finished file.
    pub out: M3,
    /// White balance happens in the eye's own three colours (CAT16).
    pub cones: M3,
    pub cones_back: M3,
    /// That in Kelvin in others (Bradford), see balance().
    pub lamp: M3,
    pub lamp_back: M3,
}
impl Tables {
    pub fn new(out: Space) -> Tables {
        const CAT16: D3 = [
            [0.401288, 0.650173, -0.051461],
            [-0.250268, 1.204414, 0.045854],
            [-0.002079, 0.048952, 0.953127],
        ];
        let xyz = Space::Wide.xyz();
        let lamp = rows_to_one(mul(&BRADFORD, &xyz));
        let (lms, cones) = (rows_to_one(mul(&LMS, &xyz)), rows_to_one(mul(&CAT16, &xyz)));
        Tables {
            lms: small(&lms),
            lab: small(&LAB),
            lab_back: small(&inverse(&LAB)),
            lms_back: small(&inverse(&lms)),
            out: small(&mul(&inverse(&out.xyz()), &xyz)),
            cones: small(&cones),
            cones_back: small(&inverse(&cones)),
            lamp: small(&lamp),
            lamp_back: small(&inverse(&lamp)),
        }
    }
    pub fn lab(&self, c: V3) -> V3 {
        times(&self.lab, times(&self.lms, c).map(cbrt))
    }
    pub fn light(&self, lab: V3) -> V3 {
        times(&self.lms_back, times(&self.lab_back, lab).map(|v| v * v * v))
    }
}
/// White gives exactly 1, 1, 1, so grey stays grey.
fn rows_to_one(m: D3) -> D3 {
    m.map(|r| {
        let s: f64 = r.iter().sum();
        r.map(|v| v / s)
    })
}
/// From one set of colours to another, both light.
pub fn between(from: Space, to: Space) -> M3 {
    small(&mul(&inverse(&to.xyz()), &from.xyz()))
}
/// From light as ICC profiles have it (XYZ, white is D50) to the wide colours.
pub fn from_d50() -> [[f64; 3]; 3] {
    const D50_TO_D65: D3 = [
        [0.955_473_421_5, -0.023_098_454_9, 0.063_259_243_2],
        [-0.028_369_709_3, 1.009_995_398_1, 0.021_041_441_2],
        [0.012_314_014_9, -0.020_507_649_3, 1.330_365_926_2],
    ];
    mul(&inverse(&Space::Wide.xyz()), &D50_TO_D65)
}

/// The curve of video (BT.709): 1.099 and where it starts.
const VIDEO: (f64, f64) = (1.099_296_826_809_44, 0.018_053_968_510_807);

/// Light 0..1 of a sensor -> the number that process 2 keeps, 0..1: the curve of video,
/// then gamma 2.2. As in the app, and as process 1 has it.
pub fn keep_light(light: f64) -> f64 {
    let (a, toe) = VIDEO;
    let v = if light < toe { light * 4.5 } else { a * power(light, 0.45) - (a - 1.0) };
    power(v, 1.0 / 2.2)
}
/// And back.
#[inline]
pub fn kept_light(kept: f32) -> f32 {
    const A: f32 = VIDEO.0 as f32;
    const TOE: f32 = (VIDEO.1 * 4.5) as f32;
    let v = pow(kept, 2.2);
    if v < TOE {
        v / 4.5
    } else {
        pow((v + (A - 1.0)) / A, 1.0 / 0.45)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grey_stays_grey_and_every_way_back_is_the_same() {
        let t = Tables::new(Space::Srgb);
        for v in [0.0, 0.01, 0.18, 1.0] {
            let lab = t.lab([v; 3]);
            assert!(lab[1].abs() < 1e-5 && lab[2].abs() < 1e-5, "{lab:?}");
            assert!(times(&t.out, [v; 3]).iter().all(|o| (o - v).abs() < 1e-5));
        }
        for c in [[0.2, 0.5, 0.1], [0.9, 0.05, 0.3], [0.0, 0.0, 1.0]] {
            for (a, b) in c.iter().zip(t.light(t.lab(c))) {
                assert!((a - b).abs() < 2e-5, "{c:?} {b}");
            }
            for (a, b) in c.iter().zip(times(&t.cones_back, times(&t.cones, c))) {
                assert!((a - b).abs() < 1e-5);
            }
        }
        for i in 0..=65535u32 {
            let v = i as f32 / 65535.0;
            assert_eq!((encode(decode(v)) * 65535.0 + 0.5) as u32, i);
        }
    }

    #[test]
    fn kelvin_are_those_of_the_books() {
        // Tungsten (illuminant A), and daylight D50, D55, D65 and D75.
        for (k, x, y) in [
            (2856.0, 0.4476, 0.4074),
            (5003.0, 0.3457, 0.3585),
            (5503.0, 0.3324, 0.3474),
            (6504.0, 0.3127, 0.3290),
            (7504.0, 0.2990, 0.3149),
        ] {
            let c = light_of(k);
            assert!((c[0] - x).abs() < 4e-4 && (c[1] - y).abs() < 4e-4, "{k}: {c:?}");
        }
        assert_eq!(balance(6500.0), [0.0; 3]);
        // Without jumps, and always further.
        for k in 2000..12000 {
            let (a, b) = (balance(f64::from(k)), balance(f64::from(k + 1)));
            assert!(b[2] < a[2] && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.004 && b.abs() < 3.1), "{k}");
        }
    }

    #[test]
    fn known_colours() {
        // Oklab of sRGB red, from Ottosson's page.
        let red = times(&between(Space::Srgb, Space::Wide), [1.0, 0.0, 0.0]);
        let lab = Tables::new(Space::Srgb).lab(red);
        for (a, b) in lab.iter().zip([0.6279, 0.2249, 0.1258]) {
            assert!((a - b).abs() < 1e-3, "{lab:?}");
        }
        // ICC's sRGB red, in D50, is that same red.
        let m = small(&from_d50());
        for (a, b) in times(&m, [0.43607, 0.22249, 0.01392]).iter().zip(red) {
            assert!((a - b).abs() < 1e-3);
        }
    }
}
