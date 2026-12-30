// Packs the project, installs it in an empty one, and uses it from there.
import assert from 'node:assert/strict';
import { execSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { file } from './kit.js';

const dir = mkdtempSync(join(tmpdir(), 'aureliano-pack-'));
const sh = (command, cwd = dir) => execSync(command, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] });
try {
  const [{ filename, files }] = JSON.parse(sh(`npm pack --json --pack-destination "${dir}"`, new URL('..', import.meta.url)));
  const names = files.map((f) => f.path);
  assert.ok(names.every((n) => /^(docs|examples)\/|^(LICENSE|NOTICE|README\.md|package\.json|rust\/(engine\.js|index\.js|aureliano\.wasm))$/.test(n)), `unexpected files: ${names}`);
  assert.ok(names.includes('rust/aureliano.wasm'), 'build it first: npm run rust:wasm');
  writeFileSync(join(dir, 'package.json'), '{ "type": "module", "private": true }');
  sh(`npm install --ignore-scripts --no-audit --no-fund ./${filename}`);
  writeFileSync(join(dir, 'use.js'), `
    import { compile, update, write } from 'aureliano';
    const { preset, errors } = compile(${JSON.stringify(file('look:\n  noise: = if(photo.iso > 3200, 50, 10)\n'))});
    const text = update(write({ name: 'x', look: preset.render({ photo: { iso: 6400 } }).look }), { grain: 5 });
    console.log(JSON.stringify([errors, text, import.meta.resolve('aureliano/examples/base/film.yaml').endsWith('film.yaml')]));`);
  assert.deepEqual(JSON.parse(sh('node use.js')), [[], file('look:\n  noise: 50\n  grain: 5\n', 'x'), true]);
  // The way a page uses it: the engine and its bytes apart.
  writeFileSync(join(dir, 'page.js'), `
    import { readFileSync } from 'node:fs';
    import { createEngine } from 'aureliano/engine';
    const { compile } = createEngine(readFileSync(new URL(import.meta.resolve('aureliano/aureliano.wasm'))));
    console.log(compile(${JSON.stringify(file('look:\n  noise: = if(photo.iso > 3200, 50, 10)\n'))}).preset.render({ photo: { iso: 6400 } }).look.noise);`);
  assert.equal(sh('node page.js').trim(), '50');
  console.log(`The package works: ${names.length} files.`);
} finally { rmSync(dir, { recursive: true, force: true }); }
