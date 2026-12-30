import test from 'node:test';
import assert from 'node:assert/strict';
import { MASK_SETTINGS, MORE_SETTINGS, SETTINGS, apply, compile, readManifest, update, write, writeManifest, writeMask } from './engine.js';
import { file } from './kit.js';

const K = 'process: 2\nlook:\n  kelvin: 4300\n', LINEAR = 'linear:\n  from: [50%, 0%]\n  to: [50%, 40%]\n';
const one = (name, spec, kind) => ({ file: `${name}.yaml`, text: file(spec, name, kind) });
const wrong = (spec, kind) => { const { preset, errors } = compile(file(spec, 'a', kind)); assert.equal(preset, null, spec); return errors[0]; };

test('kelvin is only there when a file has it', () => {
  assert.deepEqual(MORE_SETTINGS, [{ path: ['kelvin'], key: 'kelvin', min: 2000, max: 12000, rest: 6500, process: 2 }]);
  assert.ok(![...SETTINGS, ...MASK_SETTINGS].some((s) => s.key === 'kelvin'));
  for (const spec of ['', 'process: 2\n', 'look:\n  contrast: 5\n', 'process: 2\nlook:\n  temperature: 20\n']) assert.equal('kelvin' in compile(file(spec)).preset.render().look, false, spec);
  assert.equal('kelvin' in apply([one('a', 'process: 2\n'), one('b', 'look:\n  hue: 1\n')]).look, false);
  assert.equal(compile(file(K)).preset.render().look.kelvin, 4300);
});

test('it needs process 2, and a number from 2000 to 12000', () => {
  const e = wrong('look:\n  kelvin: 4300\n');
  assert.deepEqual([e.message, e.line], ['"kelvin" needs "process: 2".', 7]);
  assert.match(wrong(`${LINEAR}look:\n  kelvin: 4300\n`, 'Mask').message, /has no "kelvin"/);
  for (const v of ['0', '-6500', '1999', '12001', '1e999', '6500K', '.nan', '.inf', 'daylight', '[4300]', '""']) assert.match(wrong(`process: 2\nlook:\n  kelvin: ${v}\n`).message, /"kelvin" (goes from 2000 to 12000|needs)/, v);
  // A formula stops at the end, and is rounded.
  const result = (v) => compile(file(`process: 2\nvalues:\n  zero: 0\nlook:\n  kelvin: = ${v}\n`)).preset.render();
  assert.deepEqual(['999999', '-5', '4300.6'].map((v) => result(v).look.kelvin), [12000, 2000, 4301]);
  assert.match(result('1 / values.zero').errors[0].message, /does not give a number/);
  // Built on a file with process 2, but drawn in the old way itself: as with a mask, it is left out.
  const old = compile(file('extends: b.yaml\nprocess: 1\n'), { file: 'a.yaml', load: () => file(K) }).preset;
  assert.deepEqual([old.sets, 'kelvin' in old.render().look], [[], false]);
  assert.equal(apply([{ ...one('a', 'extends: b.yaml\nprocess: 1\n'), load: () => file(K) }, one('c', 'process: 2\n')]).look.kelvin, undefined);
});

test('a later file replaces it, and masks have their own', () => {
  const { look, masks, from } = apply([one('a', K), one('b', 'process: 2\nlook:\n  kelvin: 6500\n'), one('m', `process: 2\n${LINEAR}look:\n  kelvin: 3000\n`, 'Mask')]);
  assert.deepEqual([look.kelvin, masks[0].look.kelvin, from.kelvin], [6500, 3000, 1]);
});

test('written, and changed in a file', () => {
  assert.equal(update(file(K), { kelvin: 5000 }), file(K.replace('4300', '5000')));
  assert.equal(update(file(K), { kelvin: 6500, tint: 3 }), file(`${K.replace('4300', '6500')}  tint: 3\n`));
  assert.equal(update(file('process: 2\nlook:\n  tint: 3\n'), { kelvin: 5000 }), file('process: 2\nlook:\n  tint: 3\n  kelvin: 5000\n'));
  assert.equal(update(file('look:\n  tint: 3\n'), { kelvin: 6500 }), file('look:\n  tint: 3\n'), 'nothing to change');
  for (const v of [0, 1e9]) assert.equal(update(file(K), { kelvin: v }), null);
  assert.equal(update(file('look:\n  tint: 3\n'), { kelvin: 5000 }), null, 'process 1');
  assert.match(write({ name: 'a', look: { process: 2, kelvin: 4300 } }), /look:\n {4}kelvin: 4300\n$/);
  assert.match(write({ name: 'a', look: { process: 2, kelvin: 6500 } }), /look: \{\}/);
  const { look, shape } = compile(file(`process: 2\n${LINEAR}look:\n  kelvin: 3000\n`, 'm', 'Mask')).preset.render();
  assert.match(writeMask({ name: 'm', look, shape }), /kelvin: 3000\n$/);
});

test('in a manifest', () => {
  const hash = 'a'.repeat(64), edit = (process, look) => ({ name: 'a', process, photo: { file: 'a.jpg', sha256: hash, width: 10, height: 10 }, look, output: { file: 'b.jpg', format: 'jpeg', quality: 90, colours: 'srgb', bits: 8, keep: 'nothing' } });
  const { text, errors } = writeManifest(edit(2, { kelvin: 4300 }));
  assert.deepEqual(errors, []);
  assert.equal(readManifest(text).manifest.look.kelvin, 4300);
  const none = writeManifest(edit(2, { kelvin: 6500 }));
  assert.deepEqual(none.errors, []);
  assert.doesNotMatch(none.text, /kelvin/);
  assert.match(writeManifest(edit(1, { kelvin: 4300 })).errors[0].message, /needs "process: 2"/);
  for (const v of [0, 1e9]) assert.match(writeManifest(edit(2, { kelvin: v })).errors[0].message, /goes from 2000 to 12000/);
});
