// Damaged and random files for a while. Nothing may throw, hang, reach outside
// the ranges, or disagree with itself. SEED=n repeats a run, TIME=seconds.
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { CURVES, FUNCTIONS, PHOTO, SETTINGS, SHAPES, apply, compile, update, write, writeMask } from '../src/index.js';
import { file as whole } from './kit.js';

const SEED = Number(process.env.SEED ?? Date.now()) >>> 0, END = Date.now() + (Number(process.env.TIME) || 30) * 1000;
let seed = SEED;
const r = () => { seed = (seed + 0x6d2b79f5) >>> 0; let t = seed; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 2 ** 32; };
const int = (n) => Math.floor(r() * n), pick = (a) => a[int(a.length)];

const examples = new URL('../examples/', import.meta.url);
const read = (p) => { try { return readFileSync(new URL(p, examples), 'utf8'); } catch { return null; } };
const files = readdirSync(examples, { recursive: true }).map((f) => f.replaceAll('\\', '/')).filter((f) => f.endsWith('.yaml'));
const texts = Object.fromEntries(files.map((f) => [f, read(f)]));
const load = (p) => texts[p] ?? null;
const BITS = ['{', '}', '[', ']', ':', ': ', '\n', '\n  ', '  ', '- ', '=', '= ', '"', "'", '&a ', '*a', '!', '|\n', '>\n', ' #', '? ', '(', ')', ',', '.', '..', '\0', '\t', '%', '@', '`', '9', '1e999', '-', 'é', '\ud800', '\r\n', 'values.', 'photo.', 'constructor', '__proto__', 'null', '~', '<<: ', '---\n', '...\n', '??', '&&'];

// Formulas that are right by construction, to reach further than damage does.
function formula(type, d = 0) {
  if (type === 'number') {
    if (d > 4 || r() < 0.3) return pick([String(int(200)), (r() * 100).toFixed(2), 'values.a', '(photo.iso ?? 100)', '(photo.width ?? 1)']);
    const n = () => formula('number', d + 1);
    return pick([() => `(${n()} ${pick(['+', '-', '*', '/', '%'])} ${n()})`, () => `-${n()}`, () => `if(${formula('yes/no', d + 1)}, ${n()}, ${n()})`, () => `min(${n()}, ${n()})`, () => `max(${n()}, ${n()}, ${n()})`,
      () => `clamp(${n()}, ${n()}, ${n()})`, () => `${pick(['round', 'floor', 'ceil', 'abs', 'sqrt', 'log2'])}(${n()})`, () => `mix(${n()}, ${n()}, ${n()})`, () => `ramp(${n()}, ${n()}, ${n()}, ${n()}, ${n()})`])();
  }
  if (d > 4 || r() < 0.3) return pick(['true', 'false', 'values.b', '(photo.raw ?? false)', 'contains(photo.lens, "35")', 'photo.iso > 800']);
  return pick([() => `${formula('number', d + 1)} ${pick(['<', '<=', '>', '>=', '==', '!='])} ${formula('number', d + 1)}`, () => `(${formula('yes/no', d + 1)}) ${pick(['&&', '||'])} (${formula('yes/no', d + 1)})`, () => `!(${formula('yes/no', d + 1)})`])();
}
const photo = () => pick([undefined, {}, Object.fromEntries(Object.entries(PHOTO).map(([k, t]) => [k, r() < 0.3 ? pick([null, NaN, Infinity, 'x', {}, -1]) : t === 'number' ? r() * 10000 : t === 'text' ? pick(['FE 35mm', '', 'é'.repeat(50)]) : r() < 0.5]))]);

function inRange(look) {
  for (const { key, min, max } of SETTINGS) assert.ok(Number.isInteger(look[key]) && look[key] >= min && look[key] <= max && !Object.is(look[key], -0), `${key} = ${look[key]}`);
  for (const c of look.curves ? Object.values(CURVES) : []) assert.ok(look.curves[c].length >= 2 && look.curves[c].flat().every((v) => v >= 0 && v <= 1));
}

