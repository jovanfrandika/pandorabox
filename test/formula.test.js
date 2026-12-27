import test from 'node:test';
import assert from 'node:assert/strict';
import { MAX_LENGTH, compileFormula } from '../src/formula.js';
import { PHOTO } from '../src/index.js';

const scope = { values: new Map([['mood', 'number'], ['on', 'yes/no'], ['film', 'text']]), photo: new Map(Object.entries(PHOTO)) };
const run = (src, photo = {}, values = { mood: 40, on: true, film: 'Portra' }) => compileFormula(src, scope).run({ values: new Map(Object.entries(values)), photo: new Map(Object.entries(photo)) });
const fails = (src, message) => assert.throws(() => compileFormula(src, scope), (e) => { assert.equal(e.name, 'Error'); assert.match(e.message, message); assert.ok(e.at >= 0 && e.at <= src.length); return true; }, src);

test('maths follows the usual order', () => {
  for (const [src, want] of [
    ['1 + 2 * 3', 7], ['(1 + 2) * 3', 9], ['10 - 4 - 3', 3], ['2 * -3', -6], ['7 % 4', 3], ['8 / 4 / 2', 1], ['.5 + 1.25', 1.75], ['- -2', 2],
    ['values.mood * 0.5', 20], ['min(3, 1, 2)', 1], ['max(3, 1, 2)', 3], ['clamp(12, 0, 10)', 10], ['round(2.6)', 3], ['floor(2.6)', 2], ['ceil(2.2)', 3], ['abs(-3)', 3],
    ['sqrt(9)', 3], ['log2(8)', 3], ['mix(10, 20, 0.25)', 12.5], ['ramp(5, 0, 10, 100, 200)', 150], ['ramp(-5, 0, 10, 100, 200)', 100], ['ramp(50, 0, 10, 100, 200)', 200],
    ['ramp(1, 2, 2, 5, 6)', 5], ['ramp(5, 10, 0, 0, 100)', 50],
  ]) assert.equal(run(src), want, src);
});

test('questions and choices', () => {
  for (const [src, want] of [
    ['1 < 2', true], ['2 <= 1', false], ['1 == 1 && 2 != 3', true], ['true || false && false', true], ['!values.on', false],
    ['if(values.on, 1, 2)', 1], ['if(values.film == "Portra", 1, 2)', 1], ["contains(values.film, 'port')", true], ['if(1 > 2, "a", "b")', 'b'],
  ]) assert.equal(run(src), want, src);
});

test('missing facts about the photo', () => {
  assert.equal(run('photo.iso ?? 100'), 100);
  assert.equal(run('photo.iso ?? 100', { iso: 800 }), 800);
  assert.equal(run('photo.iso ?? photo.width ?? 7'), 7);
  assert.equal(run('photo.iso > 100'), false);
  assert.equal(run('photo.iso <= 100'), false);
  assert.equal(run('contains(photo.camera, "sony")'), false);
  assert.equal(run('contains(photo.camera, "sony")', { camera: 'SONY ILCE-7M4' }), true);
  fails('photo.iso * 2', /may not say this.*\(photo\.iso \?\? 100\)/);
  fails('min(photo.iso, 2)', /fallback/);
  fails('!photo.raw', /\?\? false/);
});

test('mistakes are found before anything runs', () => {
  fails('', /empty/);
  fails('1 +', /too early/);
  fails('1 2', /"2" cannot be used/);
  fails('(1', /Expected "\)"/);
  fails('"a', /closing quote/);
  fails('1 + "a"', /needs a number but this is a text/);
  fails('if(1, 2, 3)', /needs a yes\/no/);
  fails('if(true, 2, "a")', /needs a number/);
  fails('if(true, 2)', /needs 3 parts/);
  fails('values.mod', /Did you mean "mood"/);
  fails('photo.isoo', /Did you mean "iso"/);
  fails('mood', /Write values\.mood/);
  fails('iso', /Write photo\.iso/);
  fails('rond(1)', /Did you mean "round"/);
  fails('1 < 2 < 3', /needs a number/);
  fails('values.mood = 3', /"=" cannot/);
});

test('no way out into JavaScript', () => {
  for (const src of ['constructor', 'values.constructor', 'values.__proto__', 'photo.toString', 'values["mood"]', 'constructor("x")()', 'toString()', 'globalThis', 'values.mood.constructor',
    'fetch("https://example.com")', '`x`', 'x => x', 'this', 'new Date()', '1; 2', 'values', '__proto__()', 'hasOwnProperty("a")']) assert.throws(() => compileFormula(src, scope), { name: 'Error' }, src);
});

test('size limits', () => {
  fails('1'.repeat(MAX_LENGTH + 1), /at most/);
  fails('('.repeat(200) + '1' + ')'.repeat(200), /too deeply/);
  fails('-'.repeat(300) + '1', /too deeply/);
  fails('!'.repeat(300) + 'true', /too deeply/);
  fails('abs('.repeat(60) + '1' + ')'.repeat(60), /too deeply/);
  assert.equal(run('1' + '+1'.repeat(200)), 201);
});
