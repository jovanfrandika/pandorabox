import test from 'node:test';
import assert from 'node:assert/strict';
import { LIMITS, MASK_SETTINGS, apply, compile, shapeValue, update, writeMask } from './engine.js';
import { file } from './kit.js';

const mask = (spec, name = 'm') => file(spec, name, 'Mask');
const render = (spec, input, options) => { const { preset, errors } = compile(mask(spec), options); assert.deepEqual(errors, []); const r = preset.render(input); assert.deepEqual(r.errors, []); return r; };
const wrong = (spec, message, options) => { const { preset, errors } = compile(mask(spec), options); assert.equal(preset, null, spec); assert.match(errors[0].message, message); };
const LINEAR = 'linear:\n  from: [50%, 0%]\n  to: [50%, 40%]\n';

test('linear and radial, with what is left out', () => {
  assert.deepEqual(render(LINEAR).shape, { type: 'linear', from: [50, 0], to: [50, 40], invert: false });
  assert.deepEqual(render('radial:\n  size: 30%\n').shape, { type: 'radial', at: [50, 50], size: [30, 30], turn: 0, feather: 50, invert: false });
  assert.deepEqual(render('radial:\n  at: [-10%, 120.5%]\n  size: [30%, 40%]\n  turn: 15\n  feather: 0\ninvert: true\n').shape, { type: 'radial', at: [-10, 120.5], size: [30, 40], turn: 15, feather: 0, invert: true });
  const { look } = render(`${LINEAR}look:\n  exposure: -30\n  sharpen: -5\n`);
  assert.deepEqual([look.exposure, look.sharpen, Object.keys(look).length], [-30, -5, MASK_SETTINGS.length]);
});

test('formulas in every part', () => {
  const spec = 'values:\n  a: 30\nradial:\n  at: [= values.a, 50%]\n  size: = values.a * 2\n  feather: = values.a\nlook:\n  exposure: = -values.a\n  dehaze: = if(photo.raw ?? false, 9, 0)\n';
  const r = render(spec, { values: { a: 20 }, photo: { raw: true } });
  assert.deepEqual([r.shape.at, r.shape.size, r.shape.feather, r.look.exposure, r.look.dehaze], [[20, 50], [40, 40], 20, -20, 9]);
  assert.deepEqual(render('radial:\n  size: = 5000\n').shape.size, [1600, 1600], 'stops at the end');
});

test('mistakes', () => {
  wrong('', /needs a shape/);
  wrong('look:\n  exposure: 1\n', /needs a shape/);
  wrong(`${LINEAR}radial:\n  size: 30%\n`, /one shape/);
  wrong('linear:\n', /"linear" needs "from", like \[50%, 0%\]/);
  wrong('linear:\n  from: [50%, 0%]\n', /needs "to", like \[50%, 40%\]/);
  wrong('radial:\n  feather: 5\n', /needs "size", like 30%/);
  wrong('linear:\n  from: [50, 0]\n', /in %, like 50%/);
  wrong('linear:\n  from: 50%\n', /across and down/);
  wrong('linear:\n  from: [1%, 2%, 3%]\n', /across and down/);
  wrong('linear:\n  from: [half, 0%]\n', /number or a formula/);
  wrong('linear:\n  from: [, ]\n', /./);
  wrong('radial:\n  size: [1%]\n', /one size, like 30%/);
  wrong('radial:\n  size:\n', /one size/);
  wrong('radial:\n  size: 0%\n', /0\.4% to 1600%/);
  wrong('radial:\n  size: 5%\n  feather: 200\n', /0 to 100/);
  wrong('radial:\n  sise: 5%\n', /Did you mean "size"/);
  wrong(`${LINEAR}invert: 5\n`, /true or false/);
  wrong(`${LINEAR}look:\n  grain: 5\n`, /The look of a mask has no "grain"/);
  wrong(`${LINEAR}look:\n  exposure:\n`, /needs a number/);
  wrong(`${LINEAR}look:\n  curves: {}\n`, /no "curves"/);
  assert.match(compile(file(LINEAR)).errors[0].message, /spec of a preset has no "linear"/);
  const same = compile(mask('linear:\n  from: [1%, 1%]\n  to: [1%, = 1]\n')).preset.render();
  assert.deepEqual([same.look, same.shape, same.errors[0].message, same.errors[0].line], [null, null, '"from" and "to" are the same place.', 8]);
});

