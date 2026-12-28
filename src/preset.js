// Reads a Pandora file, and the ones it extends, into a preset that can be
// rendered for a photo. Nothing here throws on a bad file: problems come back
// as a list, each with a place in the text.
import { LineCounter, isAlias, isMap, isScalar, isSeq, parseDocument, visit } from 'yaml';
import { FormulaError, compileFormula, suggest } from './formula.js';
import { NAME, toName } from './names.js';
import { CURVES, MASK_SETTINGS, PHOTO, SETTINGS, SHAPES } from './settings.js';

export const API_VERSION = 'pandora/v1', KINDS = Object.freeze(['Preset', 'Mask']);

export const LIMITS = Object.freeze({ fileSize: 64 * 1024, nesting: 40, files: 20, masks: 8, extends: 8, values: 50, options: 50, text: 200, points: 16, gap: 0.01, errors: 50 });

const BY_PATH = new Map(SETTINGS.map((s) => [s.path.join('.'), s]));
const GROUPS = new Map(); // '' | 'mixer' | 'mixer.red' ... -> names allowed inside
for (const { path } of SETTINGS) {
  path.forEach((name, i) => {
    const group = path.slice(0, i).join('.');
    if (!GROUPS.has(group)) GROUPS.set(group, new Set());
    GROUPS.get(group).add(name);
  });
}
GROUPS.get('').add('curves');
const PHOTO_TYPES = new Map(Object.entries(PHOTO));
const TYPES = ['number', 'text', 'yes/no', 'choice'];
const typeOf = (v) => (typeof v === 'number' ? 'number' : typeof v === 'boolean' ? 'yes/no' : typeof v === 'string' ? 'text' : null);
const formulaType = (type) => (type === 'choice' ? 'text' : type);
const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));

/** A path in `extends`, relative to the file it is in. null when it leaves the folder. */
export function resolvePath(from, to) {
  if (typeof to !== 'string' || !to || to.length > 300 || /^\/|[\\:\0]/.test(to)) return null;
  const parts = from.split('/').slice(0, -1);
  for (const p of to.split('/')) {
    if (p === '' || p === '.') continue;
    if (p === '..') { if (!parts.length) return null; parts.pop(); } else parts.push(p);
  }
  return parts.join('/') || null;
}

