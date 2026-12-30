import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { SETTINGS, compile, rename, update } from './engine.js';
import { file as whole } from './kit.js';


test('changes one setting and nothing else in the text', () => {
  const text = whole('# mine\nlook:\n  contrast: = 5 * 2   # formula\n\n  grain:   20 # keep\n  mixer: { red: { hue: 5 } }\n');
  assert.equal(update(text, { grain: 7 }), text.replace('  20 #', '  7 #'));
  assert.equal(update(text, { contrast: 3 }), text.replace('= 5 * 2', '3'));
  assert.equal(update(text, { hueRed: 9 }), text.replace('hue: 5', 'hue: 9'));
  assert.equal(update(text, { fade: 4 }), text + '    fade: 4\n');
  assert.equal(update(text, { contrast: 10, grain: 20 }), text);
  assert.match(update(text, { satRed: 9 }), /red: \{ saturation: 9, hue: 5 \}/);
});

test('makes the groups that are missing', () => {
  for (const [text, want] of [
    [whole().trimEnd(), whole('look:\n  grading:\n    shadows:\n      hue: 200')],
    [whole().replace('spec:\n', ''), whole('look:\n  grading:\n    shadows:\n      hue: 200\n')],
    [whole('look:\n'), whole('look:\n  grading:\n    shadows:\n      hue: 200\n')],
    [whole('look: # later\nvalues:\n'), whole('look: # later\n  grading:\n    shadows:\n      hue: 200\nvalues:\n')],
    [whole('look: {}\n'), whole('look: { grading: { shadows: { hue: 200 } } }\n')],
    [whole('look:\n    contrast: 1 # c\n\nvalues:\n'), whole('look:\n    contrast: 1 # c\n    grading:\n      shadows:\n        hue: 200\n\nvalues:\n')],
    [whole('look:\r\n  contrast: 1\r\n'), whole('look:\r\n  contrast: 1\n  grading:\n    shadows:\n      hue: 200\r\n')],
  ]) assert.equal(update(text, { gradeShadowsHue: 200 }), want);
});

test('curves, in either way of writing them', () => {
  const text = whole('look:\n  curves:\n    rgb:\n      - [0, 0.1]\n      - [1, 1]\n    # blue\n    blue: [[0, 0], [1, 0.9]]\n  fade: 3\n');
  const line = [[0, 0], [1, 1]], out = update(text, { curves: { rgb: [[0, 0.2], [0.5, 0.5], [1, 1]], r: [[0, 0.3], [1, 1]], g: line, b: line } });
  const { curves, fade } = compile(out).preset.render().look;
  assert.deepEqual([curves.rgb, curves.r, curves.b, fade], [[[0, 0.2], [0.5, 0.5], [1, 1]], [[0, 0.3], [1, 1]], line, 3]);
  assert.match(out, /# blue/);
  assert.ok(update(text, { curves: null }));
});

test('a setting from the extended preset is replaced in this file', () => {
  const load = () => whole('look:\n  grain: 30\n  fade: 5\n');
  assert.equal(update(whole('extends: b.yaml\n'), { grain: 0 }, { file: 'a.yaml', load }), whole('extends: b.yaml\nlook:\n  grain: 0\n'));
});

test('text with mistakes is left alone', () => assert.equal(update(whole('look:\n  contrast: = (\n'), { grain: 1 }), null));

test('random changes to every kind of file', () => {
  let seed = 11;
  const r = () => { seed = (seed * 1664525 + 1013904223) >>> 0; return seed / 2 ** 32; };
  const load = (p) => readFileSync(new URL(`../examples/${p}`, import.meta.url), 'utf8');
  const texts = ['night-street.yaml', 'clean-raw.yaml', 'two-tone.yaml', 'base/film.yaml'].map((f) => [f, load(f)]);
  texts.push(['a.yaml', whole('look:\n  mixer:\n    red: {}\n    blue:\n  grading:\n  curves:\n')], ['a.yaml', whole('look: { contrast: 1, mixer: { red: { hue: 1, } }, grading: }\n')], ['a.yaml', '{ apiVersion: aureliano/v1, kind: Preset, metadata: { name: a } }'], ['a.yaml', whole('"look":\n  "contrast" : "= 1 + 1"\n  grain: \'= 2\'\n  fade: >-\n    = 1 +\n    2\n')]);
  for (const [file, first] of texts) {
    let text = first;
    for (let i = 0; i < 60; i++) {
      const s = SETTINGS[Math.floor(r() * SETTINGS.length)], v = Math.round(s.min + r() * (s.max - s.min)) + 0;
      const c = r() < 0.2 ? { [['rgb', 'r', 'g', 'b'][i % 4]]: [[0, Number(r().toFixed(3))], [1, 1]] } : undefined;
      const next = update(text, { [s.key]: v, ...(c && { curves: c }) }, { file, load });
      assert.ok(next, `${s.key} = ${v} in\n${text}`);
      assert.equal(compile(next, { file, load }).preset.render().look[s.key], v);
      text = next;
    }
  }
});

test('another name, and nothing else', () => {
  const text = whole('look:\n  contrast: 1 # mine\n', 'old');
  assert.equal(rename(text, 'New One'), whole('look:\n  contrast: 1 # mine\n', 'new-one'));
  assert.equal(rename(text.replace('metadata:\n  name: old\n', 'metadata:\n'), 'x'), text.replace('old', 'x'));
  assert.equal(rename('a: {', 'x'), null);
  assert.equal(rename('', 'x'), null);
});

test('a comment after the last point of a curve stays when the curve changes', () => {
  const head = 'apiVersion: aureliano/v1\nkind: Preset\nmetadata:\n  name: a\nspec:\n  look:\n    curves:\n      rgb:\n';
  const curves = { rgb: [[0, 0.2], [1, 1]], r: null, g: null, b: null };
  for (const after of ['', ' #', ' # my note', ' # my note\n    contrast: 5\n', '\n        # below\n    contrast: 5\n']) {
    assert.equal(update(`${head}        - [0, 0.1]\n        - [1, 0.9]${after}`, { curves }), `${head}        [[0, 0.2], [1, 1]]${after}`);
  }
});
