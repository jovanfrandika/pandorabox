import test from 'node:test';
import assert from 'node:assert/strict';
import { apply, compile, update } from './engine.js';
import { file } from './kit.js';

const geo = (spec, name = 'test') => file(spec, name, 'Geometry');
const wrong = (text) => compile(text).errors[0]?.message ?? compile(text).preset.render().errors[0]?.message ?? 'nothing wrong';

test('geometry: turned, cropped and made smaller, only what is asked', () => {
  assert.deepEqual(compile(geo('')).preset.render().look, { process: 2, geometry: {} });
  assert.deepEqual(compile(geo('turn: -90\nflip: { horizontal: true }\nstraighten: 1.23456789\nperspective:\n  vertical: 20\ncrop: { to: [80%, 100%] }\nlongSide: 2048\n')).preset.render().look.geometry, {
    turn: 270, flipHorizontal: true, straighten: 1.2346, perspectiveVertical: 20, crop: [0, 0, 80, 100], longSide: 2048,
  });
});

test('geometry: with conditions', () => {
  const text = geo('turn: = if(photo.width == 300 && photo.height == 300, 90, 0)\nflip: { vertical: = photo.width > 500 }\nemptyEdges: = !(photo.raw ?? false)\ncrop:\n  to: [100%, "= if(photo.width == 300, 50, 100)"]\n');
  const of = (width, height) => compile(text).preset.render({ photo: { width, height } }).look.geometry;
  assert.deepEqual(of(300, 300), { turn: 90, flipVertical: false, emptyEdges: true, crop: [0, 0, 100, 50] });
  assert.deepEqual(of(600, 300), { turn: 0, flipVertical: true, emptyEdges: true, crop: [0, 0, 100, 100] });
  assert.match(compile(geo('turn: = photo.width\n')).errors[0].message, /may not say this/);
  assert.match(compile(geo('turn: = 40 + 5\n')).preset.render().errors[0].message, /"turn" is 0, 90/);
});

test('geometry: mistakes', () => {
  for (const [spec, message] of [
    ['rotate: 90\n', /spec of a geometry has no "rotate"/],
    ['process: 2\n', /has no "process"/],
    ['look:\n  contrast: 5\n', /has no "look"/],
    ['turn: 45\n', /"turn" is 0, 90, 180 or 270/],
    ['turn: 900\n', /"turn" goes from -270 to 270/],
    ['flip: horizontal\n', /"flip" needs settings inside it/],
    ['flip: { horizontal: 1 }\n', /"flip\.horizontal" is true or false/],
    ['flip: { horizontal: = 1 }\n', /"flip\.horizontal" is true or false/],
    ['flip: { horizontal: = photo.raw }\n', /photo\.raw \?\? false/],
    ['flip: { horizontal: = nope }\n', /nope/],
    ['crop: { from: 10% }\n', /"from" is a corner/],
    ['crop: { from: [10, 10] }\n', /"from" is in %/],
    ['crop: { from: [10%, -1%] }\n', /"from" goes from 0% to 100%/],
    ['crop: { from: [90%, 0%], to: [10%, 100%] }\n', /top left corner/],
  ]) assert.match(wrong(geo(spec)), message, spec);
  assert.match(wrong(file('turn: 90\n')), /spec of a preset has no "turn"/);
  assert.match(compile(geo('extends: b.yaml\n'), { file: 'a.yaml', load: () => file('') }).errors[0].message, /geometry can only extend another geometry/);
});

test('geometry: goes with any look, and a later file replaces only its own parts', () => {
  const one = (name, text) => ({ file: `${name}.yaml`, text });
  const r = apply([one('a', geo('turn: 90\nlongSide: 900\n', 'a')), one('b', geo('turn: 180\nstraighten: 2\n', 'b')), one('c', file('look:\n  contrast: 5\n', 'c'))]);
  assert.deepEqual(r.look.geometry, { turn: 180, longSide: 900, straighten: 2 });
  assert.deepEqual([r.from['geometry.turn'], r.from['geometry.longSide'], r.from.contrast, r.look.contrast, r.look.process], [1, 0, 2, 5, 2]);
  assert.equal('geometry' in apply([one('c', file('process: 2\n'))]).look, false);
  assert.equal(update(geo('turn: 90\n'), { contrast: 9 }), null, 'a slider is not written in it');
});

test('geometry: the faults of a lens, also only for that lens', () => {
  const text = geo('lens:\n  distortion: = if(contains(photo.lens, "16mm"), 25, 0)\n  darkCorners: -5\n  purpleFringes: 40\n  greenFringes: 150 / 2\n'.replace('150 / 2', '= 150 / 2'));
  const of = (lens) => compile(text).preset.render({ photo: { lens } }).look.geometry;
  assert.deepEqual(of('Wide 16mm F2'), { lensDistortion: 25, lensDarkCorners: -5, lensPurpleFringes: 40, lensGreenFringes: 75 });
  assert.equal(of('50mm').lensDistortion, 0);
  assert.match(wrong(geo('lens: { distortion: 101 }\n')), /"lens\.distortion" goes from -100 to 100/);
  assert.match(wrong(geo('lens: { purpleFringes: -1 }\n')), /"lens\.purpleFringes" goes from 0 to 100/);
  assert.match(wrong(geo('lens: { blur: 1 }\n')), /"lens" has no "blur"/);
  for (const kind of ['Preset', 'Geometry']) assert.match(wrong(file('heal: []\n', 'a', kind)), /has no "heal"/);
});
