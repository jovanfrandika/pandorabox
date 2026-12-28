// Only the Rust command can draw: ENGINE=rust npm test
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

test('apply: a photo and Pandora files in, a new photo out', { skip: process.env.ENGINE !== 'rust' }, () => {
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
      [['apply', 'text.jpg', 'look.yaml', '-o', 'no.jpg'], 1, /JPEG or PNG/], [['apply', 'in.jpg', 'bad.yaml', '-o', 'no.jpg'], 1, /bad\.yaml:7:5 .*Did you mean "contrast"/],
      [[...all, '-o', 'nowhere/no.jpg'], 1, /Cannot write/],
    ]) { r = run(...args); assert.equal(r.status, status, args.join(' ')); assert.match(r.stderr, message); }
    assert.ok(!existsSync(join(dir, 'no.jpg')), 'nothing is written after a mistake');
    assert.deepEqual(readFileSync(join(dir, 'in.jpg')), before);
  } finally { rmSync(dir, { recursive: true }); }
});
