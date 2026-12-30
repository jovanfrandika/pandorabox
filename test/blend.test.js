import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { LIMITS, applyJob, readManifest, readPipeline, updatePipeline, writeManifest } from './engine.js';
import { file } from './kit.js';
import { bin, root } from './made.mjs';

const pipe = (spec) => file(spec, 'pipe', 'Pipeline');
const FILES = {
  'light.yaml': file('process: 2\nvalues:\n  light: { default: 40, min: -100 }\nlook:\n  exposure: = values.light\n', 'light'),
  'plain.yaml': file('process: 2\nlook: {}\n', 'plain'),
  'mono.yaml': file('process: 2\nlook:\n  saturation: -100\n', 'mono'),
  'half.yaml': file('crop: { to: [100%, 50%] }\n', 'half', 'Geometry'),
  'sky.yaml': file('values:\n  end: 40\nlinear: { from: [50%, 0%], to: [50%, = values.end] }\nlook:\n  exposure: -30\n', 'sky', 'Mask'),
};
const load = (p) => FILES[p] ?? null, read = (spec) => readPipeline(pipe(spec), { file: 'pipe.yaml', load });
const TWO = '  bright: { use: [light.yaml] }\n  dark: { use: [{ file: light.yaml, values: { light: -40 } }] }\n';
const both = (blend, more = '') => `jobs:\n${TWO}  both: { from: bright, blend: ${blend}${more} }\n`;
const says = (spec, message, line = 4) => {
  const { pipeline, errors: [e] } = read(spec);
  assert.equal(pipeline, null, spec);
  assert.match(e.message, message);
  assert.deepEqual([e.file, e.line], ['pipe.yaml', line + 5]);
};

test('a blend as plain data', () => {
  const { pipeline, errors, skipped } = read(both('{ with: dark, amount: 60, mask: { file: sky.yaml, values: { end: 50 } } }'));
  assert.deepEqual([errors, skipped], [[], []]);
  assert.deepEqual(pipeline.jobs[2], { name: 'both', from: 'bright', off: false, when: false, use: [], blend: { with: 'dark', amount: 60, mask: { file: 'sky.yaml', values: { end: 50 } } }, at: { line: 9, column: 5 } });
  assert.ok(!('blend' in pipeline.jobs[0]));
  assert.deepEqual(pipeline.outputs.map((o) => o.name), ['both'], 'both pictures are used, so only the blend is an end');
  assert.deepEqual(read(both('{ with: null, mask: sky.yaml }')).pipeline.jobs[2].blend, { with: null, amount: 100, mask: { file: 'sky.yaml', values: {} } });
  // What only the picture on top needs is needed too.
  const more = read(`${both('{ with: dark, amount: 5 }')}  spare: { use: [mono.yaml] }\noutputs:\n  x: { from: both }\n`);
  assert.deepEqual(more.skipped.map((e) => e.message), ['No output needs "spare", so it is skipped.']);
});

test('mistakes in a blend say where they are', () => {
  says(both('{ with: drk, amount: 5 }'), /no job "drk"\. Did you mean "dark"/);
  says(both('{ amount: 5 }'), /needs "with"/);
  says(both('{ with: dark }'), /needs an "amount" from 0 to 100, a "mask", or both/);
  says(both('{ with: bright, amount: 5 }'), /the same one/);
  says(`jobs:\n${TWO}  both: { blend: { with: null, amount: 5 } }\n`, /the same one/);
  says(both('{ with: dark, amount: 5 }', ', use: [mono.yaml]'), /"use" or "blend", not both/);
  for (const amount of ['101', '-1', '5.5', '= 5', 'lots', '[5]', '~', '1e999']) says(both(`{ with: dark, amount: ${amount} }`), /whole number from 0 to 100/);
  says(both('{ with: dark, amount: 5, mode: screen }'), /no "mode"/);
  says(both('[dark]'), /"blend"/);
  says(both('{ with: [dark], amount: 5 }'), /no job ""/);
  says(both('{ with: dark, mask: none.yaml }'), /Cannot find "none\.yaml"/);
  says(both('{ with: dark, mask: ../sky.yaml }'), /same folder or project/);
  says(both('{ with: dark, mask: mono.yaml }'), /mono\.yaml: the mask of a blend is a file of "kind: Mask"/);
  says(both('{ with: dark, mask: half.yaml }'), /kind: Mask/);
  says(both('{ with: dark, mask: { file: sky.yaml, values: { ende: 5 } } }'), /sky\.yaml: This preset has no value "ende"/);
});

