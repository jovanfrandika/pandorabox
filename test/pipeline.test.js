import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { LIMITS, applyJob, readManifest, readPipeline, updatePipeline, writeManifest } from './engine.js';
import { file } from './kit.js';
import { bin, root } from './made.mjs';

const pipe = (spec) => file(spec, 'pipe', 'Pipeline');
const FILES = {
  'film.yaml': file('process: 2\nvalues:\n  strength: 10\nlook:\n  contrast: = values.strength\n  exposure: 20\n', 'film'),
  'mono.yaml': file('process: 2\nlook:\n  saturation: -100\n', 'mono'),
  'old.yaml': file('look:\n  exposure: 10\n', 'old'),
  'tall.yaml': file('turn: = if(photo.height > photo.width, 90, 0)\n', 'tall', 'Geometry'),
  'half.yaml': file('crop: { to: [100%, 50%] }\n', 'half', 'Geometry'),
  'sky.yaml': file('process: 2\nlinear: { from: [50%, 0%], to: [50%, 40%] }\nlook:\n  exposure: -30\n', 'sky', 'Mask'),
};
const load = (p) => FILES[p] ?? null, read = (spec) => readPipeline(pipe(spec), { file: 'pipe.yaml', load });
const says = (spec, message, line) => {
  const { pipeline, errors: [e] } = read(spec);
  assert.equal(pipeline, null, spec);
  assert.match(e.message, message);
  if (line) assert.deepEqual([e.file, e.line], ['pipe.yaml', line + 5]);
};

test('a pipeline as plain data', () => {
  const { pipeline, errors, skipped } = read('jobs:\n  end:\n    from: base\n    when: = photo.width > 10\n    use: [mono.yaml]\n  base:\n    use: [{ file: film.yaml, values: { strength: 40 } }]\n  spare:\n    use: [old.yaml]\noutputs:\n  web: { from: end, longSide: 100 }\n'.replace('photo.width >', '(photo.width ?? 0) >'));
  assert.deepEqual(errors, []);
  assert.deepEqual(pipeline.jobs.map((j) => [j.name, j.from, j.when, j.use.map((u) => u.file)]), [['end', 'base', true, ['mono.yaml']], ['base', null, false, ['film.yaml']], ['spare', null, false, ['old.yaml']]]);
  assert.deepEqual(pipeline.jobs[1].use[0].values, { strength: 40 });
  assert.deepEqual(pipeline.outputs, [{ name: 'web', from: 'end', format: 'jpeg', quality: 90, colours: null, bits: 8, keep: 'nothing', longSide: 100 }]);
  assert.match(skipped[0].message, /No output needs "spare"/);
  // Without outputs: the ends.
  assert.deepEqual(read('jobs:\n  a: { use: [film.yaml] }\n  b: { from: a, use: [mono.yaml] }\n  c: { from: a, use: [old.yaml] }\n').pipeline.outputs.map((o) => o.name), ['b', 'c']);
});

