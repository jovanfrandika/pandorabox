// Files made to cost time: from a stranger, or by a slip.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { LIMITS, apply, compile } from './engine.js';
import { createEngine } from '../rust/engine.js';

const head = 'apiVersion: aureliano/v1\nkind: Preset\nmetadata:\n  name: a\nspec:\n';
const fill = (start, line) => { let s = start; for (let i = 0; s.length + 40 < LIMITS.fileSize; i++) s += line(i); return s; };
const HOSTILE = {
  'one key many times': fill(`${head}  look:\n`, () => '    a: 1\n'),
  'short keys that are not known': fill(`${head}  look:\n`, (i) => `    k${i}: 1\n`),
  'keys nearly like a known one': fill(`${head}  look:\n`, (i) => `    contrast${i}: 1\n`),
  'anchors': fill(`${head}  look:\n`, (i) => `    k${i}: &a 1\n`),
  'tags': fill(`${head}  look:\n`, (i) => `    k${i}: !a 1\n`),
  'tabs': fill(`${head}  look:\n`, (i) => `\tk${i}: 1\n`),
  'keys in one line': `${fill(`${head}  look: {`, (i) => `k${i}: 1, `)}}\n`,
  'values': fill(`${head}  values:\n`, (i) => `    v${i}: 1\n`),
  'points': fill(`${head}  look:\n    curves:\n      rgb:\n`, () => '        - [0, 0]\n'),
  'empty lines': fill(head, () => '\n'),
  'dashes': fill(head, () => '- - - -\n'),
};
const FAST = 250; // ms, on a slow machine
/** The best of three, in ms of processor time: what else the machine does must not count. */
const cost = (run) => Math.min(...[1, 2, 3].map(() => { const start = process.cpuUsage(); run(); const { user, system } = process.cpuUsage(start); return (user + system) / 1000; }));

for (const [name, text] of Object.entries(HOSTILE)) {
  test(`a costly file: ${name}`, () => {
    const { preset, errors } = compile(text), took = cost(() => compile(text));
    if (name !== 'empty lines') assert.equal(preset, null);
    assert.ok(errors.length <= LIMITS.errors, `${errors.length} mistakes`);
    assert.ok(took < FAST, `${Math.round(took)} ms`);
  });
}

test('the most files on one photo, each extending as many as it can', () => {
  const wide = (own) => fill(`${head}${own}`, (i) => `  # ${i}\n`);
  const load = (p) => { const n = +/\d+/.exec(p)[0]; return wide(n < LIMITS.extends ? `  extends: b${n + 1}.yaml\n` : ''); };
  const list = Array.from({ length: LIMITS.files }, (_, i) => ({ file: `f${i}.yaml`, text: wide('  extends: b1.yaml\n').replace('name: a', `name: a${i}`) }));
  const { errors } = apply(list, { load }), took = cost(() => apply(list, { load }));
  assert.deepEqual(errors, []);
  assert.ok(took < 4000, `${Math.round(took)} ms`);
});

test('the engine starts again after it stopped', () => {
  let started = 0, stop = false;
  const engine = createEngine(readFileSync(new URL('../rust/aureliano.wasm', import.meta.url)), (module) => {
    started++;
    const own = new WebAssembly.Instance(module).exports;
    return { ...own, aureliano_ask: (...a) => { if (stop) throw new WebAssembly.RuntimeError('unreachable'); own.aureliano_ask(...a); } };
  });
  const good = `${head}  look:\n    contrast: 5\n`;
  const { preset } = engine.compile(good);
  assert.ok(preset);
  assert.equal(started, 1);
  stop = true;
  assert.deepEqual(engine.compile(good, { file: 'x.yaml' }), { preset: null, errors: [{ message: 'This file could not be read: it is too much for the engine.', file: 'x.yaml', line: null, column: null }] });
  const all = engine.apply([{ file: 'x.yaml', text: good }]);
  assert.deepEqual([all.look, all.errors.length, all.files.length], [null, 1, 1]);
  assert.equal(engine.update(good, { contrast: 6 }), null);
  assert.equal(engine.rename(good, 'b'), null);
  assert.deepEqual([preset.render().look, preset.render().errors.length], [null, 1]);
  const m = engine.readManifest(good), w = engine.writeManifest({}), p = engine.readPipeline(good), j = engine.applyJob(good, 'a');
  assert.deepEqual([m.manifest, m.errors.length, w.text, w.errors.length, p.pipeline, p.errors.length, p.skipped], [null, 1, null, 1, null, 1, []]);
  assert.deepEqual([j.runs, j.look, j.masks, j.errors.length], [false, null, null, 1]);
  assert.equal(engine.updatePipeline(good, 'a', { off: true }), null);
  stop = false;
  assert.equal(engine.update(good, { contrast: 6 }), good.replace('5', '6'));
  assert.ok(started > 1);
  // Too long a question is not even asked.
  assert.equal(engine.compile('x'.repeat(17 * 1024 * 1024)).preset, null);
});

test('the engine can reach nothing outside, and its memory has an end', () => {
  const bytes = readFileSync(new URL('../rust/aureliano.wasm', import.meta.url)), module = new WebAssembly.Module(bytes);
  assert.deepEqual(WebAssembly.Module.imports(module), []);
  const { memory, ...rest } = new WebAssembly.Instance(module).exports;
  assert.deepEqual(Object.keys(rest).filter((k) => typeof rest[k] === 'function').sort(), ['aureliano_alloc', 'aureliano_ask', 'aureliano_free']);
  assert.throws(() => memory.grow(1024), RangeError); // 64 MB
  assert.doesNotMatch(bytes.toString('latin1'), /\/Users\/|\/home\/|[A-Z]:\\Users/, 'where it was built');
});

test('a file called __proto__ is asked for once', () => {
  const asked = [], load = (p) => { asked.push(p); return asked.length > 5 ? null : 'nothing'; };
  assert.equal(compile(`${head}  extends: __proto__\n`, { load }).preset, null);
  assert.equal(asked.length, 1);
});
