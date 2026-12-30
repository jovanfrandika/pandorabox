import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { file } from './kit.js';

const root = fileURLToPath(new URL('..', import.meta.url)), app = join(root, 'rust/crates/cli/tests/app');
const bin = process.env.BIN ?? join(root, 'rust/target/release/pandorabox');

test('apply: a photo and Pandora files in, a new photo out', () => {
  const dir = mkdtempSync(join(tmpdir(), 'pandorabox-'));
  const run = (...args) => spawnSync(bin, args, { cwd: dir, encoding: 'utf8' });
  try {
    copyFileSync(join(app, 'phone.jpg'), join(dir, 'in.jpg'));
    writeFileSync(join(dir, 'look.yaml'), file('values:\n  much: 10\nlook:\n  exposure: = if(photo.height > photo.width, values.much, 1 / 0)\n'));
    writeFileSync(join(dir, 'sky.yaml'), file('linear:\n  from: [50%, 0%]\n  to: [50%, 40%]\nlook:\n  exposure: -30\n', 'sky', 'Mask'));
    const all = ['apply', 'in.jpg', 'look.yaml', 'sky.yaml'];
    let r = run(...all, '-o', 'out.jpg', '--set', 'test.much=20');
    assert.equal(r.status, 0, r.stderr);
    assert.match(r.stdout, /^out\.jpg: 160 x 240/, 'turned upright');
    assert.deepEqual([...readFileSync(join(dir, 'out.jpg')).subarray(0, 3)], [0xff, 0xd8, 0xff]);
    assert.equal(run(...all, '-o', 'out.PNG').status, 0);
    assert.deepEqual([...readFileSync(join(dir, 'out.PNG')).subarray(0, 4)], [0x89, 0x50, 0x4e, 0x47]);
    const small = run(...all, '-o', 'small.jpg', '--quality', '20');
    assert.equal(small.status, 0);
    assert.ok(readFileSync(join(dir, 'small.jpg')).length < readFileSync(join(dir, 'out.jpg')).length / 2);

    const before = readFileSync(join(dir, 'in.jpg'));
    writeFileSync(join(dir, 'bad.yaml'), file('look:\n  contrats: 1\n'));
    writeFileSync(join(dir, 'text.jpg'), 'hello');
    for (const [args, status, message] of [
      [['apply'], 2, /Usage/], [['apply', 'in.jpg'], 2, /Usage/], [all, 2, /-o new\.jpg/],
      [[...all, '-o', 'no.gif'], 2, /\.jpg or \.png/], [[...all, '-o', './in.jpg'], 2, /one of the files you started with/],
      [[...all, '-o', 'no.jpg', '--quality', '0'], 2, /1 to 100/], [[...all, '-o', 'no.jpg', '--keep', 'x'], 2, /no-location/],
      [['apply', 'gone.jpg', 'look.yaml', '-o', 'no.jpg'], 2, /Cannot find gone\.jpg/], [['apply', 'in.jpg', 'gone.yaml', '-o', 'no.jpg'], 2, /Cannot find gone\.yaml/],
      [['apply', 'text.jpg', 'look.yaml', '-o', 'no.jpg'], 1, /JPEG, PNG or RAW/], [['apply', 'in.jpg', 'bad.yaml', '-o', 'no.jpg'], 1, /bad\.yaml:7:5 .*Did you mean "contrast"/],
      [[...all, '-o', 'nowhere/no.jpg'], 1, /Cannot write/],
    ]) { r = run(...args); assert.equal(r.status, status, args.join(' ')); assert.match(r.stderr, message); }
    assert.ok(!existsSync(join(dir, 'no.jpg')), 'nothing is written after a mistake');
    assert.deepEqual(readFileSync(join(dir, 'in.jpg')), before);
  } finally { rmSync(dir, { recursive: true }); }
});