test('extends: another mask, also half of one, never a preset', () => {
  const at = (text) => ({ file: 'a.yaml', load: () => text });
  assert.deepEqual(render('extends: b.yaml\nlinear:\n  to: [50%, 60%]\n', {}, at(mask(`${LINEAR}look:\n  exposure: 5\n`))).shape.to, [50, 60]);
  assert.equal(render('extends: b.yaml\nradial:\n  size: 5%\n', {}, at(mask(`${LINEAR}look:\n  exposure: 5\n`))).shape.type, 'radial');
  assert.equal(render(`extends: b.yaml\n${LINEAR}`, {}, at(mask('look:\n  exposure: 5\n'))).look.exposure, 5);
  wrong('extends: b.yaml\n', /A mask can only extend another mask/, at(file('')));
  assert.match(compile(file('extends: b.yaml\n'), at(mask(LINEAR))).errors[0].message, /A preset can only extend another preset/);
});

test('on a photo: on top of the presets, each on its own, at most eight', () => {
  const one = (name, text) => ({ file: `${name}.yaml`, text });
  const r = apply([one('a', mask(`${LINEAR}look:\n  exposure: 5\n`, 'x')), one('p', file('look:\n  exposure: 9\n', 'x')), one('b', mask(`${LINEAR}look:\n  exposure: 7\n`, 'y'))]);
  assert.deepEqual([r.look.exposure, r.from.exposure, r.masks.map((m) => [m.file, m.name, m.look.exposure])], [9, 1, [[0, 'x', 5], [2, 'y', 7]]], 'a preset and a mask can share a name');
  assert.match(apply([one('a', mask(LINEAR, 'x')), one('b', mask(LINEAR, 'x'))]).errors[0].message, /already the name/);
  const many = Array.from({ length: LIMITS.masks + 1 }, (_, i) => one(`m${i}`, mask(LINEAR, `m${i}`)));
  assert.equal(apply(many.slice(1)).masks.length, 8);
  assert.deepEqual([apply(many).masks, apply(many).errors[0].message], [null, 'At most 8 masks fit on one photo.']);
});

test('moved by hand: only what moved changes in the text', () => {
  const text = mask(`# sky\n${LINEAR.replace('40%]', '= 20 * 2]   # here')}look:\n  exposure: -5 # e\n`);
  assert.equal(update(text, { shape: { from: [50, 0], to: [50, 40], invert: false } }), text, 'the same place keeps its formula');
  assert.equal(update(text, { shape: { to: [51.239, 30] } }), text.replace('[50%, = 20 * 2]', '[51.24%, 30%]'));
  assert.equal(update(text, { exposure: 8, dehaze: 3 }), text.replace('-5 #', '8 #') + '    dehaze: 3\n');
  assert.equal(update(text, { shape: { invert: true } }), `${text}  invert: true\n`);
  assert.equal(update(text, { shape: { nope: 1 } }), text);
  const round = mask('radial:\n  size: 30%\n');
  assert.equal(update(round, { shape: { size: [30, 45], turn: 12.345, feather: 50 } }), mask('radial:\n  size: [30%, 45%]\n  turn: 12.35\n'));
});

test('written and read back', () => {
  const r = render('radial:\n  at: [10%, 20%]\n  size: [30%, 40%]\n  turn: 5\n  feather: 6\ninvert: true\nlook:\n  exposure: 5\n');
  assert.equal(writeMask({ name: 'My Mask', ...r }), mask('radial:\n  at: [10%, 20%]\n  size: [30%, 40%]\n  turn: 5\n  feather: 6\ninvert: true\nlook:\n  exposure: 5\n', 'my-mask'));
  assert.equal(writeMask({ name: 'a', shape: render('radial:\n  size: 30%\n').shape }), mask('radial:\n  size: 30%\nlook:\n', 'a'));
});

test('a part of a shape as it is written in a file', () => {
  assert.equal(shapeValue('linear', 'from', [50, 0]), '[50%, 0%]');
  assert.equal(shapeValue('radial', 'feather', 12.345), '12.35');
});
