import test from 'node:test';
import assert from 'node:assert/strict';
import { LIMITS, apply, compile, update, write, writeMask } from './engine.js';
import { file } from './kit.js';

const LINEAR = 'linear:\n  from: [50%, 0%]\n  to: [50%, 40%]\n';
const mask = (spec, name = 'm') => file(spec, name, 'Mask'), one = (name, text) => ({ file: `${name}.yaml`, text });

test('process: the way the photo is drawn, only there when it is not the first', () => {
  assert.equal('process' in compile(file('look:\n  contrast: 5\n')).preset.render().look, false);
  assert.equal(compile(file('process: 2\n')).preset.render().look.process, 2);
  assert.equal(compile(file('extends: b.yaml\n'), { file: 'a.yaml', load: () => file('process: 2\n') }).preset.render().look.process, 2);
  for (const v of ['3', '0', 'new', '1.5', '= 2']) assert.match(compile(file(`process: ${v}\n`)).errors[0].message, /"process" is 1 or 2/);
  assert.equal(apply([one('a', file('', 'a')), one('b', mask(LINEAR))]).look.process, undefined);
  assert.equal(apply([one('a', file('process: 2\n', 'a')), one('b', file('look:\n  hue: 1\n', 'b'))]).look.process, 2, 'one file that needs it is enough');
});

test('a mask with a whole look of its own', () => {
  const text = mask(`process: 2\n${LINEAR}look:\n  grain: 5 # grains\n  mixer:\n    red:\n      hue: 9\n  curves:\n    rgb:\n      - [0, 0.1]\n      - [1, 1]\n`);
  const { look, shape } = compile(text).preset.render();
  assert.deepEqual([look.grain, look.hueRed, look.curves.rgb], [5, 9, [[0, 0.1], [1, 1]]]);
  assert.match(compile(mask(`process: 2\n${LINEAR}look:\n  vignette: 5\n`)).errors[0].message, /look of a mask has no "vignette"/);
  assert.equal(update(text, { hueRed: 3, saturation: 7 }), text.replace('hue: 9', 'hue: 3') + '    saturation: 7\n');
  assert.match(update(text, { curves: { ...look.curves, rgb: [[0, 0.2], [1, 1]] } }), /rgb:\s+\[\[0, 0\.2\], \[1, 1\]\]/);
  assert.equal(writeMask({ name: 'm', shape, look }), text.replace(' # grains', ''));
  assert.match(write({ name: 'a', look: { process: 2, contrast: 5 } }), /spec:\n {2}process: 2\n {2}look:\n {4}contrast: 5\n$/);
});

test('more masks with process 2', () => {
  const many = (n) => Array.from({ length: n }, (_, i) => one(`m${i}`, mask(`process: 2\n${LINEAR}`, `m${i}`)));
  assert.equal(apply(many(LIMITS.moreMasks)).masks.length, 32);
  assert.equal(apply(many(33)).errors[0].message, 'At most 32 masks fit on one photo.');
});
