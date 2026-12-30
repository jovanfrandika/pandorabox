// Pictures written down as manifests. Every computer has to make the same ones,
// to the last byte. `npm run made` writes them again, after a change on purpose.
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { file } from './kit.js';

export const root = fileURLToPath(new URL('..', import.meta.url));
export const bin = process.env.BIN ?? join(root, 'rust/target/release/pandorabox');
const app = 'rust/crates/cli/tests/app', BUSY = file(`process: 2
look:
  exposure: 35
  contrast: 25
  highlights: -60
  shadows: 45
  whites: 10
  blacks: -15
  brightness: 5
  temperature: 20
  tint: -8
  vibrance: 30
  saturation: 5
  texture: 20
  clarity: 25
  dehaze: 15
  vignette: 20
  grain: 15
  sharpen: 30
  noise: 25
  noiseColour: 25
  mixer:
    red: { hue: 20, saturation: -30, brightness: 10 }
    blue: { hue: -20, saturation: 30 }
  grading:
    shadows: { hue: 215, strength: 25 }
    highlights: { hue: 40, strength: 20, brightness: 5 }
  curves:
    rgb: [[0, 0.03], [0.5, 0.52], [1, 0.98]]
    blue: [[0, 0.05], [1, 1]]
`, 'busy');
const GEOMETRY = file(`turn: 90
flip: { horizontal: true }
straighten: 3.5
perspective: { vertical: 20, horizontal: -10 }
crop: { from: [5%, 10%], to: [90%, 85%] }
longSide: 200
`, 'lie', 'Geometry');
const LENS = file(`lens: { distortion: 35, darkCorners: 40, purpleFringes: 60, greenFringes: 50 }
crop: { from: [5%, 0%] }
`, 'lens', 'Geometry');
const LAMP = file(`process: 2
look:
  kelvin: 4300
  tint: 6
  contrast: 10
`, 'lamp');
// Spots are only in a manifest: these are written in one, and the picture is made from that.
const SPOTS = `  heal:
    - at: [30%, 40%]
      size: 6%
      from: [55.5%, 62.25%]
    - at: [34%, 44%]
      size: 3%
      from: [30%, 40%]
      method: clone
    - at: [99%, 2%]
      size: 4%
      from: [80%, 10%]
    - at: [70%, 70%]
      size: 0.8%
      from: [75%, 71%]
`;
// So are brushes.
const BRUSHES = `  masks:
    - name: "Brush"
      brush:
        - size: 12%
          soft: 60
          path: "20,30 45.5,35.25 60,55"
        - size: 5%
          soft: 0
          erase: true
          path: "45,35 46,60"
        - size: 3.3%
          soft: 100
          path: "80,80"
      look:
        exposure: 40
        hue: 30
        curves:
          rgb:
            - [0, 0.1]
            - [1, 1]
    - name: "Brush 2"
      brush:
        - size: 20%
          soft: 80
          path: "-5,90 105,95"
      invert: true
      look:
        saturation: -60
`;
/** Everything that a job can have, at once. Written beside copies of the files it uses. */
export const ALL = file(`jobs:
  lamp:
    use: [lamp.yaml, lamplight.yaml]
  film:
    from: lamp
    use: [{ file: neon.yaml, values: { strength: 70 } }]
  grey:
    use: [grit.yaml]
  both:
    from: film
    blend: { with: grey, amount: 60, mask: lamplight.yaml }
  end:
    from: both
    blend: { with: null, amount: 25 }
outputs:
  all: { from: end, format: png, bits: 16 }
`, 'all', 'Pipeline');
export const MADE = {
  'busy-p3': { photo: `${app}/phone.jpg`, files: ['BUSY', 'examples/masks/cold-shadows.yaml', 'examples/masks/spotlight.yaml'], out: 'a.jpg' },
  'busy-srgb-16': { photo: `${app}/picture.png`, files: ['BUSY'], out: 'a.png', more: ['--bits', '16'] },
  'from-p3-to-srgb': { photo: `${app}/phone.jpg`, files: ['BUSY'], out: 'a.png', more: ['--colours', 'srgb'] },
  geometry: { photo: `${app}/phone.jpg`, files: ['BUSY', 'GEOMETRY', 'examples/masks/spotlight.yaml'], out: 'a.jpg' },
  healed: { photo: `${app}/phone.jpg`, files: ['BUSY', 'LENS'], out: 'a.jpg', spots: SPOTS },
  painted: { photo: `${app}/phone.jpg`, files: ['BUSY', 'GEOMETRY'], out: 'a.jpg', brushes: BRUSHES },
  pipeline: { photo: `${app}/phone.jpg`, pipeline: 'examples/two-versions.yaml', output: 'print' },
  blend: { photo: `${app}/phone.jpg`, pipeline: 'examples/bright-and-dark.yaml', output: 'photo' },
  kelvin: { photo: `${app}/phone.jpg`, files: ['LAMP', 'examples/masks/lamplight.yaml'], out: 'a.png', more: ['--bits', '16'] },
  'raw-kelvin': { photo: `${app}/raw.dng`, files: ['LAMP'], out: 'a.png', more: ['--bits', '16'] },
  neon: { photo: `${app}/phone.jpg`, files: ['examples/film/neon.yaml'], out: 'a.png', more: ['--bits', '16'] },
  grit: { photo: `${app}/picture.png`, files: ['examples/film/grit.yaml'], out: 'a.jpg' },
  raw: { photo: `${app}/raw.dng`, files: ['BUSY', 'examples/masks/spotlight.yaml'], out: 'a.png', more: ['--bits', '16'] },
  // An edit from before `develop: 2`, as the app wrote them. Its picture never changes.
  'raw-before': { photo: `${app}/raw.dng`, files: ['BUSY', 'examples/masks/spotlight.yaml'], out: 'a.png', more: ['--bits', '16'], before: true },
  all: { photo: `${app}/phone.jpg`, pipeline: 'ALL', output: 'all' },
  'raw-all': { photo: `${app}/raw.dng`, pipeline: 'ALL', output: 'all' },
  'raw-old-process': { photo: `${app}/raw.dng`, files: ['examples/clean-raw.yaml'], out: 'a.png', more: ['--process', '1'] },
  'old-process': { photo: `${app}/picture.png`, files: ['examples/night-street.yaml', 'examples/masks/darken-sky.yaml'], out: 'a.jpg', more: ['--quality', '80'] },
};

