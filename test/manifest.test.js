import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { LIMITS, readManifest, writeManifest } from './engine.js';

const made = new URL('made/', import.meta.url), text = (name) => readFileSync(new URL(name, made), 'utf8');
const SHA = 'a'.repeat(64);
const edit = (more = {}) => ({
  name: 'My photo', process: 2, photo: { file: 'My photo.jpg', sha256: SHA, width: 300, height: 200, facts: { iso: 100, width: 300 } }, files: [], heal: [], geometry: {}, look: { exposure: 20 }, masks: [],
  output: { file: 'new.jpg', format: 'jpeg', quality: 90, colours: 'p3', bits: 8, keep: 'nothing' }, ...more,
});
const brush = (strokes, look = { exposure: 5 }) => ({ name: 'Brush', shape: { type: 'brush', invert: false, strokes }, look });

for (const name of readdirSync(made)) {
  test(`read as data and written again, a manifest is the same: ${name}`, () => {
    const { manifest, errors } = readManifest(text(name), { file: name });
    assert.deepEqual(errors, []);
    assert.deepEqual(writeManifest(manifest), { text: text(name), errors: [] });
  });
}

test('an edit made by another program', () => {
  const places = { heal: [{ at: [100 / 3, 50], size: 1.23456789, from: [40, 200 / 3], method: 'heal' }], geometry: { turn: 90, straighten: 10 / 3, crop: [0, 0, 100, 200 / 3] },
    masks: [{ name: 'Sky', shape: { type: 'linear', from: [100 / 3, 0], to: [50, 40], invert: true }, look: { hue: 12 } }, brush([{ size: 10 / 3, soft: 50, erase: true, path: [100 / 3, 1, 2, 3] }])] };
  const { text: t, errors } = writeManifest(edit(places));
  assert.deepEqual(errors, []);
  for (const part of ['name: my-photo', 'at: [33.333333%, 50%]', 'straighten: 3.3333', 'from: [33.3333%, 0%]', 'size: 3.3333%', 'path: "33.333,1 2,3"', 'exposure: 20']) assert.ok(t.includes(part), `${part}\n${t}`);
  assert.doesNotMatch(t, /pixels/, 'nobody made the picture yet');
  const { manifest } = readManifest(t);
  assert.deepEqual(manifest.photo, { file: 'My photo.jpg', sha256: SHA, width: 300, height: 200, facts: { iso: 100 } });
  assert.deepEqual([manifest.masks[1].shape.strokes[0].path, manifest.geometry.turn, manifest.output.pixels], [[33.333, 1, 2, 3], 90, '']);
  // A folder is nobody's business.
  assert.match(writeManifest(edit({ photo: { ...edit().photo, file: '/home/me/a.jpg' } })).text, /file: "a\.jpg"/);
});

test('an edit that cannot be written says why', () => {
  for (const [more, message] of [
    [{ look: null }, /not complete/],
    [{ masks: [{ name: 'a', shape: {}, look: {} }] }, /not complete/],
    [{ masks: [brush([{ size: 1, soft: 0, path: [1] }])] }, /not complete/],
    [{ photo: { ...edit().photo, sha256: 'x' } }, /sha256 of the photo/],
    [{ process: 1, heal: [{ at: [1, 1], size: 1, from: [2, 2] }] }, /"heal" needs "process: 2"/],
    [{ look: { exposure: 900 } }, /./],
    [{ masks: [brush([{ size: 1, soft: 0, path: [] }])] }, /"path" has/],
    [{ masks: Array.from({ length: 33 }, () => brush([{ size: 1, soft: 0, path: [1, 1] }])) }, /At most 32 masks/],
    [{ masks: Array.from({ length: 5 }, () => brush(Array.from({ length: 500 }, () => ({ size: 1, soft: 0, path: Array.from({ length: 400 }, (_, i) => i / 7) })))) }, /too much/],
  ]) { const r = writeManifest(edit(more)); assert.equal(r.text, null, JSON.stringify(more).slice(0, 100)); assert.match(r.errors[0].message, message); }
  for (const wrong of [undefined, null, 5, [], {}]) assert.equal(writeManifest(wrong).text, null);
  assert.equal(readManifest('a: 1').manifest, null);
  assert.match(readManifest('kind: Edit', { file: 'b.yaml' }).errors[0].file, /b\.yaml/);
  assert.ok(LIMITS.manifestSize > LIMITS.fileSize);
});

test('a photo that somebody painted on for hours', () => {
  const path = Array.from({ length: 1000 }, (_, i) => (i % 97) + i / 1000), hours = edit({ masks: Array.from({ length: 6 }, () => brush(Array.from({ length: 50 }, () => ({ size: 3, soft: 60, erase: false, path })))) });
  const { text: t, errors } = writeManifest(hours);
  assert.deepEqual(errors, []); assert.ok(t.length > 1.5e6, String(t.length));
  assert.equal(readManifest(t).manifest.masks[5].shape.strokes[49].path.length, 1000);
});