test('RAW photos: the same commands, and what the camera wrote', () => {
  const dir = mkdtempSync(join(tmpdir(), 'pandorabox-'));
  const run = (...args) => spawnSync(bin, args, { cwd: dir, encoding: 'utf8' });
  try {
    copyFileSync(join(app, 'raw.dng'), join(dir, 'in.dng'));
    // Only a RAW photo from this camera gets through.
    const facts = 'if((photo.raw ?? false) && photo.iso >= 6400 && contains(photo.lens, "85mm") && (photo.width ?? 0) == 128, 20, 1 / 0)';
    writeFileSync(join(dir, 'new.yaml'), file(`process: 2\nlook:\n  exposure: = ${facts}\n  highlights: -50\n`, 'new'));
    writeFileSync(join(dir, 'old.yaml'), file(`look:\n  exposure: = ${facts}\n  highlights: -50\n  clarity: 20\n`, 'old'));
    for (const name of ['new', 'old']) {
      let r = run('apply', 'in.dng', `${name}.yaml`, '-o', `${name}.png`, '--manifest', `${name}-made.yaml`, '--keep', 'all');
      assert.equal(r.status, 0, r.stderr);
      assert.match(r.stdout, /: 128 x 64/);
      assert.equal(r.stderr, '');
      assert.match(readFileSync(join(dir, `${name}-made.yaml`), 'utf8'), /iso: 6400/);
      r = run('reproduce', `${name}-made.yaml`, 'in.dng');
      assert.match(r.stdout, /The same file, to the last byte/, r.stderr);
    }
    // New edits say that they start from plain light. Without it, it is an edit from before: another picture.
    const made = readFileSync(join(dir, 'new-made.yaml'), 'utf8'); assert.match(made, /\n {2}develop: 2\n/);
    assert.doesNotMatch(readFileSync(join(dir, 'old-made.yaml'), 'utf8'), /develop/);
    writeFileSync(join(dir, 'before.yaml'), made.replace('  develop: 2\n', ''));
    assert.match(run('reproduce', 'before.yaml', 'in.dng').stderr, /Not the same picture/);
    writeFileSync(join(dir, 'plan.yaml'), made.replace('  develop: 2\n', '').replace(/ {4}(sha256|pixels): .*\n(?=( {4}pixels: .*\n)?$)/g, ''));
    assert.equal(run('reproduce', 'plan.yaml', 'in.dng', '-o', 'before.png', '--manifest', 'before-made.yaml', '--store-manifest').status, 0);
    assert.doesNotMatch(readFileSync(join(dir, 'before-made.yaml'), 'utf8'), /develop/);
    for (const m of ['before-made.yaml', 'before.png']) assert.equal(run('reproduce', m, 'in.dng').status, 0, m);
    // Also when it is stored in the photo.
    assert.equal(run('apply', 'in.dng', 'new.yaml', '-o', 'held.png', '--store-manifest').status, 0);
    assert.equal(run('reproduce', 'held.png', 'in.dng').status, 0);
    assert.ok(readFileSync(join(dir, 'held.png')).includes('develop: 2') && !readFileSync(join(dir, 'before.png')).includes('develop'));
    // It says nothing about other photos.
    copyFileSync(join(app, 'phone.jpg'), join(dir, 'in.jpg'));
    writeFileSync(join(dir, 'any.yaml'), file('process: 2\nlook:\n  exposure: 20\n', 'any'));
    assert.equal(run('apply', 'in.jpg', 'any.yaml', '-o', 'any.jpg', '--manifest', 'any-made.yaml').status, 0);
    assert.doesNotMatch(readFileSync(join(dir, 'any-made.yaml'), 'utf8'), /develop/);
    // More colours than sRGB has, unless something else is asked for.
    assert.match(readFileSync(join(dir, 'new-made.yaml'), 'utf8'), /colours: p3/);
    writeFileSync(join(dir, 'lift.yaml'), file('process: 2\nlook:\n  exposure: = if(photo.raw ?? false, 20, 0)\n', 'lift'));
    writeFileSync(join(dir, 'pipe.yaml'), file('jobs:\n  one:\n    when: = photo.raw ?? false\n    use: [lift.yaml]\n  two:\n    from: one\n    use: [lift.yaml]\noutputs:\n  a: { from: one, format: png }\n  b: { from: two, bits: 16, format: png }\n', 'pipe', 'Pipeline'));
    const r = run('run', 'pipe.yaml', 'in.dng', '-o', '.', '--manifests');
    assert.equal(r.status, 0, r.stderr);
    for (const n of ['a', 'b']) assert.match(readFileSync(join(dir, `in-${n}.yaml`), 'utf8'), /\n {2}develop: 2\n/);
    for (const n of ['a', 'b']) assert.match(run('reproduce', `in-${n}.yaml`, 'in.dng').stdout, /The same file, to the last byte/);
    // One job alone is the same as apply.
    assert.deepEqual(run('apply', 'in.dng', 'lift.yaml', '-o', 'c.png').status, 0);
    assert.deepEqual(readFileSync(join(dir, 'in-a.png')), readFileSync(join(dir, 'c.png')));
    // Half a file is not a photo.
    writeFileSync(join(dir, 'half.dng'), readFileSync(join(dir, 'in.dng')).subarray(0, 9000));
    const bad = run('apply', 'half.dng', 'new.yaml', '-o', 'no.png');
    assert.equal(bad.status, 1); assert.match(bad.stderr, /damaged/);
  } finally { rmSync(dir, { recursive: true }); }
});
