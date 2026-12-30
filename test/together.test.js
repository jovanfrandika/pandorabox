// Kelvin, film looks, blends and RAW photos in one pipeline, and in its manifest.
import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { applyJob, readManifest, readPipeline, updatePipeline, writeManifest } from './engine.js';
import { file } from './kit.js';
import { ALL, bin, root } from './made.mjs';

const example = (p) => readFileSync(join(root, 'examples', p), 'utf8');
const FILES = {
  'lamp.yaml': file('process: 2\nvalues:\n  light: { default: 3200, min: 2000, max: 12000 }\nlook:\n  kelvin: = values.light\n', 'lamp'),
  ...Object.fromEntries(['film/neon.yaml', 'film/grit.yaml', 'masks/lamplight.yaml'].map((p) => [basename(p), example(p)])),
  'old.yaml': file('look:\n  contrast: 20\n', 'old'),
};
const load = (p) => FILES[p] ?? null, on = (job, text = ALL) => applyJob(text, job, { photo: { width: 100, height: 80, raw: true }, load });
const made = (name) => readFileSync(new URL(`made/${name}.yaml`, import.meta.url), 'utf8');

test('Kelvin in a job, in its mask and in the mask of a blend', () => {
  assert.deepEqual(readPipeline(ALL, { load }).errors, []);
  const lamp = on('lamp');
  assert.deepEqual([lamp.errors, lamp.look.kelvin, lamp.masks[0].look.kelvin], [[], 3200, 4000]);
  assert.ok(!('kelvin' in on('film').look), 'only where a file has it');
  assert.equal(on('both').masks.length, 1, 'of which only the shape counts');
  // A file for process 1 beside one with Kelvin: a pipeline draws all with process 2.
  assert.equal(on('lamp', ALL.replace('lamp.yaml, lamplight.yaml', 'old.yaml, lamp.yaml')).look.kelvin, 3200);
  const text = updatePipeline(ALL, 'lamp', { use: 0, values: { light: 9000 } }, { load });
  assert.equal(on('lamp', text).look.kelvin, 9000);
  assert.equal(updatePipeline(ALL, 'lamp', { use: 0, values: { light: 12001 } }, { load }), null);
});

test('a manifest holds all of it, and `develop` only for RAW', () => {
  for (const [name, develop] of [['all', undefined], ['raw-all', 2]]) {
    const { manifest: m, errors } = readManifest(made(name));
    assert.deepEqual([errors, m.develop], [[], develop], name);
    assert.deepEqual(m.jobs.map((j) => [j.name, j.from, j.blend?.with]), [['lamp', undefined, undefined], ['film', undefined, undefined], ['grey', null, undefined], ['both', 'film', 'grey'], ['end', undefined, null]]);
    assert.deepEqual([m.jobs[0].look.kelvin, m.jobs[0].masks[0].look.kelvin], [4300, 4000]);
    assert.ok(!('look' in m.jobs[3].blend.mask), 'the look of that mask does nothing');
  }
  const { manifest } = readManifest(made('raw-all')), wrong = (more) => { const r = writeManifest({ ...manifest, ...more }); assert.equal(r.text, null, JSON.stringify(more).slice(0, 80)); return r.errors[0].message; };
  const jobs = (change) => { const l = structuredClone(manifest.jobs); change(l); return { jobs: l }; };
  assert.match(wrong({ develop: 3 }), /./); assert.match(wrong({ process: 1, develop: undefined }), /process: 2/);
  assert.match(wrong(jobs((l) => { l[0].look.kelvin = 1999; })), /goes from 2000 to 12000/);
  for (const amount of [-1, 101, 256, 300, 50.5, NaN, '50', null]) assert.match(wrong(jobs((l) => { l[3].blend.amount = amount; })), /./, String(amount));
  for (const name of ['end', 'both', 'none', 5, {}]) assert.match(wrong(jobs((l) => { l[3].blend.with = name; })), /./, String(name));
  assert.match(wrong(jobs((l) => { l[3].from = 'end'; })), /no job "end" before this one/);
});

test('the terminal makes RAW pictures of a pipeline again, and never in the other light unsaid', () => {
  const dir = mkdtempSync(join(tmpdir(), 'pandorabox-')), run = (...args) => spawnSync(bin, args, { cwd: dir, encoding: 'utf8' });
  try {
    copyFileSync(join(root, 'rust/crates/cli/tests/app/raw.dng'), join(dir, 'raw.dng'));
    for (const [f, t] of Object.entries({ ...FILES, 'all.yaml': ALL })) writeFileSync(join(dir, f), t);
    const r = run('run', 'all.yaml', 'raw.dng', '-o', '.', '--manifests', '--store-manifest'); assert.equal(r.status, 0, r.stderr);
    const text = readFileSync(join(dir, 'raw-all.yaml'), 'utf8');
    assert.match(text, /\n {2}process: 2\n {2}develop: 2\n/);
    for (const f of ['raw-all.yaml', 'raw-all.png']) assert.match(run('reproduce', f, 'raw.dng').stdout, /same/, f);
    writeFileSync(join(dir, 'before.yaml'), text.replace('  develop: 2\n', ''));
    const before = run('reproduce', 'before.yaml', 'raw.dng'); assert.equal(before.status, 1); assert.match(before.stderr, /Not the same picture/);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
