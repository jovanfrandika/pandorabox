import test from 'node:test';
import assert from 'node:assert/strict';
import { LIMITS, SETTINGS, compile, resolvePath, toName, write } from './engine.js';
import { file } from './kit.js';

const HEAD = file();
const good = (text, options) => { const { preset, errors } = compile(file(text), options); assert.deepEqual(errors, []); return preset; };
const look = (text, input, options) => { const r = good(text, options).render(input); assert.deepEqual(r.errors, []); return r.look; };
const bad = (text, message, place) => {
  const { preset, errors } = compile(text);
  assert.equal(preset, null, text);
  assert.match(errors[0].message, message);
  for (const e of errors) assert.ok(e.line >= 1 && e.column >= 1);
  if (place) assert.deepEqual([errors[0].line, errors[0].column], place, text);
};
const files = (map) => ({ file: 'a.yaml', load: (p) => map[p] ?? null });

test('every setting lands on its own key', () => {
  assert.equal(new Set(SETTINGS.map((s) => s.key)).size, SETTINGS.length);
  assert.equal(new Set(SETTINGS.map((s) => s.path.join('.'))).size, SETTINGS.length);
  const out = look('look:\n  contrast: 12\n  mixer:\n    red: { hue: 1, saturation: 2, brightness: 3 }\n  grading:\n    all: { hue: 200, strength: 5 }\n    balance: -7\n');
  const { curves, ...rest } = out;
  assert.equal(curves, null);
  assert.deepEqual(Object.fromEntries(Object.entries(rest).filter(([, v]) => v)), { contrast: 12, hueRed: 1, satRed: 2, lumRed: 3, gradeGlobalHue: 200, gradeGlobalSat: 5, gradeBalance: -7 });
  assert.equal(Object.keys(rest).length, SETTINGS.length);
});

test('an empty or half-written file is fine', () => {
  for (const t of ['', 'look:\n', 'look:\n  mixer:\n    red:\n', 'values:\n', '# only a comment\n']) assert.equal(look(t).contrast, 0, t);
});

test('values: short form, long form, choices and what render accepts', () => {
  const p = good('values:\n  mood: 40\n  zoom: { default: 1.5, min: 1, max: 2, label: Zoom }\n  film: { options: [soft, hard] }\n  on: true\nlook:\n  contrast: = if(values.on, values.mood, 0)\n  fade: = if(values.film == "hard", 10, 20) * values.zoom\n');
  assert.deepEqual(p.values.map((v) => [v.key, v.type, v.default, v.min, v.max]), [['mood', 'number', 40, 0, 100], ['zoom', 'number', 1.5, 1, 2], ['film', 'choice', 'soft', undefined, undefined], ['on', 'yes/no', true, undefined, undefined]]);
  assert.equal(p.render().look.fade, 30);
  assert.equal(p.render({ values: { mood: 70, film: 'hard' } }).look.contrast, 70);
  assert.equal(p.render({ values: { film: 'hard' } }).look.fade, 15);
  for (const [values, message] of [[{ mood: 101 }, /goes from 0 to 100/], [{ mood: '4' }, /must be a number/], [{ mood: NaN }, /must be a number/], [{ film: 'x' }, /one of/], [{ mod: 1 }, /Did you mean "mood"/]]) {
    const r = p.render({ values });
    assert.equal(r.look, null);
    assert.match(r.errors[0].message, message);
  }
});

test('one preset gives different settings for different photos', () => {
  const p = good('look:\n  noise: = if(photo.iso > 3200, 50, 10)\n  sharpen: = if(photo.raw ?? false, 30, 0)\n');
  assert.equal(p.render({ photo: { iso: 6400 } }).look.noise, 50);
  assert.equal(p.render({ photo: { iso: 100, raw: true } }).look.sharpen, 30);
  for (const photo of [undefined, null, {}, { iso: 'lots' }, { iso: NaN }, { iso: null }]) assert.equal(p.render({ photo }).look.noise, 10);
});

