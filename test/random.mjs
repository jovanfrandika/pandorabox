// Random and damaged files, for fuzz.mjs. SEED=n repeats a run.
import { readFileSync, readdirSync } from 'node:fs';
import { MORE_SETTINGS, PHOTO, SETTINGS } from './engine.js';
import { file as whole } from './kit.js';

export function random(SEED = Number(process.env.SEED ?? Date.now()) >>> 0) {
  let seed = SEED;
  const r = () => { seed = (seed + 0x6d2b79f5) >>> 0; let t = seed; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 2 ** 32; };
  const int = (n) => Math.floor(r() * n), pick = (a) => a[int(a.length)];
  return { r, int, pick, SEED };
}

const examples = new URL('../examples/', import.meta.url);
const read = (p) => { try { return readFileSync(new URL(p, examples), 'utf8'); } catch { return null; } };
const all = readdirSync(examples, { recursive: true }).map((f) => f.replaceAll('\\', '/')).filter((f) => f.endsWith('.yaml'));
export const pipelines = all.map(read).filter((t) => t.includes('kind: Pipeline'));
export const files = all.filter((f) => !pipelines.includes(read(f)));
export const texts = Object.fromEntries(files.map((f) => [f, read(f)]));
texts['lens.yaml'] = whole('lens:\n  distortion: = if(contains(photo.lens, "16mm"), 25, -100)\n  darkCorners: 30\n  purpleFringes: = 40 / 2\n  greenFringes: 100\nstraighten: 3\ncrop: { from: [5%, 0%], to: [90%, 100%] }\n', 'lens', 'Geometry');
files.push('lens.yaml');
export const load = (p) => texts[p] ?? null;
const BITS = ['{', '}', '[', ']', ':', ': ', '\n', '\n  ', '  ', '- ', '=', '= ', '"', "'", '&a ', '*a', '!', '|\n', '>\n', ' #', '? ', '(', ')', ',', '.', '..', '\0', '\t', '%', '@', '`', '9', '1e999', '-', 'é', '\ud800', '\r\n', 'values.', 'photo.', 'constructor', '__proto__', 'null', '~', '<<: ', '---\n', '...\n', '??', '&&'];


export function damaged(text, { r, int, pick }) {
  for (let k = 1 + int(5); k; k--) { const at = int(text.length); text = text.slice(0, at) + (r() < 0.7 ? pick(BITS) : '') + text.slice(at + int(5)); }
  return text;
}

// Formulas that are right by construction, to reach further than damage does.
function formula(tools, type, d = 0) {
  const { r, int, pick } = tools;
  if (type === 'number') {
    if (d > 4 || r() < 0.3) return pick([String(int(200)), (r() * 100).toFixed(2), 'values.a', '(photo.iso ?? 100)', '(photo.width ?? 1)']);
    const n = () => formula(tools, 'number', d + 1);
    return pick([() => `(${n()} ${pick(['+', '-', '*', '/', '%'])} ${n()})`, () => `-${n()}`, () => `if(${formula(tools, 'yes/no', d + 1)}, ${n()}, ${n()})`, () => `min(${n()}, ${n()})`, () => `max(${n()}, ${n()}, ${n()})`,
      () => `clamp(${n()}, ${n()}, ${n()})`, () => `${pick(['round', 'floor', 'ceil', 'abs', 'sqrt', 'log2'])}(${n()})`, () => `mix(${n()}, ${n()}, ${n()})`, () => `ramp(${n()}, ${n()}, ${n()}, ${n()}, ${n()})`])();
  }
  if (d > 4 || r() < 0.3) return pick(['true', 'false', 'values.b', '(photo.raw ?? false)', 'contains(photo.lens, "35")', 'photo.iso > 800']);
  return pick([() => `${formula(tools, 'number', d + 1)} ${pick(['<', '<=', '>', '>=', '==', '!='])} ${formula(tools, 'number', d + 1)}`, () => `(${formula(tools, 'yes/no', d + 1)}) ${pick(['&&', '||'])} (${formula(tools, 'yes/no', d + 1)})`, () => `!(${formula(tools, 'yes/no', d + 1)})`])();
}
/** A whole file with formulas like that. */
export function built(tools) {
  const { r, int } = tools, more = r() < 0.5, lines = [...SETTINGS, ...(more ? MORE_SETTINGS : [])].filter((s) => s.path.length === 1 && r() < 0.3).map((s) => `  ${s.path[0]}: = ${formula(tools, 'number')}`).filter((l) => l.length < 480);
  return whole(`values:\n  a: ${int(100)}\n  b: ${r() < 0.5}\n${more ? 'process: 2\n' : ''}look:\n${lines.join('\n')}\n`);
}
export const photo = ({ r, pick }) => pick([undefined, {}, Object.fromEntries(Object.entries(PHOTO).map(([k, t]) => [k, r() < 0.3 ? pick([null, NaN, Infinity, 'x', {}, -1]) : t === 'number' ? r() * 10000 : t === 'text' ? pick(['FE 35mm', '', 'é'.repeat(50)]) : r() < 0.5]))]);
