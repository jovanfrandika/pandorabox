import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { file } from './kit.js';

const root = fileURLToPath(new URL('..', import.meta.url)), RUST = process.env.ENGINE === 'rust';
const [bin, ...first] = RUST ? [process.env.BIN ?? join(root, 'rust/target/release/pandorabox')] : [process.execPath, join(root, 'bin/pandorabox.js')];
const run = (args, cwd = root) => spawnSync(bin, [...first, ...args], { cwd, encoding: 'utf8' });

test('render uses the photo and the values', () => {
  const r = run(['render', 'examples/night-street.yaml', '--photo', 'iso=6400', '--set', 'mood=80']);
  assert.equal(r.status, 0, r.stderr);
  const look = JSON.parse(r.stdout);
  assert.deepEqual([look.noise, look.grain, look.contrast], [50, 0, 34]);
  assert.equal(run(['render', 'examples/night-street.yaml', '--set', 'mood=lots']).status, 2);
  assert.equal(run(['render', 'examples/night-street.yaml', '--set', 'mood=500']).status, 1);
});

test('render applies several files, the last one wins', () => {
  const two = ['examples/base/film.yaml', 'examples/clean-raw.yaml'];
  const r = run(['render', ...two, '--photo', 'iso=100', '--set', 'film.strength=80']), look = JSON.parse(r.stdout);
  assert.deepEqual([look.grain, look.contrast, look.clarity, look.noise], [40, -8, 12, 0]);
  for (const [args, status, message] of [
    [[...two, '--set', 'strength=80'], 2, /There is no "strength". Use one of: film.strength/],
    [['examples/base/film.yaml', 'examples/base/film.yaml'], 1, /film\.yaml:4:9 {2}"film" is already the name/],
    [[...two, '--set', 'film.strength=800'], 1, /goes from 0 to 100/],
    [['examples/base/film.yaml', 'nowhere.yaml'], 2, /Cannot find/],
  ]) { const e = run(['render', ...args]); assert.equal(e.status, status, args.join(' ')); assert.match(e.stderr, message); assert.equal(e.stdout, ''); }
  assert.equal(run(['values', ...two]).status, 2);
});

test('extends cannot read files outside the folder, by path or by link', () => {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), 'pandorabox-')));
  try {
    mkdirSync(join(dir, 'in'));
    writeFileSync(join(dir, 'secret.yaml'), file('look:\n  contrast: 42\n'));
    symlinkSync(join(dir, 'secret.yaml'), join(dir, 'in/link.yaml'));
    for (const to of ['../secret.yaml', 'link.yaml', join(dir, 'secret.yaml')]) {
      writeFileSync(join(dir, 'in/a.yaml'), file(`extends: ${to}\n`));
      const r = run(['check', 'a.yaml'], join(dir, 'in'));
      assert.equal(r.status, 1, to);
      assert.doesNotMatch(r.stdout + r.stderr, /42/);
    }
  } finally { rmSync(dir, { recursive: true }); }
});

test('a mistake shows its place, without terminal codes', () => {
  const dir = mkdtempSync(join(tmpdir(), 'pandorabox-'));
  try {
    writeFileSync(join(dir, 'a.yaml'), file('look:\n  "a\\e[31mb": 1\n'));
    const r = run(['check', 'a.yaml'], dir);
    assert.equal(r.status, 1);
    assert.match(r.stderr, /^a\.yaml:7:5 /);
    assert.ok(!r.stderr.includes('\x1b'));
  } finally { rmSync(dir, { recursive: true }); }
});