test('a formula past the end of a slider stops there; a plain number is a mistake', () => {
  assert.equal(look('look:\n  contrast: = 80 * 2\n  grain: = -5\n').contrast, 100);
  bad(file('look:\n  contrast: 160\n'), /-100 to 100/, [7, 15]);
});

test('problems point at the right place', () => {
  bad('look:\n  contrast: 1\n', /apiVersion: aureliano\/v1/, [1, 1]);
  bad('', /apiVersion/, [1, 1]);
  bad('aureliano: 1\nlook:\n  contrast: 1\n', /apiVersion/, [1, 1]);
  bad('apiVersion: aureliano/v2\n', /apiVersion: aureliano\/v1/, [1, 13]);
  bad('apiVersion: aureliano/v1\n', /kind: Preset/);
  bad(HEAD.replace('Preset', 'Pod'), /kind: Preset/, [2, 7]);
  bad(HEAD.replace('  name: test\n', ''), /Give it a name/);
  bad(HEAD.replace('test', 'Night Street'), /like "night-street"/, [4, 9]);
  bad(HEAD.replace('test', 'a'.repeat(41)), /at most 40/, [4, 9]);
  bad(HEAD.replace('  name', '  nam'), /"metadata" has no "nam"/, [4, 3]);
  bad(`${HEAD}look:\n  contrast: 1\n`, /has no "look"/, [6, 1]);
  bad(`${HEAD}---\n${HEAD}`, /One preset or mask per file/, [6, 1]);
  bad(file('look:\n  contrats: 1\n'), /Did you mean "contrast"/, [7, 5]);
  bad(file('look:\n  mixer:\n    rad: { hue: 1 }\n'), /Did you mean "red"/, [8, 7]);
  bad(file('look:\n  contrast: = 1 + foo\n'), /Unknown name "foo"/, [7, 21]);
  bad(file('look:\n  contrast: hello\n'), /starts with "="/, [7, 15]);
  bad(file('look:\n  mixer: 4\n'), /one per line/, [7, 12]);
  bad(file('look:\n  contrast: 1\n  contrast: 2\n'), /unique/);
  bad(file('look:\n  contrast: = if(contains(photo.lens, "a: b"), 1, 2)\n'), /quotes around/);
  bad(file('values:\n  Mood: 1\n'), /small letter/, [7, 5]);
  bad(file('values:\n  mood: { default: 5, min: 9, max: 1 }\n'), /less than/);
  bad(file('values:\n  mood: { default: 5, max: 3 }\n'), /goes from 0 to 3/);
  bad(file('values:\n  mood:\n'), /needs a default/);
  bad('- a\n- b\n', /apiVersion/);
  const r = good('look:\n  contrast: = 1 / (photo.iso ?? 0)\n').render();
  assert.equal(r.look, null);
  assert.deepEqual([r.errors[0].line, r.errors[0].column], [7, 15]);
});

test('curves', () => {
  assert.deepEqual(look('look:\n  curves:\n    red: [[0, 0.1], [1, 0.9]]\n').curves.r, [[0, 0.1], [1, 0.9]]);
  assert.deepEqual(look('values:\n  s: 50\nlook:\n  curves:\n    rgb:\n      - [0, = values.s / 100]\n      - [1, 1]\n').curves.rgb, [[0, 0.5], [1, 1]]);
  bad(file('look:\n  curves:\n    rgb: [[0, 0]]\n'), /2 to 16 points/);
  bad(file('look:\n  curves:\n    rgb: [[0, 0], [1, 2]]\n'), /0 to 1/);
  const r = good('look:\n  curves:\n    rgb: [[0.5, 0], [0.2, 1]]\n').render();
  assert.match(r.errors[0].message, /left to right/);
});