test('mistakes in a pipeline say where they are', () => {
  says('jobs:\n', /needs "jobs"/);
  says('jobs:\n  a: { use: [] }\n', /needs "use"/, 2);
  says('jobs:\n  a: { use: [film.yaml], fro: b }\n', /no "fro"\. Did you mean "from"/, 2);
  says('jobs:\n  base: { use: [film.yaml] }\n  b: { from: bse, use: [film.yaml] }\n', /no job "bse"\. Did you mean "base"/, 3);
  says('jobs:\n  a: { from: a, use: [film.yaml] }\n', /"a" builds on itself/, 2);
  says('jobs:\n  a: { from: b, use: [film.yaml] }\n  b: { from: c, use: [film.yaml] }\n  c: { from: b, use: [film.yaml] }\n', /"b" builds on itself/, 3);
  says('jobs:\n  Big Job: { use: [film.yaml] }\n', /like "big-job"/, 2);
  says('jobs:\n  a: { use: [../film.yaml] }\n', /same folder or project/, 2);
  says('jobs:\n  a: { use: [none.yaml] }\n', /Cannot find "none\.yaml"/, 2);
  says('jobs:\n  a: { when: = photo.raw, use: [film.yaml] }\n', /fallback/, 2);
  says('jobs:\n  a: { when: 5, use: [film.yaml] }\n', /true or false/, 2);
  says('jobs:\n  a: { use: [{ file: film.yaml, values: { strenth: 5 } }] }\n', /film\.yaml: This preset has no value "strenth"/, 2);
  says('jobs:\n  a: { use: [film.yaml, film.yaml] }\n', /already the name/);
  says('jobs:\n  a: { use: [film.yaml] }\noutputs:\n  x: {}\n', /needs "from"/, 4);
  for (const [bad, message] of [['format: gif', /jpeg, png/], ['quality: 0', /1 to 100/], ['bits: 16', /16 for a PNG/], ['format: png, quality: 5', /Only a JPEG/], ['longSide: 1.5', /whole number/], ['colours: cmyk', /srgb, p3/], ['keep: some', /no-location/]])
    says(`jobs:\n  a: { use: [film.yaml] }\noutputs:\n  x: { from: a, ${bad} }\n`, message, 4);
  says(`jobs:\n${Array.from({ length: LIMITS.jobs + 1 }, (_, i) => `  j${i}: { use: [film.yaml] }\n`).join('')}`, /at most 20 jobs/);
  const inside = readPipeline(pipe('jobs:\n  a: { use: [in.yaml] }\n'), { load: () => pipe('jobs: {}\n') });
  assert.match(inside.errors[0].message, /cannot use another pipeline/);
  const broken = readPipeline(pipe('jobs:\n  a: { use: [bad.yaml] }\n'), { load: () => file('look:\n  contrst: 1\n') });
  assert.deepEqual([broken.errors[0].file, broken.errors[0].line], ['bad.yaml', 7]);
});

