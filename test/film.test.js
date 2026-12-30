// The film looks in examples/film: ordinary presets, with one value for how strong.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { SETTINGS, apply, compile, readPipeline } from './engine.js';
import { file } from './kit.js';

const at = new URL('../examples/film/', import.meta.url), NAMES = readdirSync(at).map((f) => f.replace('.yaml', '')).sort();
const text = (n) => readFileSync(new URL(`${n}.yaml`, at), 'utf8');
const look = (n, strength) => compile(text(n)).preset.render({ values: strength === undefined ? {} : { strength } }).look;

test('eight looks, two of them black and white', () => {
  assert.deepEqual(NAMES, ['gentle', 'grey', 'grit', 'neon', 'old-print', 'overcast', 'rich', 'sunny']);
  for (const n of NAMES) {
    const l = look(n); assert.equal(l.process, 2); assert.ok(l.grain > 0 && l.grain <= 50, n); assert.equal(l.vignette, 0, 'so it fits in a mask');
    assert.equal(l.saturation === -100, ['grey', 'grit'].includes(n), n);
  }
});

test('strength goes from nothing to all of it', () => {
  for (const n of NAMES) {
    const none = look(n, 0), all = look(n, 100), half = look(n, 50);
    for (const { key } of SETTINGS.filter((s) => !/^grade.*Hue$/.test(s.key))) {
      assert.ok(none[key] === 0, `${n}: ${key}`);
      assert.ok(Math.abs(half[key] - all[key] / 2) <= 0.51, `${n}: ${key}`);
    }
    for (const c of Object.values(none.curves ?? {})) for (const [x, y] of c) assert.ok(Math.abs(x - y) < 1e-9, n);
    assert.deepEqual(look(n), all);
  }
});

test('curves have a toe and a shoulder, and never turn back', () => {
  for (const n of NAMES) for (const strength of [25, 50, 75, 100]) for (const c of Object.values(look(n, strength).curves)) {
    c.slice(1).forEach(([, y], i) => assert.ok(y > c[i][1], `${n} at ${strength}`));
    assert.ok(c.at(-1)[1] < 1 || c.every(([x, y]) => x === y), n);
  }
});

test('a strength that is none', () => {
  for (const v of [-1, 101, 1e300, '1e999', '.nan', 'lots']) {
    const r = apply([{ file: 'a.yaml', text: file(`extends: grit.yaml\nvalues:\n  strength: ${v}\n`), load: (p) => (p === 'grit.yaml' ? text('grit') : null) }]);
    assert.ok(r.errors.length && !r.look, `${v}`);
  }
});

test('in a mask and a pipeline', () => {
  const l = look('overcast'), spec = text('overcast').split('\nspec:\n')[1].replace(/^ {2}/gm, '');
  const mask = file(`linear: { from: [50%, 0%], to: [50%, 40%] }\n${spec}`, 'm', 'Mask');
  const { errors, masks } = apply([{ file: 'm.yaml', text: mask }]);
  assert.deepEqual(errors, []);
  for (const { key } of SETTINGS.filter((s) => s.key !== 'vignette')) assert.equal(masks[0].look[key], l[key], key);
  assert.deepEqual(masks[0].look.curves, l.curves);
  const { pipeline, errors: wrong } = readPipeline(file('jobs:\n  a:\n    use: [{ file: overcast.yaml, values: { strength: 40 } }]\n  b:\n    from: a\n    use: [grey.yaml]\noutputs:\n  out: { from: b }\n', 'p', 'Pipeline'), { file: 'p.yaml', load: (p) => text(p.replace('.yaml', '')) });
  assert.deepEqual(wrong, []); assert.ok(pipeline);
});