test('extends: settings, values and curves are inherited and can be replaced', () => {
  const o = files({ 'base/film.yaml': file('values:\n  s: { default: 50, max: 80 }\nlook:\n  grain: = values.s\n  fade: 10\n  mixer: { red: { hue: 5, saturation: 6 } }\n  curves: { red: [[0, 0.1], [1, 1]] }\n') });
  const text = 'extends: base/film.yaml\nvalues:\n  s: 20\nlook:\n  fade: 0\n  mixer: { red: { hue: 9 } }\n  curves: { blue: [[0, 0], [1, 0.5]] }\n';
  const p = good(text, o), l = p.render().look;
  assert.deepEqual([l.grain, l.fade, l.hueRed, l.satRed, l.curves.r[0][1], l.curves.b[1][1]], [20, 0, 9, 6, 0.1, 0.5]);
  assert.equal(p.values[0].max, 80);
  assert.equal(p.name, 'test');
  assert.deepEqual(p.sets.sort(), ['curves.b', 'curves.r', 'fade', 'grain', 'hueRed', 'satRed']);
  assert.match(compile(file('extends: base/film.yaml\nvalues:\n  s: hello\n'), o).errors[0].message, /must be a number/);
});

test('extends: circles, missing files, mistakes in the parent, long chains', () => {
  const err = (map, first) => compile(file(first), files(map)).errors[0];
  assert.match(err({ 'b.yaml': file('extends: a.yaml\n') }, 'extends: b.yaml\n').message, /circle/);
  assert.match(err({}, 'extends: b.yaml\n').message, /Cannot find/);
  assert.equal(err({ 'b.yaml': file('look:\n  nope: 1\n') }, 'extends: b.yaml\n').file, 'b.yaml');
  const chain = Object.fromEntries(Array.from({ length: 30 }, (_, i) => [`${i}.yaml`, file(`extends: ${i + 1}.yaml\n`)]));
  assert.match(err(chain, 'extends: 0.yaml\n').message, /at most/);
});

test('extends cannot leave the project', () => {
  assert.equal(resolvePath('a/b.yaml', '../c.yaml'), 'c.yaml');
  assert.equal(resolvePath('a/b.yaml', './x/../c.yaml'), 'a/c.yaml');
  for (const p of ['/etc/passwd', '../../x', 'https://example.com/x.yaml', 'C:\\x', '..\\x', '', '..', 'a\0b', 5, null]) assert.equal(resolvePath('a/b.yaml', p), null, String(p));
});

test('hostile files give an error, quickly', () => {
  const bomb = HEAD + '  a: &a [x,x,x,x,x,x,x,x,x]\n' + 'bcdefgh'.split('').map((c, i) => `  ${c}: &${c} [${Array(9).fill('*' + 'abcdefg'[i]).join(',')}]`).join('\n');
  const all = {
    bomb, big: HEAD + '#'.repeat(LIMITS.fileSize), brackets: file('look: ') + '['.repeat(60000), braces: file('look: ') + '{a: '.repeat(15000),
    dashes: file('look:\n ') + '- '.repeat(30000) + '1', indent: HEAD + Array.from({ length: 350 }, (_, i) => ' '.repeat(i) + 'a:').join('\n'),
    keys: file('look:\n') + Array.from({ length: 7000 }, (_, i) => ` k${i}: 1`).join('\n'), quote: file('extends: "') + '\\'.repeat(60000),
    tag: file('extends: !!js/function "x"'), custom: file('extends: !foo x'), binary: file('extends: !!binary aGk='), alias: file('extends: &n hi\ndescription: *n'), merge: file('look:\n  <<: { contrast: 1 }'), proto: file('__proto__: 1'), protoLook: file('look:\n  constructor: 1'),
    protoValue: file('look:\n  contrast: = values.constructor'), two: `${HEAD}---\n${HEAD}`, questions: HEAD + '? '.repeat(30000) + 'a', nul: file('\0'), infinite: file('look:\n  contrast: .inf'), nan: file('values:\n  a: .nan'),
  };
  for (const [name, text] of Object.entries(all)) {
    const start = performance.now();
    const { preset, errors } = compile(text);
    assert.equal(preset, null, name);
    assert.ok(errors.length, name);
    assert.ok(performance.now() - start < 3000, `${name} took ${performance.now() - start} ms`);
  }
  assert.equal({}.contrast, undefined);
});