test('a circle through a blend is found', () => {
  says('jobs:\n  a: { from: b, use: [mono.yaml] }\n  b: { blend: { with: a, amount: 5 } }\n', /"a" builds on itself/, 2);
  says('jobs:\n  a: { blend: { with: a, amount: 5 } }\n', /"a" builds on itself/, 2);
  says('jobs:\n  start: { from: c, use: [mono.yaml] }\n  a: { use: [mono.yaml] }\n  b: { from: a, blend: { with: d, amount: 5 } }\n  c: { from: a, blend: { with: b, amount: 5 } }\n  d: { from: c, use: [mono.yaml] }\n', /"b" builds on itself/, 4);
});

test('a pipeline made to cost time or memory', () => {
  const many = (n) => `jobs:\n  j0: { use: [mono.yaml] }\n${Array.from({ length: n }, (_, i) => `  j${i + 1}: { from: j${i}, blend: { with: ${i ? `j${i - 1}` : 'null'}, amount: 50 } }\n`).join('')}`;
  assert.deepEqual(read(many(LIMITS.blends)).errors, []);
  says(many(LIMITS.blends + 1), /at most 8 jobs with "blend"/, LIMITS.blends + 3);
  // The paths double with every blend; the jobs do not.
  const start = performance.now();
  for (let i = 0; i < 20; i++) read(many(LIMITS.blends));
  assert.ok(performance.now() - start < 2000);
});

test('the mask of a blend for one picture', () => {
  const text = pipe(both('{ with: dark, mask: sky.yaml }', ', when: = photo.height > photo.width')), r = applyJob(text, 'both', { photo: { width: 10, height: 20 }, load });
  assert.deepEqual([r.runs, r.errors, r.masks.length, r.masks[0].shape.to], [true, [], 1, [50, 40]]);
  assert.equal(applyJob(text, 'both', { photo: { width: 20, height: 10 }, load }).runs, false);
  assert.deepEqual(applyJob(pipe(both('{ with: dark, amount: 5 }')), 'both', { load }).masks, []);
});

test('a blend changed in the text, the rest left as it was', () => {
  const text = pipe(`jobs:\n${TWO}  both: # one of two\n    from: bright\n    blend:\n      with: dark # the sky\n      amount: 60\n  end: { from: both, use: [mono.yaml] }\n`), set = (job, changes, t = text) => updatePipeline(t, job, changes, { load });
  assert.equal(set('both', { amount: 25 }), text.replace('60', '25'));
  assert.equal(set('both', { with: null }), text.replace('with: dark', 'with: null'));
  assert.equal(set('both', { from: 'dark', with: 'bright' }), text.replace('from: bright', 'from: dark').replace('with: dark', 'with: bright'), 'swapped in one go');
  const masked = set('both', { mask: 'sky.yaml' });
  assert.equal(masked, text.replace('amount: 60\n', 'amount: 60\n        mask: sky.yaml\n'));
  assert.equal(set('both', { mask: null }, masked), text);
  assert.equal(set('both', { mask: null }, masked.replace('        amount: 60\n', '')).includes('amount: 100'), true, 'one of the two stays');
  const added = set('mix', { add: { from: 'end', with: 'dark', amount: 50 } });
  assert.equal(added, `${text.trimEnd()}\n    mix: { from: end, blend: { with: dark, amount: 50 } }\n`);
  assert.equal(set('mix', { add: { from: null, with: 'dark', amount: 50 } }), `${text.trimEnd()}\n    mix: { blend: { with: dark, amount: 50 } }\n`);
  // What needed the job gets what it started from.
  assert.equal(set('dark', { remove: true }), text.replace(/    dark: .*\n/, '').replace('with: dark', 'with: null'));
  assert.equal(set('both', { remove: true }), text.replace(/    both: [\s\S]*amount: 60\n/, '').replace('from: both', 'from: bright'));
  for (const [job, changes] of [['both', { with: 'bright' }], ['both', { with: 'end' }], ['both', { with: 'none' }], ['both', { amount: 101 }], ['both', { amount: '5' }], ['both', { mask: 'mono.yaml' }], ['both', { mask: 'none.yaml' }], ['end', { amount: 5 }], ['end', { with: 'dark' }], ['mix', { add: { from: 'dark', with: 'dark', amount: 5 } }], ['mix', { add: { from: 'dark', with: 'both' } }]]) assert.equal(set(job, changes), null, JSON.stringify([job, changes]));
});

