// Both engines on the same damaged and random files: the same settings, the same
// mistakes at the same places, the same text after a change. TIME=seconds, SEED=n.
import assert from 'node:assert/strict';
import { isDeepStrictEqual } from 'node:util';
import * as js from '../src/index.js';
import * as rust from '../rust/index.js';
import { random, load, files, texts, damaged, built, photo } from './random.mjs';

const { r, int, pick, SEED } = random(), END = Date.now() + (Number(process.env.TIME) || 30) * 1000, SHOW = Number(process.env.SHOW) || 1;
// Sentences about broken YAML come from two different parsers. Only that there is
// one, and that it is not far off, has to be the same.
// The place of a key after "? " is another one too.
const OWN = /^(This file is|Too many brackets|One preset or mask|A Pandora file|Start the file|The second line|"|A |The |Give |These |Presets |Cannot find|Unknown|Expected|There is|Write |Only |This (formula|text|fallback)|[a-z0-9]+\(\) needs)/;
// The two parsers disagree about where something is that is not there.
const place = (e) => (/^One preset or mask/.test(e.message) || /needs a default|needs one number/.test(e.message) ? { ...e, column: 0 } : /has no "(null)?"\./.test(e.message) || e.message.startsWith('The name of a value') ? e.message : e);
// Not YAML, but the parser of the JavaScript engine lets it through.
const STRICTER = /^(Simple key expect|Tags)/;
const counts = { files: 0, valid: 0, mistakes: 0, yaml: 0, changed: 0 };
let shown = 0;
const differs = (what, text, a, b) => { console.error(`DIFFERENT ${what}. SEED=${SEED}\n${JSON.stringify(text)}\n js:   ${JSON.stringify(a)}\n rust: ${JSON.stringify(b)}\n`); if (++shown >= SHOW) process.exit(1); };

for (const k of ['API_VERSION', 'KINDS', 'LIMITS', 'SETTINGS', 'MASK_SETTINGS', 'SHAPES', 'CURVES', 'PHOTO', 'FUNCTIONS']) assert.deepEqual(rust[k], JSON.parse(JSON.stringify(js[k])), k);
while (Date.now() < END) {
  const file = pick(files), masked = texts[file].includes('kind: Mask');
  // Old Mac line ends are only known to the Rust one, as YAML says.
  // Characters that are no text at all cannot get into Rust, or out of a file.
  const text = (masked || r() < 0.7 ? damaged(texts[file], { r, int, pick }) : built({ r, int, pick })).toWellFormed().replace(/\r(?!\n)/g, '\r\n'), facts = photo({ r, pick });
  counts.files++;
  const a = js.compile(text, { file, load }), b = rust.compile(text, { file, load });
  const ours = a.errors.length && !/^\s*(- *)*\?\s/m.test(text) && a.errors.every((e) => OWN.test(e.message)) && b.errors.every((e) => OWN.test(e.message));
  if (a.preset && !b.preset && STRICTER.test(b.errors[0]?.message)) { counts.yaml++; continue; }
  if (!a.preset !== !b.preset) { differs('mistakes', text, a.errors, b.errors); continue; }
  if (!a.preset) {
    if (ours) { counts.mistakes++; if (!/^\.\.\./m.test(text) && !isDeepStrictEqual(a.errors.map(place), b.errors.map(place))) differs('messages', text, a.errors, b.errors); } else counts.yaml++;
    continue;
  }
  counts.valid++;
  const strip = (p) => JSON.parse(JSON.stringify({ ...p, render: undefined }));
  if (!isDeepStrictEqual(strip(a.preset), strip(b.preset))) { differs('preset', text, strip(a.preset), strip(b.preset)); continue; }
  const values = r() < 0.3 ? Object.fromEntries(a.preset.values.map((v) => [v.key, v.type === 'number' ? int(120) : v.default])) : undefined;
  const x = a.preset.render({ photo: facts, values }), y = b.preset.render({ photo: facts, values });
  if (!isDeepStrictEqual(x, y)) { differs('settings', text, x, y); continue; }
  const under = pick(files), list = [{ file: under, text: texts[under] }, { file, text, values }];
  const p = js.apply(list, { photo: facts, load }), q = rust.apply(list, { photo: facts, load });
  if (!isDeepStrictEqual([p.look, p.masks, p.errors, p.from].slice(0, p.look ? 4 : 3), [q.look, q.masks, q.errors, q.from].slice(0, p.look ? 4 : 3))) { differs('applied', text, p, q); continue; }
  if (!x.look) continue;
  const s = pick(masked ? js.MASK_SETTINGS : js.SETTINGS), change = { [s.key]: s.min + int(s.max - s.min + 1) };
  if (!masked && r() < 0.2) change.curves = { [pick(['rgb', 'r', 'g', 'b'])]: [[0, r()], [1, 1]] };
  if (masked && r() < 0.5) { const k = pick(Object.keys(js.SHAPES[x.shape.type])), n = () => r() * 90 + 1; change.shape = { [k]: js.SHAPES[x.shape.type][k].pair ? [n(), n()] : n() }; }
  const where = { file, load, photo: facts, values }, m = js.update(text, change, where), n = rust.update(text, change, where);
  counts.changed++;
  if (m !== n) differs(`text after ${JSON.stringify(change)}`, text, m, n);
  for (const [f, arg] of [['rename', [text, 'New name']], [x.shape ? 'writeMask' : 'write', [{ name: a.preset.name, look: x.look, shape: x.shape }]]]) if (js[f](...arg) !== rust[f](...arg)) differs(f, text, js[f](...arg), rust[f](...arg));
}
console.log(`${JSON.stringify(counts)} SEED=${SEED}${shown ? `, ${shown} DIFFERENT` : ', all the same'}`);
process.exitCode = shown ? 1 : 0;