// A small repeatable random generator, so a failure can be run again.
const random = (seed) => () => { seed = (seed * 1664525 + 1013904223) >>> 0; return seed / 2 ** 32; };

test('damaged files never crash it', () => {
  const r = random(7), base = file('values:\n  mood: { default: 40, min: 0, max: 100 }\n  film: { options: [a, b] }\nlook:\n  contrast: = if(photo.iso > 3200, values.mood * 2, -(1 + 2))\n  mixer:\n    red: { hue: 1 }\n  curves:\n    rgb: [[0, 0], [1, = values.mood / 100]]\n');
  const bits = ['{', '}', '[', ']', ':', ': ', '\n', '  ', '- ', '=', '"', "'", '&a ', '*a', '!', '|', '>', '#', '?', '(', ')', ',', '.', '\0', '\t', '%', '@', '`', '9', 'é', '\ud800'];
  for (let i = 0; i < 5000; i++) {
    let s = base;
    for (let k = 0; k < 1 + r() * 4; k++) { const at = Math.floor(r() * s.length); s = s.slice(0, at) + (r() < 0.5 ? bits[Math.floor(r() * bits.length)] : '') + s.slice(at + Math.floor(r() * 4)); }
    const { preset, errors } = compile(s);
    assert.equal(!preset, errors.length > 0, s);
    const out = preset?.render();
    if (out) assert.equal(!out.look, out.errors.length > 0);
  }
});

test('write and read back gives the same look', () => {
  const r = random(3);
  for (let i = 0; i < 300; i++) {
    const l = Object.fromEntries(SETTINGS.map((s) => [s.key, r() < 0.5 ? 0 : Math.round(s.min + r() * (s.max - s.min)) + 0]));
    const line = [[0, 0], [1, 1]];
    l.curves = r() < 0.5 ? null : { rgb: [[0, 0.1234], [0.5, 0.4], [1, 0.9]], r: line, g: line, b: r() < 0.5 ? line : [[0.1, 0], [1, 1]] };
    const name = ['Night: "x" # 1', '- a', '= 1', 'true', '日本', "it's"][i % 6];
    const { preset, errors } = compile(write({ name, look: l }));
    assert.deepEqual(errors, []);
    assert.equal(preset.name, ['night-x-1', 'a', '1', 'true', 'my-look', 'it-s'][i % 6]);
    assert.deepEqual(preset.render().look, l);
  }
  assert.equal(write({ name: 'Plain', look: { contrast: 10, fade: 0 } }), file('look:\n  contrast: 10\n', 'plain'));
});

test('names from any text are always allowed', () => {
  for (const [a, b] of [['Night Street 2', 'night-street-2'], ['Été', 'ete'], ['日本', 'my-look'], [null, 'my-look'], ['--a--', 'a'], [`${'a'.repeat(39)} b`, 'a'.repeat(39)]]) assert.equal(toName(a), b);
  const r = random(5);
  for (let i = 0; i < 2000; i++) { const name = toName(Array.from({ length: r() * 60 }, () => String.fromCharCode(32 + r() * 400)).join('')); assert.deepEqual(compile(file('', name)).errors.filter((e) => !/name/.test(e.message)), []); assert.match(name, /^[a-z0-9](?:[a-z0-9-]{0,38}[a-z0-9])?$/); }
});

test('extends finds nothing when no load is given', () => {
  const { preset, errors } = compile(file('extends: base.yaml\n'));
  assert.equal(preset, null);
  assert.match(errors[0].message, /^Cannot find/);
});