test('run and reproduce put two pictures together', () => {
  const dir = mkdtempSync(join(tmpdir(), 'pandorabox-')), run = (...args) => spawnSync(bin, args, { cwd: dir, encoding: 'utf8' });
  const bytes = (f) => readFileSync(join(dir, f)), write = (f, t) => writeFileSync(join(dir, f), t);
  const ok = (r) => { assert.equal(r.status, 0, r.stderr); return r.stdout; };
  const same = (a, b, why) => assert.ok(a.equals(b), why); // a list of all bytes that differ would not fit in memory
  const make = (text) => { write('pipe.yaml', pipe(text)); return run('run', 'pipe.yaml', 'p.jpg', '-o', 'out'); };
  try {
    copyFileSync(join(root, 'rust/crates/cli/tests/app/phone.jpg'), join(dir, 'p.jpg')); // 160 x 240
    mkdirSync(join(dir, 'out'));
    mkdirSync(join(dir, 'kept'));
    for (const [f, t] of Object.entries(FILES)) write(f, t);
    const out = '  a: { from: only-bright, format: png, bits: 16 }\n  b: { from: only-dark, format: png, bits: 16 }\n  plain: { from: bright, format: png, bits: 16 }\n  x: { from: both, format: png, bits: 16 }\n', own = '  only-bright: { from: bright, use: [plain.yaml] }\n  only-dark: { from: dark, use: [plain.yaml] }\n', all = (blend, more) => `${both(blend, more)}${own}outputs:\n${out}`; // a blend is a step, so it is compared with one that does nothing
    ok(make(all('{ with: dark, amount: 0 }')));
    same(bytes('out/p-x.png'), bytes('out/p-a.png'), 'nothing of it');
    ok(make(all('{ with: dark, amount: 100 }')));
    same(bytes('out/p-x.png'), bytes('out/p-b.png'), 'all of it');
    assert.match(ok(make(all('{ with: dark, amount: 100 }', ', off: true'))), /both: off for this picture/);
    same(bytes('out/p-x.png'), bytes('out/p-plain.png'), 'off: what it started from');
    ok(make(all('{ with: dark, amount: 50 }')));
    const half = bytes('out/p-x.png');
    assert.ok(!half.equals(bytes('out/p-a.png')));
    ok(make(all('{ with: dark, amount: 50 }').replace('from: bright, blend: { with: dark', 'from: dark, blend: { with: bright')));
    same(bytes('out/p-x.png'), half, 'half and half is the same from both sides');
    // The order in the file does not matter.
    ok(make(`jobs:\n  both: { from: bright, blend: { with: dark, amount: 50 } }\n${TWO}${own}outputs:\n${out}`));
    same(bytes('out/p-x.png'), half);

    // A picture from a job that is off, the photo itself, a blend on a blend, and one that is off on top of all.
    write('big.yaml', pipe(`jobs:\n  end: { from: more, use: [half.yaml, mono.yaml] }\n  more: { from: both, blend: { with: null, mask: { file: sky.yaml, values: { end: 80 } } } }\n  both: { from: bright, blend: { with: skip, amount: 70, mask: sky.yaml } }\n  skip: { from: dark, when: false, use: [mono.yaml] }\n${TWO}  never: { from: end, off: true, blend: { with: skip, amount: 50 } }\noutputs:\n  one: { from: never, longSide: 100 }\n  two: { from: more, format: png }\n`));
    ok(run('check', 'big.yaml'));
    assert.match(ok(run('run', 'big.yaml', 'p.jpg', '-o', 'kept', '--manifests', '--store-manifest')), /p-one\.jpg: 100 x 75/);
    for (const [m, ext] of [['one', 'jpg'], ['two', 'png']]) {
      assert.match(ok(run('reproduce', `kept/p-${m}.yaml`, 'p.jpg')), /same/);
      assert.match(ok(run('reproduce', `kept/p-${m}.${ext}`, 'p.jpg')), /same/);
    }
    const text = bytes('kept/p-one.yaml').toString(), { manifest } = readManifest(text);
    assert.deepEqual(manifest.jobs.map((j) => [j.name, j.from, j.blend?.with, j.blend?.amount]), [['bright', undefined, undefined, undefined], ['dark', null, undefined, undefined], ['both', 'bright', 'dark', 70], ['more', undefined, null, 100], ['end', undefined, undefined, undefined]]);
    assert.deepEqual(manifest.files.map((f) => f.file).sort(), ['big.yaml', 'half.yaml', 'light.yaml', 'mono.yaml', 'sky.yaml']);
    assert.deepEqual(readManifest(writeManifest(manifest).text).manifest, manifest);
    write('changed.yaml', text.replace('amount: 70', 'amount: 60'));
    assert.match(run('reproduce', 'changed.yaml', 'p.jpg').stderr, /Not the same picture/);
    ok(run('run', 'big.yaml', 'p.jpg', '-o', 'out', '--only', 'more'));

    // Two sizes, which only the photo can tell.
    write('sizes.yaml', pipe(`jobs:\n${TWO}  cut: { from: dark, use: [half.yaml] }\n  both: { from: bright, blend: { with: cut, amount: 50 } }\n`));
    ok(run('check', 'sizes.yaml'));
    const r = run('run', 'sizes.yaml', 'p.jpg', '-o', 'out');
    assert.equal(r.status, 1);
    assert.match(r.stderr, /both: A blend needs two pictures of the same size, but these are 160 x 240 and 160 x 120/);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
