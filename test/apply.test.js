import test from 'node:test';
import assert from 'node:assert/strict';
import { LIMITS, SETTINGS, apply, compile } from '../src/index.js';
import { file } from './kit.js';

const one = (name, spec, values) => ({ file: `${name}.yaml`, text: file(spec, name), values });
const changed = (look) => Object.fromEntries(Object.entries(look).filter(([, v]) => v));

test('nothing applied is a look that does nothing', () => {
  const r = apply([]);
  assert.deepEqual([changed(r.look), r.errors, Object.keys(r.look).length], [{}, [], SETTINGS.length + 1]);
});

test('one file gives the same as rendering it', () => {
  const f = one('a', 'values:\n  m: 5\nlook:\n  contrast: = values.m\n  curves: { red: [[0, 0.1], [1, 1]] }\n', { m: 9 });
  assert.deepEqual(apply([f]).look, compile(f.text).preset.render({ values: { m: 9 } }).look);
});

test('the later file wins, setting by setting and curve by curve; 0 counts too', () => {
  const a = one('a', 'look:\n  contrast: 10\n  fade: 20\n  grain: 30\n  mixer: { red: { hue: 1, saturation: 2 } }\n  curves: { red: [[0, 0.1], [1, 1]], blue: [[0, 0.2], [1, 1]] }\n');
  const b = one('b', 'look:\n  contrast: -5\n  grain: 0\n  mixer: { red: { hue: 9 } }\n  curves: { blue: [[0, 0.3], [1, 1]] }\n');
  const { look, from } = apply([a, b]);
  assert.deepEqual([look.contrast, look.fade, look.grain, look.hueRed, look.satRed, look.curves.r[0][1], look.curves.b[0][1]], [-5, 20, 0, 9, 2, 0.1, 0.3]);
  assert.deepEqual([from.contrast, from.fade, from['curves.r'], from['curves.b'], from.exposure], [1, 0, 0, 1, undefined]);
  assert.equal(apply([b, a]).look.contrast, 10);
});

test('each file has its own values and its own files to extend', () => {
  const spec = 'values:\n  mood: 1\nlook:\n';
  const r = apply([one('a', `${spec}  contrast: = values.mood\n`, { mood: 20 }), one('b', `${spec}  fade: = values.mood\n`, { mood: 30 })]);
  assert.deepEqual(changed(r.look), { contrast: 20, fade: 30 });
  const base = (n) => () => file(`look:\n  grain: ${n}\n`, 'base');
  const both = apply([{ ...one('a', 'extends: x.yaml\n'), load: base(5) }, one('b', 'extends: x.yaml\n')], { load: base(7) });
  assert.deepEqual([both.files[0].look.grain, both.look.grain], [5, 7]);
  assert.deepEqual(changed(apply([one('a', 'look:\n  noise: = if(photo.iso > 800, 40, 0)\n')], { photo: { iso: 1600 } }).look), { noise: 40 });
});

test('a mistake says which file it is in, and the others are still described', () => {
  const r = apply([one('a', 'values:\n  m: 1\n'), one('b', 'look:\n  contrats: 1\n'), one('c', 'values:\n  n: 1\nlook:\n  fade: = 1 / 0\n'), one('d', 'values:\n  n: 1\n', { n: 999 })]);
  assert.equal(r.look, null);
  assert.deepEqual(r.errors.map((e) => [e.file, e.line]), [['b.yaml', 7], ['c.yaml', 9], ['d.yaml', null]]);
  assert.deepEqual(r.files.map((f) => f.preset?.values.map((v) => v.key)), [['m'], undefined, ['n'], ['n']]);
});

test('two files cannot have one name, and there is a limit', () => {
  const r = apply([one('a', ''), { file: 'copy.yaml', text: file('', 'a') }]);
  assert.match(r.errors[0].message, /"a" is already the name in a\.yaml/);
  assert.deepEqual([r.errors[0].file, r.errors[0].line, r.errors[0].column], ['copy.yaml', 4, 9]);
  const many = Array.from({ length: LIMITS.files + 1 }, (_, i) => one(`f${i}`, ''));
  assert.ok(apply(many.slice(1)).look);
  assert.match(apply(many).errors[0].message, /At most 20/);
});