if (process.argv.includes('--write')) {
  const own = mkdtempSync(join(tmpdir(), 'pandorabox-')), made = { BUSY: join(own, 'busy.yaml'), GEOMETRY: join(own, 'geometry.yaml'), LENS: join(own, 'lens.yaml'), LAMP: join(own, 'lamp.yaml'), ALL: join(own, 'all.yaml') };
  writeFileSync(made.BUSY, BUSY);
  writeFileSync(made.GEOMETRY, GEOMETRY);
  writeFileSync(made.LENS, LENS);
  writeFileSync(made.LAMP, LAMP);
  writeFileSync(made.ALL, ALL);
  for (const f of ['film/neon', 'film/grit', 'masks/lamplight']) copyFileSync(join(root, `examples/${f}.yaml`), join(own, `${basename(f)}.yaml`));
  for (const [name, { photo, files, out = '', more = [], spots = '', brushes = '', before, pipeline, output }] of Object.entries(MADE)) {
    const to = join(root, `test/made/${name}.yaml`), picture = join(own, out);
    rmSync(to, { force: true });
    if (pipeline) {
      const r = spawnSync(bin, ['run', made[pipeline] ?? pipeline, photo, '-o', own, '--photo', 'iso=6400', '--manifests'], { cwd: root, encoding: 'utf8' });
      if (r.status) throw new Error(`${name}: ${r.stderr}`);
      copyFileSync(join(own, `${basename(photo).replace(/\.\w+$/, '')}-${output}.yaml`), to);
      continue;
    }
    const r = spawnSync(bin, ['apply', photo, ...files.map((f) => made[f] ?? f), '-o', picture, ...more, '--manifest', to], { cwd: root, encoding: 'utf8' });
    if (r.status) throw new Error(`${name}: ${r.stderr}`);
    if (spots || brushes || before) {
      const first = join(own, 'first.yaml'), text = readFileSync(to, 'utf8'), at = text.indexOf('\n  output:');
      writeFileSync(first, text.slice(0, at + 1).replace('  geometry:\n', `${spots}  geometry:\n`).replace(before ? '  develop: 2\n' : '', '') + brushes + text.slice(at + 1).replace(/ {4}(sha256|pixels): .*\n/g, ''));
      rmSync(to);
      const again = spawnSync(bin, ['reproduce', first, photo, '-o', picture, '--manifest', to], { cwd: root, encoding: 'utf8' });
      if (again.status) throw new Error(`${name}: ${again.stderr}`);
    }
    rmSync(picture);
  }
  rmSync(own, { recursive: true });
}
