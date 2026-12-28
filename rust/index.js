// The Rust engine with the same functions as ../src. Build it first: npm run rust:wasm
import { readFileSync } from 'node:fs';

const { instance } = await WebAssembly.instantiate(readFileSync(new URL('pandora.wasm', import.meta.url)));
const { memory, pandora_alloc, pandora_ask, pandora_free } = instance.exports;

/** One question to the engine: JSON in, JSON out. */
export function ask(question) {
  const bytes = new TextEncoder().encode(JSON.stringify(question, (_, v) => (typeof v === 'string' ? v.toWellFormed() : v))), at = pandora_alloc(bytes.length), out = pandora_alloc(8);
  new Uint8Array(memory.buffer, at, bytes.length).set(bytes);
  pandora_ask(at, bytes.length, out);
  const [ptr, len] = new Uint32Array(memory.buffer, out, 2), text = new TextDecoder().decode(new Uint8Array(memory.buffer, ptr, len));
  pandora_free(ptr, len);
  pandora_free(out, 8);
  pandora_free(at, bytes.length);
  const answer = JSON.parse(text);
  if (answer.error) throw new Error(answer.error);
  return answer;
}

/** Asks again with the files it needs. load(path) gives their text, or null. */
function withFiles(question, load = () => null) {
  const files = {};
  for (;;) {
    const answer = ask({ ...question, files });
    if (!answer.need) return [answer, files];
    for (const p of answer.need) files[p] = load(p) ?? null;
  }
}

const about = ask({ ask: 'about' });
export const { apiVersion: API_VERSION, kinds: KINDS, limits: LIMITS, settings: SETTINGS, maskSettings: MASK_SETTINGS, curves: CURVES, photo: PHOTO, shapes: SHAPES, functions: FUNCTIONS, formulaLength: MAX_LENGTH } = about;

const plain = (o) => (o && typeof o === 'object' ? o : null);
const wrap = (preset, text, file, files) => preset && { ...preset, render: ({ values, photo } = {}) => {
  const r = ask({ ask: 'render', text, file, files, values: plain(values), photo: plain(photo) });
  return r.shape || preset.kind === 'Mask' ? r : { look: r.look, errors: r.errors };
} };

export function compile(source, { file = 'preset.yaml', load } = {}) {
  const text = String(source), [{ preset, errors }, files] = withFiles({ ask: 'compile', text, file }, load);
  return { preset: wrap(preset, text, file, files), errors };
}

export function apply(list, { photo, load } = {}) {
  const items = list.map(({ file = 'preset.yaml', text, values, load: own = load }) => ({ file, text, values: plain(values), files: withFiles({ ask: 'compile', text, file }, own)[1] }));
  const r = ask({ ask: 'apply', list: items, photo: plain(photo) });
  return { ...r, files: r.files.map((f, i) => ({ ...f, preset: wrap(f.preset, items[i].text, f.file, items[i].files) })) };
}

export const update = (text, changes, { file = 'preset.yaml', load, values, photo } = {}) => withFiles({ ask: 'update', text, changes, file, values: plain(values), photo: plain(photo) }, load)[0].text;
export const rename = (text, name) => ask({ ask: 'rename', text, name }).text;
export const toName = (v, fallback) => { const n = ask({ ask: 'name', name: String(v ?? '') }).text; return n === 'my-look' && fallback ? fallback : n; };
export const resolvePath = (from, to) => ask({ ask: 'path', from, to }).text;
export const write = ({ name = '', description = '', look = {} } = {}) => ask({ ask: 'write', name, description, look }).text;
export const writeMask = ({ name = '', shape, look = {} }) => ask({ ask: 'writeMask', name, shape, look }).text;
export const shapeValue = (type, name, value) => ask({ ask: 'shapeValue', type, name, value }).text;

export function compileFormula(text, scope) {
  const question = { ask: 'formula', text, values: Object.fromEntries(scope.values), photo: Object.fromEntries(scope.photo) };
  const { message, at, type, maybe } = ask(question);
  if (message) throw Object.assign(new Error(message), { at });
  return { type, maybe, run: ({ values, photo }) => ask({ ...question, facts: { values: Object.fromEntries(values), photo: Object.fromEntries(photo) } }).value };
}
