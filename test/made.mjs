// Pictures written down as manifests. Every computer has to make the same ones,
// to the last byte. `npm run made` writes them again, after a change on purpose.
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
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
export const MADE = {
  'busy-p3': { photo: `${app}/phone.jpg`, files: ['BUSY', 'examples/masks/cold-shadows.yaml', 'examples/masks/spotlight.yaml'], out: 'a.jpg' },
  'busy-srgb-16': { photo: `${app}/picture.png`, files: ['BUSY'], out: 'a.png', more: ['--bits', '16'] },
  'from-p3-to-srgb': { photo: `${app}/phone.jpg`, files: ['BUSY'], out: 'a.png', more: ['--colours', 'srgb'] },
  geometry: { photo: `${app}/phone.jpg`, files: ['BUSY', 'GEOMETRY', 'examples/masks/spotlight.yaml'], out: 'a.jpg' },
  'old-process': { photo: `${app}/picture.png`, files: ['examples/night-street.yaml', 'examples/masks/darken-sky.yaml'], out: 'a.jpg', more: ['--quality', '80'] },
};

if (process.argv.includes('--write')) {
  const own = mkdtempSync(join(tmpdir(), 'pandorabox-')), made = { BUSY: join(own, 'busy.yaml'), GEOMETRY: join(own, 'geometry.yaml') };
  writeFileSync(made.BUSY, BUSY);
  writeFileSync(made.GEOMETRY, GEOMETRY);
  for (const [name, { photo, files, out, more = [] }] of Object.entries(MADE)) {
    const to = join(root, `test/made/${name}.yaml`), picture = join(own, out);
    rmSync(to, { force: true });
    const r = spawnSync(bin, ['apply', photo, ...files.map((f) => made[f] ?? f), '-o', picture, ...more, '--manifest', to], { cwd: root, encoding: 'utf8' });
    if (r.status) throw new Error(`${name}: ${r.stderr}`);
    rmSync(picture);
  }
  rmSync(own, { recursive: true });
}
