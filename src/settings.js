// Every setting of a Pandora file. `path` is how it is written in YAML, `key` is
// its name in a finished look, which is flat.

const basic = (key, min = -100, max = 100) => ({ path: [key], key, min, max });
const COLOURS = ['red', 'orange', 'yellow', 'green', 'aqua', 'blue', 'purple', 'magenta'];
const ZONES = [['shadows', 'Shadows'], ['midtones', 'Midtones'], ['highlights', 'Highlights'], ['all', 'Global']];
const capital = (s) => s[0].toUpperCase() + s.slice(1);

export const SETTINGS = Object.freeze([
  basic('exposure'), basic('brightness'), basic('contrast'), basic('highlights'), basic('shadows'),
  basic('whites'), basic('blacks'), basic('fade', 0),
  basic('temperature'), basic('tint'), basic('saturation'), basic('vibrance'), basic('hue'),
  basic('texture'), basic('clarity'), basic('dehaze'), basic('vignette'), basic('grain', 0),
  basic('sharpen', 0), basic('noise', 0), basic('noiseColour', 0),
  ...COLOURS.flatMap((c) => [['hue', 'hue'], ['saturation', 'sat'], ['brightness', 'lum']]
    .map(([name, short]) => ({ path: ['mixer', c, name], key: short + capital(c), min: -100, max: 100 }))),
  ...ZONES.flatMap(([z, Z]) => [
    { path: ['grading', z, 'hue'], key: `grade${Z}Hue`, min: 0, max: 360 },
    { path: ['grading', z, 'strength'], key: `grade${Z}Sat`, min: 0, max: 100 },
    { path: ['grading', z, 'brightness'], key: `grade${Z}Lum`, min: -100, max: 100 },
  ]),
  { path: ['grading', 'balance'], key: 'gradeBalance', min: -100, max: 100 },
].map(Object.freeze));

/** Curves: YAML name -> name in a finished look. */
export const CURVES = Object.freeze({ rgb: 'rgb', red: 'r', green: 'g', blue: 'b' });

/** What a formula can ask about the photo. Any of them can be missing. */
export const PHOTO = Object.freeze({
  iso: 'number', aperture: 'number', shutter: 'number', focalLength: 'number',
  width: 'number', height: 'number', camera: 'text', lens: 'text', raw: 'yes/no',
});

/** What a mask can change in its area. These add to the settings of the photo. */
export const MASK_SETTINGS = Object.freeze(['exposure', 'contrast', 'highlights', 'shadows', 'whites', 'blacks', 'temperature', 'tint',
  'saturation', 'texture', 'clarity', 'dehaze', 'sharpen'].map((key) => Object.freeze({ path: [key], key, min: -100, max: 100 })));

// The shapes of a mask. Places are [across, down] in % of the photo's width and
// height; a size is in % of its longer side, so a circle is one on any photo.
const place = { min: -400, max: 500, unit: '%', pair: true };
export const SHAPES = Object.freeze({
  linear: { from: place, to: place },
  radial: {
    at: { ...place, default: [50, 50] }, size: { min: 0.4, max: 1600, unit: '%', pair: true, one: true },
    turn: { min: -360, max: 360, default: 0 }, feather: { min: 0, max: 100, default: 50 },
  },
});