test('run: the pictures, their manifests, and one job at a time', () => {
  const dir = mkdtempSync(join(tmpdir(), 'pandorabox-')), run = (...args) => spawnSync(bin, args, { cwd: dir, encoding: 'utf8' });
  const bytes = (f) => readFileSync(join(dir, f)), write = (f, t) => writeFileSync(join(dir, f), t);
  const ok = (r) => { assert.equal(r.status, 0, r.stderr); return r.stdout; };
  try {
    copyFileSync(join(root, 'rust/crates/cli/tests/app/phone.jpg'), join(dir, 'p.jpg')); // 160 x 240
    mkdirSync(join(dir, 'out'));
    for (const [f, t] of Object.entries(FILES)) write(f, t);
    const base = '  base:\n    use: [{ file: film.yaml, values: { strength: 40 } }, sky.yaml]\n';
    write('one.yaml', pipe(`jobs:\n${base}outputs:\n  one: { from: base, format: png, bits: 16 }\n`));
    ok(run('run', 'one.yaml', 'p.jpg', '-o', 'out'));
    ok(run('apply', 'p.jpg', 'film.yaml', 'sky.yaml', '--set', 'film.strength=40', '--bits', '16', '-o', 'same.png'));
    assert.deepEqual(bytes('out/p-one.png'), bytes('same.png'), 'one job is what apply does');

    // The crop leaves 160 x 120: only then the photo is not tall, so "tall" sees the new size.
    write('pipe.yaml', pipe(`jobs:\n  end:\n    from: off\n    use: [tall.yaml, mono.yaml]\n  off: { from: cut, when: = photo.height > photo.width, use: [old.yaml] }\n  cut: { from: base, use: [half.yaml] }\n${base}  first: { from: base, use: [tall.yaml] }\n  spare: { use: [old.yaml] }\noutputs:\n  web: { from: end, longSide: 80, quality: 70 }\n  first: { from: first, format: png }\n`));
    assert.match(run('check', 'pipe.yaml').stderr, /pipe\.yaml:\d+:5 {2}No output needs "spare"/);
    const out = ok(run('run', 'pipe.yaml', 'p.jpg', '-o', 'out', '--manifests'));
    assert.match(out, /off: off for this picture/);
    assert.match(out, /p-web\.jpg: 80 x 60,/);
    assert.match(out, /p-first\.png: 240 x 160,/);
    assert.ok(!out.includes('spare') && !existsSync(join(dir, 'out/p-spare.jpg')));
    for (const m of ['web', 'first']) assert.match(ok(run('reproduce', `out/p-${m}.yaml`, 'p.jpg')), /to the last byte/);

    const text = bytes('out/p-web.yaml').toString(), { manifest } = readManifest(text);
    assert.deepEqual(manifest.jobs.map((j) => j.name), ['base', 'cut', 'end']);
    assert.equal(manifest.jobs[0].look.contrast, 40);
    assert.equal(manifest.jobs[0].masks[0].name, 'sky');
    assert.deepEqual(manifest.jobs[1].geometry, { crop: [0, 0, 100, 50] });
    assert.equal(manifest.output.longSide, 80);
    assert.deepEqual(readManifest(writeManifest(manifest).text).manifest, manifest);
    write('changed.yaml', text.replace('contrast: 40', 'contrast: 41'));
    assert.match(run('reproduce', 'changed.yaml', 'p.jpg').stderr, /Not the same picture/);
    assert.match(readManifest(text.replace('  jobs:', '  look: {}\n  jobs:')).errors[0].message, /With "jobs"/);
    assert.match(readManifest(text.replace('process: 2', 'process: 1')).errors[0].message, /process: 2/);

    // Every job off: the photo itself, and that can be made again too.
    write('none.yaml', pipe('jobs:\n  a: { when: false, use: [film.yaml] }\n'));
    ok(run('run', 'none.yaml', 'p.jpg', '-o', 'out', '--manifests'));
    assert.match(ok(run('reproduce', 'out/p-a.yaml', 'p.jpg')), /to the last byte/);

    assert.match(run('run', 'pipe.yaml', 'p.jpg', '-o', 'out', '--manifests').stderr, /already there/);
    assert.match(ok(run('run', 'pipe.yaml', 'p.jpg', '-o', 'out', '--only', 'cut')), /p-cut\.jpg: 160 x 120/);
    assert.match(run('run', 'pipe.yaml', 'p.jpg', '-o', 'out', '--only', 'nope').stderr, /no job "nope"\. Use one of: end,/);
    assert.match(run('run', 'pipe.yaml', 'p.jpg', '-o', 'nowhere').stderr, /not a folder/);
    assert.equal(run('run', 'pipe.yaml', 'p.jpg').status, 2);
    assert.match(run('apply', 'p.jpg', 'pipe.yaml', '-o', 'x.jpg').stderr, /pandorabox run/);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('one job changed in the text, the rest left as it was', () => {
  const text = pipe('jobs:\n  base: # the start\n    use:\n      - file: film.yaml   # my film\n        values:\n          strength: 40\n      - sky.yaml\n  end: { from: base, when: = photo.iso > 5, use: [film.yaml] } # last\n').replaceAll('\n', '\r\n');
  const set = (job, changes, t = text) => updatePipeline(t, job, changes, { load });
  assert.equal(set('base', { use: 0, values: { strength: 12 } }), text.replace('strength: 40', 'strength: 12'));
  assert.equal(set('end', { use: 0, values: { strength: 12.5 } }), text.replace('use: [film.yaml]', 'use: [{ file: film.yaml, values: { strength: 12.5 } }]'));
  assert.equal(set('end', { off: true }), text.replace('{ from: base', '{ off: true, from: base'));
  assert.equal(set('end', { off: false }, set('end', { off: true })), text.replace('{ from: base', '{ off: false, from: base'));
  assert.equal(set('end', { from: null }), text.replace('from: base', 'from: null'));
  assert.equal(set('end', { from: 'base', off: false }), text, 'nothing to change');
  const off = set('base', { off: true });
  assert.ok(off.includes('# my film') && off.includes('# last'));
  assert.equal(readPipeline(off, { load }).pipeline.jobs[0].off, true);
  // A value the item has no place for yet.
  const bare = pipe('jobs:\n  base:\n    use:\n      - file: film.yaml\n');
  assert.equal(set('base', { use: 0, values: { strength: 7 } }, bare), pipe('jobs:\n  base:\n    use:\n      - file: film.yaml\n        values:\n          strength: 7\n').trimEnd() + '\n');
  // Refused: no change is better than a wrong one.
  for (const [job, changes] of [['base', { from: 'end' }], ['base', { from: 'none' }], ['none', { off: true }], ['base', { use: 1, values: { strength: 5 } }], ['base', { use: 9, values: { strength: 5 } }], ['base', { use: 0, values: { strength: 500 } }], ['base', { off: 'yes' }]]) assert.equal(set(job, changes), null, JSON.stringify([job, changes]));
  assert.equal(set('base', { off: true }, 'nonsense'), null);
});

test('one job on the picture it starts from', () => {
  const text = pipe('jobs:\n  a: { use: [{ file: film.yaml, values: { strength: 30 } }, tall.yaml, sky.yaml], when: = photo.height > photo.width }\n  b: { off: true, use: [old.yaml] }\n');
  const run = (job, photo) => applyJob(text, job, { photo, load });
  const tall = run('a', { width: 10, height: 20 });
  assert.deepEqual([tall.runs, tall.look.contrast, tall.look.geometry, tall.masks[0].name, tall.errors], [true, 30, { turn: 90 }, 'sky', []]);
  assert.equal(run('a', { width: 20, height: 10 }).runs, false);
  assert.equal(run('b', { width: 10, height: 20 }).runs, false);
  assert.match(run('c').errors[0].message, /no such job/);
  assert.equal(applyJob('nonsense', 'a').look, null);
});

test('jobs and outputs come and go in the text', () => {
  const text = pipe('jobs:\n  base: # my film\n    use:\n      - film.yaml\n  mid:\n    from: base\n    use: [mono.yaml] # grey\n\n  # the last\n  end: { from: mid, use: [half.yaml] }\noutputs:\n  web: { from: end }\n  big: { from: mid, format: png }\n');
  const set = (job, changes, t = text) => updatePipeline(t, job, changes, { load });
  assert.equal(set('new', { add: { from: 'base', file: 'old.yaml' } }), text.replace('  outputs:', '    new: { from: base, use: [old.yaml] }\n  outputs:'));
  assert.equal(set('new', { add: { from: null, file: 'old.yaml' } }), text.replace('  outputs:', '    new: { use: [old.yaml] }\n  outputs:'));
  assert.equal(set('mid', { remove: true }), text.replace(/    mid:\n.*\n.*grey\n/, '').replaceAll('from: mid', 'from: base'));
  assert.equal(set('end', { remove: true }), text.replace(/    end: .*\n/, '').replace('from: end', 'from: mid'));
  assert.equal(set('base', { remove: true }), text.replace(/    base: .*\n.*\n.*\n/, '').replace('from: base', 'from: null'));
  assert.equal(set('base', { output: 'film' }), text.trimEnd() + '\n    film: { from: base }\n');
  assert.equal(set('mid', { removeOutput: 'big' }), text.replace(/    big: .*\n/, ''));
  // In brackets, and without outputs.
  const flow = pipe('jobs: { a: { use: [film.yaml] }, b: { from: a, use: [mono.yaml] }, c: { from: b, use: [old.yaml] } }\n');
  assert.equal(set('b', { remove: true }, flow), flow.replace('b: { from: a, use: [mono.yaml] }, ', '').replace('from: b', 'from: a'));
  assert.equal(set('c', { remove: true }, flow), flow.replace(', c: { from: b, use: [old.yaml] }', ''));
  // Refused.
  for (const [job, changes, t] of [['base', { add: { from: null, file: 'old.yaml' } }], ['New Job', { add: { from: null, file: 'old.yaml' } }], ['x', { add: { from: 'none', file: 'old.yaml' } }], ['x', { add: { from: null, file: 'none.yaml' } }], ['none', { remove: true }], ['none', { output: 'x' }], ['mid', { output: 'web' }], ['end', { removeOutput: 'big' }], ['a', { output: 'x' }, flow],
    ['a', { remove: true }, pipe('jobs:\n  a: { use: [film.yaml] }\n')], ['a', { remove: true }, pipe('jobs:\n  a: { use: [film.yaml] }\n  b: { use: [old.yaml] }\noutputs:\n  x: { from: a }\n')]]) assert.equal(set(job, changes, t), null, JSON.stringify([job, changes]));
});
