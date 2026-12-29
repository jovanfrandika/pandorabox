// Pictures written down as manifests. Every computer has to make the same ones,
// to the last byte. `npm run made` writes them again, after a change on purpose.
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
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
const LENS = file(`lens: { distortion: 35, darkCorners: 40, purpleFringes: 60, greenFringes: 50 }
crop: { from: [5%, 0%] }
`, 'lens', 'Geometry');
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
export const MADE = {
  'busy-p3': { photo: `${app}/phone.jpg`, files: ['BUSY', 'examples/masks/cold-shadows.yaml', 'examples/masks/spotlight.yaml'], out: 'a.jpg' },
  'busy-srgb-16': { photo: `${app}/picture.png`, files: ['BUSY'], out: 'a.png', more: ['--bits', '16'] },
  'from-p3-to-srgb': { photo: `${app}/phone.jpg`, files: ['BUSY'], out: 'a.png', more: ['--colours', 'srgb'] },
  geometry: { photo: `${app}/phone.jpg`, files: ['BUSY', 'GEOMETRY', 'examples/masks/spotlight.yaml'], out: 'a.jpg' },
  healed: { photo: `${app}/phone.jpg`, files: ['BUSY', 'LENS'], out: 'a.jpg', spots: SPOTS },
  'old-process': { photo: `${app}/picture.png`, files: ['examples/night-street.yaml', 'examples/masks/darken-sky.yaml'], out: 'a.jpg', more: ['--quality', '80'] },
};

if (process.argv.includes('--write')) {
  const own = mkdtempSync(join(tmpdir(), 'pandorabox-')), made = { BUSY: join(own, 'busy.yaml'), GEOMETRY: join(own, 'geometry.yaml'), LENS: join(own, 'lens.yaml') };
  writeFileSync(made.BUSY, BUSY);
  writeFileSync(made.GEOMETRY, GEOMETRY);
  writeFileSync(made.LENS, LENS);
  for (const [name, { photo, files, out, more = [], spots }] of Object.entries(MADE)) {
    const to = join(root, `test/made/${name}.yaml`), picture = join(own, out);
    rmSync(to, { force: true });
    const r = spawnSync(bin, ['apply', photo, ...files.map((f) => made[f] ?? f), '-o', picture, ...more, '--manifest', to], { cwd: root, encoding: 'utf8' });
    if (r.status) throw new Error(`${name}: ${r.stderr}`);
    if (spots) {
      const first = join(own, 'first.yaml'), text = readFileSync(to, 'utf8'), at = text.indexOf('\n  output:');
      writeFileSync(first, text.slice(0, at).replace('  geometry:\n', `${spots}  geometry:\n`) + text.slice(at).replace(/ {4}(sha256|pixels): .*\n/g, ''));
      rmSync(to);
      const again = spawnSync(bin, ['reproduce', first, photo, '-o', picture, '--manifest', to], { cwd: root, encoding: 'utf8' });
      if (again.status) throw new Error(`${name}: ${again.stderr}`);
    }
    rmSync(picture);
  }
  rmSync(own, { recursive: true });
}
