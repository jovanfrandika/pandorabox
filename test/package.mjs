// Packs the project, installs it in an empty one, and uses it from there.
import assert from 'node:assert/strict';
import { execSync } from 'node:child_process';
import { existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { file } from './kit.js';

const dir = mkdtempSync(join(tmpdir(), 'pandorabox-pack-'));
const sh = (command, cwd = dir) => execSync(command, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] });
try {
  const [{ filename, files }] = JSON.parse(sh(`npm pack --json --pack-destination "${dir}"`, new URL('..', import.meta.url)));
  const names = files.map((f) => f.path);
  assert.ok(names.every((n) => /^(src|bin|docs|examples)\/|^(LICENSE|README\.md|package\.json|rust\/(engine\.js|pandora\.wasm))$/.test(n)), `unexpected files: ${names}`);
  writeFileSync(join(dir, 'package.json'), '{ "type": "module", "private": true }');
  sh(`npm install --ignore-scripts --no-audit --no-fund ./${filename}`);
  writeFileSync(join(dir, 'use.js'), `
    import { compile, update, write } from 'pandorabox';
    const { preset, errors } = compile(${JSON.stringify(file('look:\n  noise: = if(photo.iso > 3200, 50, 10)\n'))});
    const text = update(write({ name: 'x', look: preset.render({ photo: { iso: 6400 } }).look }), { grain: 5 });
    console.log(JSON.stringify([errors, text, import.meta.resolve('pandorabox/examples/base/film.yaml').endsWith('film.yaml')]));`);
  assert.deepEqual(JSON.parse(sh('node use.js')), [[], file('look:\n  noise: 50\n  grain: 5\n', 'x'), true]);
  // The Rust engine is in it once it was built.
  if (existsSync(new URL('../rust/pandora.wasm', import.meta.url))) {
    writeFileSync(join(dir, 'rust.js'), `
      import { readFileSync } from 'node:fs';
      import { createEngine } from 'pandorabox/engine';
      const { compile } = createEngine(readFileSync(new URL(import.meta.resolve('pandorabox/pandora.wasm'))));
      console.log(compile(${JSON.stringify(file('look:\n  noise: = if(photo.iso > 3200, 50, 10)\n'))}).preset.render({ photo: { iso: 6400 } }).look.noise);`);
    assert.equal(sh('node rust.js').trim(), '50');
  } else assert.ok(!process.env.WITH_RUST, 'build it first: npm run rust:wasm');
  writeFileSync(join(dir, 'mine.yaml'), file('look:\n  contrast: = 2 * 3\n'));
  assert.equal(JSON.parse(sh('npx --no-install pandorabox render mine.yaml')).contrast, 6);
  assert.match(sh('npx --no-install pandorabox check mine.yaml'), /fine/);
  console.log(`The package works: ${names.length} files.`);
} finally { rmSync(dir, { recursive: true, force: true }); }
