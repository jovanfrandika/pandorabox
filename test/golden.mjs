// What every example gives for a few photos. A change in the engine that moves
// a result shows up as a difference in golden.json.
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { compile } from './engine.js';

const at = (p) => new URL(p, import.meta.url);
const PHOTOS = {
  unknown: {},
  day: { iso: 100, aperture: 8, shutter: 0.004, focalLength: 35, camera: 'SONY ILCE-7M4', lens: 'FE 35mm F1.8', width: 7008, height: 4672, raw: true },
  night: { iso: 12800, aperture: 1.8, shutter: 0.04, focalLength: 85, camera: 'FUJIFILM X-T30', raw: false },
};
const load = (p) => { try { return readFileSync(at(`../examples/${p}`), 'utf8'); } catch { return null; } };

export function golden() {
  const out = {};
  for (const file of readdirSync(at('../examples'), { recursive: true }).map((f) => f.replaceAll('\\', '/')).filter((f) => f.endsWith('.yaml') && !load(f).includes('kind: Pipeline')).sort()) {
    const { preset, errors } = compile(load(file), { file, load });
    if (!preset) throw new Error(`${file}: ${errors[0].message}`);
    out[file] = Object.fromEntries(Object.entries(PHOTOS).map(([name, photo]) => {
      const { look, shape, errors: problems } = preset.render({ photo });
      if (!look) throw new Error(`${file}: ${problems[0].message}`);
      return [name, { ...Object.fromEntries(Object.entries(look).filter(([, v]) => v)), ...(shape && { shape }) }];
    }));
  }
  return out;
}
if (process.argv.includes('--write')) writeFileSync(at('golden.json'), `${JSON.stringify(golden(), null, 1)}\n`);
