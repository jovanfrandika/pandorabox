import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url)), bin = join(root, 'bin/pandorabox.js');
const run = (args, cwd = root) => spawnSync(process.execPath, [bin, ...args], { cwd, encoding: 'utf8' });

test('render uses the photo and the values', () => {
  const r = run(['render', 'examples/night-street.yaml', '--photo', 'iso=6400', '--set', 'mood=80']);
  assert.equal(r.status, 0, r.stderr);
  const look = JSON.parse(r.stdout);
  assert.deepEqual([look.noise, look.grain, look.contrast], [50, 0, 34]);
  assert.equal(run(['render', 'examples/night-street.yaml', '--set', 'mood=lots']).status, 2);
  assert.equal(run(['render', 'examples/night-street.yaml', '--set', 'mood=500']).status, 1);
});

test('extends cannot read files outside the folder, by path or by link', () => {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), 'pandorabox-')));
  try {
    mkdirSync(join(dir, 'in'));
    writeFileSync(join(dir, 'secret.yaml'), 'pandora: 1\nlook:\n  contrast: 42\n');
    symlinkSync(join(dir, 'secret.yaml'), join(dir, 'in/link.yaml'));
    for (const to of ['../secret.yaml', 'link.yaml', join(dir, 'secret.yaml')]) {
      writeFileSync(join(dir, 'in/a.yaml'), `pandora: 1\nextends: ${to}\n`);
      const r = run(['check', 'a.yaml'], join(dir, 'in'));
      assert.equal(r.status, 1, to);
      assert.doesNotMatch(r.stdout + r.stderr, /42/);
    }
  } finally { rmSync(dir, { recursive: true }); }
});

test('a mistake shows its place, without terminal codes', () => {
  const dir = mkdtempSync(join(tmpdir(), 'pandorabox-'));
  try {
    writeFileSync(join(dir, 'a.yaml'), 'pandora: 1\nlook:\n  "a\\e[31mb": 1\n');
    const r = run(['check', 'a.yaml'], dir);
    assert.equal(r.status, 1);
    assert.match(r.stderr, /^a\.yaml:3:3 /);
    assert.ok(!r.stderr.includes('\x1b'));
  } finally { rmSync(dir, { recursive: true }); }
});