let runs = 0, fine = 0, text = '', slowest = 0;
try {
  assert.ok(FUNCTIONS.length);
  while (Date.now() < END) {
    const file = pick(files);
    const masked = texts[file].includes('kind: Mask');
    if (masked || r() < 0.6) { // damage
      text = texts[file];
      for (let k = 1 + int(5); k; k--) { const at = int(text.length); text = text.slice(0, at) + (r() < 0.7 ? pick(BITS) : '') + text.slice(at + int(5)); }
    } else { // right by construction
      const lines = SETTINGS.filter((s) => s.path.length === 1 && r() < 0.3).map((s) => `  ${s.path[0]}: = ${formula('number')}`).filter((l) => l.length < 480);
      text = whole(`values:\n  a: ${int(100)}\n  b: ${r() < 0.5}\nlook:\n${lines.join('\n')}\n`);
      assert.deepEqual(compile(text).errors, [], 'a right formula was refused');
    }
    const start = performance.now(), { preset, errors } = compile(text, { file, load }), facts = photo();
    assert.equal(!preset, errors.length > 0);
    for (const e of errors) assert.ok(e.message && e.line >= 1 && e.column >= 1);
    const out = preset?.render({ photo: facts });
    if (out) {
      assert.equal(!out.look, out.errors.length > 0);
      assert.deepEqual(preset.render({ photo: facts }), out, 'not the same twice');
    }
    // On top of another file: its own settings win, the rest is what was there.
    const under = pick(files), both = apply([{ file: under, text: texts[under] }, { file, text }], { photo: facts, load });
    assert.equal(!both.look, both.errors.length > 0);
    if (both.look && masked) assert.ok(both.masks.length && both.files[1].look.exposure === both.masks.at(-1).look.exposure);
    else if (both.look) {
      inRange(both.look);
      if (!both.masks.length) for (const { key } of SETTINGS) assert.equal(both.look[key], both.files[preset.sets.includes(key) ? 1 : 0].look[key], `applied ${key}`);
    }
    if (out?.shape) {
      fine++;
      const { type, invert, ...parts } = out.shape, s = { ...parts, invert };
      for (const [k, p] of Object.entries(SHAPES[type])) for (const v of [parts[k]].flat()) assert.ok(v >= p.min && v <= p.max, `${k} = ${v}`);
      const again = compile(writeMask({ name: preset.name, ...out })).preset.render(), near = (a, b) => [a].flat().every((v, i) => Math.abs(v - [b].flat()[i]) < 0.006);
      assert.deepEqual(again.look, out.look);
      for (const k of Object.keys(parts)) assert.ok(near(again.shape[k], parts[k]), `written ${k}`);
      const k = pick(Object.keys(parts)), p = SHAPES[type][k], n = () => Number((p.min + r() * (Math.min(p.max, 200) - p.min)).toFixed(2)), v = p.pair ? [n(), n()] : n();
      const next = update(text, { exposure: 7, shape: { ...s, [k]: v } }, { file, load, photo: facts });
      if (next !== null) { const now = compile(next, { file, load }).preset.render({ photo: facts }); assert.equal(now.look.exposure, 7); assert.ok(near(now.shape[k], v), `moved ${k}`); }
    } else if (out?.look) {
      fine++;
      inRange(out.look);
      const again = compile(write({ name: preset.name, look: out.look }));
      assert.deepEqual(again.errors, []);
      for (const s of SETTINGS) assert.equal(again.preset.render().look[s.key], out.look[s.key], `written ${s.key}`);
      const s = pick(SETTINGS), v = s.min + int(s.max - s.min + 1), next = update(text, { [s.key]: v }, { file, load, photo: facts });
      if (next !== null) assert.equal(compile(next, { file, load }).preset.render({ photo: facts }).look[s.key], v);
    }
    slowest = Math.max(slowest, performance.now() - start);
    runs++;
  }
  assert.ok(fine > runs / 10, 'too few valid files to mean anything');
  assert.ok(slowest < 3000, `one file took ${slowest} ms`);
  console.log(`${runs} files, ${fine} of them valid, slowest ${slowest.toFixed(0)} ms. SEED=${SEED}`);
} catch (e) {
  console.error(`FAILED after ${runs} files. SEED=${SEED}\n${JSON.stringify(text)}\n`, e);
  process.exitCode = 1;
}
