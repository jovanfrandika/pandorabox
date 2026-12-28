// Changes settings inside a Pandora file and leaves the rest of the text as it
// was: comments, formulas, spacing. The result is checked, not trusted.
import { isMap, isScalar, parseDocument } from 'yaml';
import { toName } from './names.js';
import { compile } from './preset.js';
import { CURVES, MASK_SETTINGS, SETTINGS, SHAPES } from './settings.js';
import { shapeValue } from './write.js';

const LINE = [[0, 0], [1, 1]];
const points = (p) => `[${p.map((q) => `[${q.map((v) => Number(v.toFixed(4))).join(', ')}]`).join(', ')}]`;

const lineEnd = (text, at) => { const n = text.indexOf('\n', at); return n < 0 ? text.length : text[n - 1] === '\r' ? n - 1 : n; };
const splice = (text, from, to, add) => text.slice(0, from) + add + text.slice(to);
const nested = (path, value, indent) => path.map((p, i) => `${i ? `\n${indent}${'  '.repeat(i)}` : ''}${p}:`).join('') + ` ${value}`;
const flow = (path, value) => path.reduceRight((v, p, i) => (i ? `{ ${p}: ${v} }` : `${p}: ${v}`), value);

/** Where a pair stops, not counting comments after it. */
function endOf({ key, value: v }, text) {
  if (v && !v.flow && v.items?.length) {
    const last = v.items.at(-1);
    return isMap(v) ? endOf(last, text) : Math.max(endOf({ key, value: last }, text), last.range[0]);
  }
  return v && v.range[1] > v.range[0] ? v.range[0] + text.slice(v.range[0], v.range[1]).trimEnd().length : text.indexOf(':', key.range[1]) + 1;
}

function put(text, path, value) {
  let map = parseDocument(text, { version: '1.2', schema: 'core' }).contents;
  for (let i = 0; i < path.length; i++) {
    if (!isMap(map) || !map.items.length) return null;
    const pair = map.items.find((p) => isScalar(p.key) && p.key.value === path[i]);
    if (!pair) {
      const rest = path.slice(i);
      if (map.flow) return splice(text, map.range[0] + 1, map.range[0] + 1, ` ${flow(rest, value)},`);
      const first = map.items[0].key.range[0], indent = text.slice(text.lastIndexOf('\n', first - 1) + 1, first);
      const at = lineEnd(text, endOf(map.items.at(-1), text));
      return splice(text, at, at, `\n${indent}${nested(rest, value, indent)}`);
    }
    const v = pair.value, colon = text.indexOf(':', pair.key.range[1]) + 1, empty = !v || (isScalar(v) && v.range[0] === v.range[1]);
    if (i === path.length - 1) {
      return empty ? splice(text, colon, colon, ` ${value}`) : splice(text, v.range[0], Math.max(endOf(pair, text), v.range[0]), value);
    }
    const rest = path.slice(i + 1);
    if (empty) {
      const key = pair.key.range[0], indent = `${text.slice(text.lastIndexOf('\n', key - 1) + 1, key)}  `, at = lineEnd(text, colon);
      return map.flow ? splice(text, colon, colon, ` { ${flow(rest, value)} }`) : splice(text, at, at, `\n${indent}${nested(rest, value, indent)}`);
    }
    if (isMap(v) && !v.items.length) return splice(text, v.range[0], v.range[1], `{ ${flow(rest, value)} }`);
    map = v;
  }
  return null;
}

/**
 * update(text, changes, { file, load, values, photo }) -> the new text, or null
 * when the text has mistakes. changes: part of a finished look, for example
 * { contrast: 10, curves: null }. A formula of a changed setting becomes a number.
 * For a mask also { shape }: part of its shape, for example { shape: { to: [50, 30] } }.
 */
export function update(text, changes, { values, photo, ...where } = {}) {
  const run = (t) => { const { preset } = compile(t, where), r = preset?.render({ values, photo }); return r?.look ? { mask: preset.kind === 'Mask', ...r } : null; };
  const start = run(text);
  if (!start) return null;
  const known = start.mask ? MASK_SETTINGS : SETTINGS;
  const list = known.filter((s) => Number.isFinite(changes[s.key]) && changes[s.key] !== start.look[s.key]).map((s) => [['spec', 'look', ...s.path], String(changes[s.key])]);
  if (!start.mask && changes.curves !== undefined) {
    for (const [name, c] of Object.entries(CURVES)) {
      const want = points(changes.curves?.[c] ?? LINE);
      if (want !== points(start.look.curves?.[c] ?? LINE)) list.push([['spec', 'look', 'curves', name], want]);
    }
  }
  const { type } = start.shape ?? {}, wanted = [];
  for (const [name, v] of Object.entries(start.mask ? changes.shape ?? {} : {})) {
    if (name === 'invert') { if (v !== start.shape.invert) list.push([['spec', 'invert'], String(v)]); wanted.push([name, String(v)]); continue; }
    if (!Object.hasOwn(SHAPES[type], name)) continue;
    const want = shapeValue(type, name, v);
    wanted.push([name, want]);
    if (want !== shapeValue(type, name, start.shape[name])) list.push([['spec', type, name], want]);
  }
  let out = text;
  for (const [path, value] of list) {
    const next = put(out, path, value);
    if (next === null) return null;
    out = next;
  }
  const end = run(out);
  const right = end && known.every(({ key }) => end.look[key] === (Number.isFinite(changes[key]) ? changes[key] : start.look[key])) &&
    (start.mask ? wanted.every(([k, v]) => (k === 'invert' ? String(end.shape.invert) : shapeValue(type, k, end.shape[k])) === v)
      : Object.values(CURVES).every((c) => points(end.look.curves?.[c] ?? LINE) === points((changes.curves === undefined ? start.look : changes).curves?.[c] ?? LINE)));
  return right ? out : null;
}

/** The same text under another name, or null when it has no place for one. */
export function rename(text, name) {
  if (parseDocument(text, { version: '1.2', schema: 'core' }).errors.length) return null;
  const out = put(text, ['metadata', 'name'], toName(name));
  return out !== null && !parseDocument(out, { version: '1.2', schema: 'core' }).errors.length ? out : null;
}