/** One file as YAML, with a way to report problems in it. */
function open(text, file, errors) {
  const lines = new LineCounter();
  const reportTo = (list, message, at = 0) => {
    if (list.length >= LIMITS.errors) return; // more are not looked for
    const { line, col } = lines.linePos(Math.min(at, text.length));
    list.push({ message, file, line: Math.max(1, line), column: Math.max(1, col) });
  };
  const report = (message, at) => reportTo(errors, message, at);
  const src = { text, file, report, reportTo, root: null };
  if (text.length > LIMITS.fileSize) { report(`This file is too big. The limit is ${LIMITS.fileSize / 1024} KB.`); return src; }
  // The parser calls itself for every level, so refuse absurd nesting first.
  let level = 0;
  const nul = text.indexOf('\0');
  if (nul >= 0) { report('This file has a character that cannot be in a text.', nul); return src; }
  for (let i = 0; i < text.length; i++) {
    if (text[i] === '[' || text[i] === '{') { if (++level > LIMITS.nesting) { report('Too many brackets inside each other.', i); return src; } } else if (text[i] === ']' || text[i] === '}') level = Math.max(0, level - 1);
  }
  if (/^[ \t]*(?:[-?:][ \t]+){20}/m.test(text) || /^[ \t]{200}/m.test(text)) { report('This file is nested too deeply.'); return src; }

  const doc = parseDocument(text, { lineCounter: lines, prettyErrors: false, version: '1.2', schema: 'core' });
  for (const e of [...doc.errors, ...doc.warnings]) {
    if (e.code === 'MULTIPLE_DOCS') { report('One preset or mask per file. Put the part after "---" in a file of its own.', e.pos[0]); continue; }
    const formula = /^[^\n#]*:\s*=/.test(text.slice(text.lastIndexOf('\n', e.pos[0] - 1) + 1).split('\n')[0]);
    report(e.message.replace(/\.?$/, '.') + (formula ? ' If the formula contains ": " or " #", put quotes around all of it.' : ''), e.pos[0]);
  }
  if (errors.length) return src;
  visit(doc, (_, n) => {
    if (isAlias(n) || n?.anchor) report('Anchors and aliases (& and *) are not supported. Use values instead.', n.range?.[0]);
    else if (n?.tag && n.srcToken?.type !== undefined) report('Tags (!) are not supported.', n.range?.[0]);
  });
  if (doc.contents && !isMap(doc.contents) && !(isScalar(doc.contents) && doc.contents.value === null)) report(`A Pandora file starts with "apiVersion: ${API_VERSION}".`, doc.contents.range?.[0]);
  else if (isMap(doc.contents)) src.root = doc.contents;
  return src;
}

const isEmpty = (n) => n === null || (isScalar(n) && n.value === null);

/** [name, value node, position] of each entry in a map; reports names not in `known`. */
function entries(node, src, known, what) {
  if (isEmpty(node)) return [];
  if (!isMap(node)) { src.report(`${what} needs settings inside it, one per line.`, node.range?.[0]); return []; }
  const out = [];
  for (const { key, value } of node.items) {
    const at = key?.range?.[0] ?? node.range[0], name = isScalar(key) ? String(key.value) : '';
    if (known && !known.has(name)) src.report(`${what} has no "${name.slice(0, 40)}".${suggest(name, [...known])}`, at);
    else out.push([name, value, at]);
  }
  return out;
}

function text(node, src, what, max = LIMITS.text) {
  const v = isScalar(node) ? node.value : undefined;
  if (v === null || v === undefined && node === null) return '';
  if (typeof v !== 'string' && typeof v !== 'number') { src.report(`${what} must be text.`, node.range?.[0]); return ''; }
  if (String(v).length > max) { src.report(`${what} can have at most ${max} characters.`, node.range?.[0]); return ''; }
  return String(v);
}

/** A number or a formula -> { run(ctx), src, at }, or null after reporting. */
function amount(node, src, scope, min, max, what) {
  const at = node?.range?.[0] ?? 0;
  const v = isScalar(node) ? node.value : undefined;
  if (typeof v === 'number') {
    if (!(v >= min && v <= max)) { src.report(`${what} goes from ${min} to ${max}.`, at); return null; }
    return { run: () => v, src, at };
  }
  if (typeof v !== 'string' || !v.startsWith('=')) {
    src.report(isMap(node) || isSeq(node) ? `${what} needs one number or a formula.` : `${what} needs a number or a formula that starts with "=".`, at);
    return null;
  }
  try {
    const f = compileFormula(v.slice(1), scope);
    if (f.type !== 'number') throw new FormulaError(`${what} needs a number but this formula gives a ${f.type}.`, f.at);
    if (f.maybe) throw new FormulaError('The photo may not say this. Add a fallback, like (photo.iso ?? 100).', f.at);
    return { run: f.run, src, at };
  } catch (e) {
    if (!(e instanceof FormulaError)) throw e;
    // Exact when the formula is written on one line without quotes.
    const plain = src.text.startsWith(v, at);
    src.report(e.message, plain ? at + 1 + e.at : at);
    return null;
  }
}

/** A number with a %, or a formula. */
function percent(node, src, scope, { min, max }, what) {
  const v = isScalar(node) ? node.value : undefined, at = node?.range?.[0] ?? 0;
  if (typeof v === 'number') { src.report(`${what} is in %, like ${v}%.`, at); return null; }
  const n = /^-?\d+(\.\d+)?%$/.test(v) ? parseFloat(v) : null;
  if (n === null) return amount(node, src, scope, min, max, what);
  if (n < min || n > max) { src.report(`${what} goes from ${min}% to ${max}%.`, at); return null; }
  return { run: () => n, src, at };
}

function readShape(type, node, src, scope, out) {
  const known = SHAPES[type];
  if (out.type !== type) { out.type = type; out.parts = new Map(); }
  for (const [name, v, at] of entries(node, src, new Set(Object.keys(known)), `"${type}"`)) {
    const p = known[name], what = `"${name}"`, read = p.unit ? percent : (n, s, c, { min, max }, w) => amount(n, s, c, min, max, w);
    let nodes = [v];
    if (p.pair && !(p.one && isScalar(v) && v.value !== null)) {
      nodes = isSeq(v) ? v.items : [];
      if (nodes.length !== 2) { src.report(p.one ? `${what} is one size, like 30%, or a width and a height, like [30%, 40%].` : `${what} is a place: across and down, like [50%, 0%].`, v?.range?.[0] ?? at); continue; }
    }
    const all = nodes.map((n) => (n?.range ? read(n, src, scope, p, what) : (src.report(`${what} needs a number.`, at), null)));
    if (all.every(Boolean)) out.parts.set(name, { nodes: all, src, at: v.range[0] });
  }
}

const DEFINITION = new Set(['type', 'default', 'min', 'max', 'label', 'options']);

function readValues(node, src, values) {
  for (const [key, v, at] of entries(node, src, null, '"values"')) {
    if (!/^[a-z][A-Za-z0-9]{0,39}$/.test(key)) { src.report('The name of a value starts with a small letter and has only letters and numbers.', at); continue; }
    const before = values.get(key);
    const def = before ? { ...before } : { key, type: null, default: undefined, label: '' };
    const nodes = new Map();
    let ok = true;
    const fail = (message, where) => { src.report(message, where ?? at); ok = false; };

    if (isMap(v)) {
      for (const [k, n] of entries(v, { report: fail }, DEFINITION, `"${key}"`)) nodes.set(k, n);
    } else nodes.set('default', v);
    const get = (k) => (isScalar(nodes.get(k)) ? nodes.get(k).value : undefined);
    const where = (k) => nodes.get(k)?.range?.[0];

    if (nodes.has('label')) def.label = text(nodes.get('label'), src, 'A label', 60);
    if (nodes.has('type')) {
      if (!TYPES.includes(get('type'))) { fail(`The type is one of: ${TYPES.join(', ')}.`, where('type')); continue; }
      if (before && before.type !== get('type')) { fail(`"${key}" is already a ${before.type} in the preset this one extends.`, where('type')); continue; }
      def.type = get('type');
    }
    if (nodes.has('options')) {
      const list = nodes.get('options');
      const opts = isSeq(list) ? list.items.map((n) => (isScalar(n) ? n.value : null)) : [];
      if (!opts.length || opts.length > LIMITS.options || opts.some((o) => typeof o !== 'string' || o.length > LIMITS.text)) { fail('"options" is a list of texts, like [soft, hard].', where('options')); continue; }
      if (def.type && def.type !== 'choice') { fail('Only a choice has options.', where('options')); continue; }
      def.type = 'choice';
      def.options = opts;
      def.default ??= opts[0];
    }
    if (nodes.has('default')) def.default = get('default');
    def.type ??= typeOf(def.default);
    if (!def.type) { fail(`"${key}" needs a default: a number, text, true or false.`, where('default')); continue; }
    if (def.type === 'choice' && !def.options) { fail('A choice needs "options".'); continue; }
    if (def.type === 'number') {
      for (const k of ['min', 'max']) {
        if (nodes.has(k)) { if (Number.isFinite(get(k))) def[k] = get(k); else fail(`"${k}" must be a number.`, where(k)); }
      }
      def.min ??= Math.min(0, Number.isFinite(def.default) ? def.default : 0);
      def.max ??= Math.max(100, Number.isFinite(def.default) ? def.default : 0);
      if (def.min >= def.max) fail('"min" must be less than "max".', where('min') ?? where('max'));
    } else if (nodes.has('min') || nodes.has('max')) fail('Only a number has "min" and "max".', where('min') ?? where('max'));
    if (!ok) continue;
    const problem = badValue(def, def.default);
    if (problem) { fail(problem, where('default')); continue; }
    if (!before && values.size >= LIMITS.values) { fail(`A preset can have at most ${LIMITS.values} values.`); continue; }
    values.set(key, def);
  }
}

/** Why v cannot be the value of def, or ''. */
function badValue(def, v) {
  const type = formulaType(def.type);
  if (typeOf(v) !== type || (type === 'number' && !Number.isFinite(v))) return `"${def.key}" must be a ${type}.`;
  if (def.type === 'number' && (v < def.min || v > def.max)) return `"${def.key}" goes from ${def.min} to ${def.max}.`;
  if (def.type === 'choice' && !def.options.includes(v)) return `"${def.key}" is one of: ${def.options.join(', ')}.`;
  if (def.type === 'text' && v.length > LIMITS.text) return `"${def.key}" can have at most ${LIMITS.text} characters.`;
  return '';
}

function readLook(node, src, scope, out, path = []) {
  const group = path.join('.');
  for (const [name, v, at] of entries(node, src, GROUPS.get(group), group ? `"${group}"` : '"look"')) {
    if (!group && name === 'curves') { readCurves(v, src, scope, out.curves); continue; }
    const here = [...path, name], id = here.join('.');
    if (GROUPS.has(id)) { readLook(v, src, scope, out, here); continue; }
    const s = BY_PATH.get(id);
    const n = v?.range ? amount(v, src, scope, s.min, s.max, `"${id}"`) : (src.report(`"${id}" needs a number.`, at), null);
    if (n) out.settings.set(s.key, n);
  }
}

function readCurves(node, src, scope, out) {
  for (const [name, v, at] of entries(node, src, new Set(Object.keys(CURVES)), '"curves"')) {
    const points = isSeq(v) ? v.items : [];
    if (points.length < 2 || points.length > LIMITS.points || !points.every((p) => isSeq(p) && p.items.length === 2)) {
      src.report(`A curve is a list of 2 to ${LIMITS.points} points, like [[0, 0], [1, 1]].`, v?.range?.[0] ?? at);
      continue;
    }
    const read = points.map((p) => p.items.map((n) => amount(n, src, scope, 0, 1, 'A point of a curve')));
    if (read.flat().every(Boolean)) out.set(CURVES[name], { points: read, src, at: v.range[0] });
  }
}

const TOP = new Set(['apiVersion', 'kind', 'metadata', 'spec']), METADATA = new Set(['name', 'description']), SPEC = {
  Preset: new Set(['extends', 'values', 'look']), Mask: new Set(['extends', 'values', ...Object.keys(SHAPES), 'invert', 'look']),
};
const IN_MASK = new Set(MASK_SETTINGS.map((s) => s.key));

/**
 * compile(text, { file, load }) -> { preset, errors }.
 * load(path) gives the text of a file named in `extends`, or null.
 * preset is null when there are errors, else:
 *   { kind, name, description, values: [{ key, type, default, label, min, max, options }],
 *     sets: the settings it has, like ['contrast', 'curves.rgb'], at: the place of its name,
 *     render({ values, photo }) -> { look, errors } }
 * A mask also gives { shape }: { type: 'linear', from, to, invert } or
 * { type: 'radial', at, size, turn, feather, invert }, see SHAPES.
 */
export function compile(source, { file = 'preset.yaml', load = () => null } = {}) {
  const errors = [], values = new Map(), look = { settings: new Map(), curves: new Map() }, shape = { type: null, parts: new Map(), invert: false };
  let kind = null, name = '', description = '', place = null;

  function read(content, path, chain, misfit) {
    const src = open(content, path, errors);
    if (errors.length) return;
    const version = src.root?.get('apiVersion', true);
    if (!isScalar(version) || version.value !== API_VERSION) { src.report(`Start the file with "apiVersion: ${API_VERSION}".`, version?.range?.[0]); return; }
    const map = (node, known, what) => new Map(entries(node ?? null, src, known, what).map(([k, v]) => [k, v]));
    const top = map(src.root, TOP, 'A Pandora file'), said = top.get('kind');
    if (!isScalar(said) || !KINDS.includes(said.value)) { src.report('The second line is "kind: Preset" or "kind: Mask".', said?.range?.[0]); return; }
    kind ??= said.value;
    if (kind !== said.value) { misfit(); return; }
    const meta = map(top.get('metadata'), METADATA, '"metadata"'), spec = map(top.get('spec'), SPEC[kind], `The spec of a ${kind.toLowerCase()}`);

    if (!isEmpty(spec.get('extends') ?? null)) {
      const node = spec.get('extends'), to = isScalar(node) ? resolvePath(path, node.value) : null;
      if (!to) { src.report('"extends" is the path of one file in the same folder or project, like base/film.yaml.', node.range?.[0]); return; }
      if (chain.includes(to)) { src.report('These presets extend each other in a circle.', node.range[0]); return; }
      if (chain.length > LIMITS.extends) { src.report(`Presets can extend each other at most ${LIMITS.extends} times.`, node.range[0]); return; }
      const parent = load(to);
      if (typeof parent !== 'string') { src.report(`Cannot find "${to.slice(0, 100)}".`, node.range[0]); return; }
      read(parent, to, [...chain, to], () => src.report(`A ${kind.toLowerCase()} can only extend another ${kind.toLowerCase()}.`, node.range[0]));
      if (errors.length) return;
    }
    name = text(meta.get('name') ?? null, src, 'The name');
    const at = meta.get('name')?.range?.[0] ?? top.get('metadata')?.range?.[0];
    if (!name) src.report('Give it a name under "metadata", like "name: night-street".', at);
    else if (!NAME.test(name)) src.report(`A name has small letters, numbers and dashes, at most 40, like "${toName(name)}".`, at);
    const spot = [];
    src.reportTo(spot, '', at);
    place = { line: spot[0].line, column: spot[0].column };
    description = text(meta.get('description') ?? null, src, 'The description', 500);
    readValues(spec.get('values') ?? null, src, values);
    if (errors.length) return; // or every formula that uses a broken value complains too
    const scope = { values: new Map([...values].map(([k, d]) => [k, formulaType(d.type)])), photo: PHOTO_TYPES };
    if (kind === 'Preset') { readLook(spec.get('look') ?? null, src, scope, look); return; }
    for (const [key, v, at] of entries(spec.get('look') ?? null, src, IN_MASK, 'The look of a mask')) {
      const n = v?.range ? amount(v, src, scope, -100, 100, `"${key}"`) : (src.report(`"${key}" needs a number.`, at), null);
      if (n) look.settings.set(key, n);
    }
    const types = Object.keys(SHAPES).filter((t) => spec.has(t));
    if (types.length > 1) src.report('A mask has one shape: "linear" or "radial".', spec.get(types[1])?.range?.[0]);
    else if (types.length) readShape(types[0], spec.get(types[0]), src, scope, shape);
    const invert = spec.get('invert') ?? null;
    if (!isEmpty(invert)) { if (typeof invert.value === 'boolean') shape.invert = invert.value; else src.report('"invert" is true or false.', invert.range?.[0]); }
    // Only the file itself has to be complete, not the ones it extends.
    if (chain.length > 1 || errors.length) return;
    if (!shape.type) { src.report('A mask needs a shape: "linear" or "radial".', top.get('spec')?.range?.[0]); return; }
    const missing = Object.entries(SHAPES[shape.type]).find(([k, p]) => !p.default && p.default !== 0 && !shape.parts.has(k));
    if (missing) src.report(`"${shape.type}" needs "${missing[0]}", like ${missing[1].one ? '30%' : missing[0] === 'to' ? '[50%, 40%]' : '[50%, 0%]'}.`, spec.get(shape.type)?.range?.[0]);
  }

  read(String(source).replace(/^\uFEFF/, ''), file, [file]);
  if (errors.length) return { preset: null, errors };
  return { preset: { kind, name, description, values: [...values.values()].map((d) => ({ ...d })), sets: [...look.settings.keys(), ...[...look.curves.keys()].map((c) => `curves.${c}`)], at: place, render: (input) => render(values, look, kind === 'Mask' ? shape : null, input) }, errors };
}

function render(defs, look, shape, { values: given = {}, photo: facts = {} } = {}) {
  const errors = [];
  const plain = (message) => errors.push({ message, file: null, line: null, column: null });
  const values = new Map([...defs].map(([k, d]) => [k, d.default]));
  for (const [k, v] of Object.entries(given ?? {})) {
    const def = defs.get(k);
    const problem = def ? badValue(def, v) : `This preset has no value "${k.slice(0, 40)}".${suggest(k, [...defs.keys()])}`;
    if (problem) plain(problem); else values.set(k, v);
  }
  // A fact of the wrong type counts as missing: photos often carry nonsense.
  const photo = new Map();
  for (const [k, type] of PHOTO_TYPES) {
    const v = Object.hasOwn(facts ?? {}, k) ? facts[k] : null;
    photo.set(k, typeOf(v) === type && (type !== 'number' || Number.isFinite(v)) ? v : null);
  }
  const ctx = { values, photo };
  const number = (a, min, max) => {
    const v = a.run(ctx);
    if (!Number.isFinite(v)) { a.src.reportTo(errors, 'This formula does not give a number. Does it divide by zero?', a.at); return 0; }
    return clamp(v, min, max);
  };

  const out = {};
  for (const s of shape ? MASK_SETTINGS : SETTINGS) {
    const a = look.settings.get(s.key);
    out[s.key] = a ? Math.round(number(a, s.min, s.max)) + 0 : 0;
  }
  if (shape) {
    const made = { type: shape.type };
    for (const [name, p] of Object.entries(SHAPES[shape.type])) {
      const part = shape.parts.get(name);
      if (!part) { made[name] = p.default; continue; }
      const got = part.nodes.map((n) => Number(number(n, p.min, p.max).toFixed(4)) + 0);
      made[name] = p.pair ? got.length === 2 ? got : [got[0], got[0]] : got[0];
    }
    if (made.from && made.from.join() === made.to.join()) { const { src, at } = shape.parts.get('to'); src.reportTo(errors, '"from" and "to" are the same place.', at); }
    return errors.length ? { look: null, shape: null, errors } : { look: out, shape: { ...made, invert: shape.invert }, errors };
  }
  out.curves = null;
  for (const [channel, c] of look.curves) {
    const points = c.points.map((p) => p.map((a) => number(a, 0, 1)));
    if (points.some((p, i) => i && p[0] - points[i - 1][0] < LIMITS.gap - 1e-9)) {
      c.src.reportTo(errors, `The points of a curve go from left to right, at least ${LIMITS.gap} apart.`, c.at);
      continue;
    }
    out.curves ??= { rgb: [[0, 0], [1, 1]], r: [[0, 0], [1, 1]], g: [[0, 0], [1, 1]], b: [[0, 0], [1, 1]] };
    out.curves[channel] = points;
  }
  return { look: errors.length ? null : out, errors };
}
