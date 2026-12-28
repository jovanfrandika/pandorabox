// Changes settings inside a Pandora file and leaves the rest of the text as it
// was: comments, formulas, spacing. The result is checked, not trusted.
import { isMap, isScalar, parseDocument } from 'yaml';
import { toName } from './names.js';
import { compile } from './preset.js';
import { CURVES, SETTINGS } from './settings.js';

const LINE = [[0, 0], [1, 1]];
const points = (p) => `[${p.map((q) => `[${q.map((v) => Number(v.toFixed(4))).join(', ')}]`).join(', ')}]`;

const lineEnd = (text, at) => { const n = text.indexOf('\n', at); return n < 0 ? text.length : text[n - 1] === '\r' ? n - 1 : n; };
const splice = (text, from, to, add) => text.slice(0, from) + add + text.slice(to);
const nested = (path, value, indent) => path.map((p, i) => `${i ? `\n${indent}${'  '.repeat(i)}` : ''}${p}:`).join('') + ` ${value}`;
const flow = (path, value) => path.reduceRight((v, p, i) => (i ? `{ ${p}: ${v} }` : `${p}: ${v}`), value);

/** Where a pair stops, not counting comments after it. */
function endOf(pair, text) {
  const v = pair.value;
  if (v && !v.flow && v.items?.length) return isMap(v) ? endOf(v.items.at(-1), text) : v.range[0] + text.slice(v.range[0], v.range[1]).trimEnd().length;
  return v && v.range[1] > v.range[0] ? v.range[1] : text.indexOf(':', pair.key.range[1]) + 1;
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
      return empty ? splice(text, colon, colon, ` ${value}`) : splice(text, v.range[0], v.range[0] + text.slice(v.range[0], v.range[1]).trimEnd().length, value);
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
 */
export function update(text, changes, { values, photo, ...where } = {}) {
  const start = compile(text, where).preset?.render({ values, photo }).look;
  if (!start) return null;
  const list = SETTINGS.filter((s) => Number.isFinite(changes[s.key]) && changes[s.key] !== start[s.key]).map((s) => [['spec', 'look', ...s.path], String(changes[s.key])]);
  if (changes.curves !== undefined) {
    for (const [name, c] of Object.entries(CURVES)) {
      const want = points(changes.curves?.[c] ?? LINE);
      if (want !== points(start.curves?.[c] ?? LINE)) list.push([['spec', 'look', 'curves', name], want]);
    }
  }
  let out = text;
  for (const [path, value] of list) {
    const next = put(out, path, value);
    if (next === null) return null;
    out = next;
  }
  const end = compile(out, where).preset?.render({ values, photo }).look;
  const right = end && SETTINGS.every(({ key }) => end[key] === (Number.isFinite(changes[key]) ? changes[key] : start[key])) &&
    Object.values(CURVES).every((c) => points(end.curves?.[c] ?? LINE) === points((changes.curves === undefined ? start : changes).curves?.[c] ?? LINE));
  return right ? out : null;
}

/** The same text under another name, or null when it has no place for one. */
export function rename(text, name) {
  if (parseDocument(text, { version: '1.2', schema: 'core' }).errors.length) return null;
  const out = put(text, ['metadata', 'name'], toName(name));
  return out !== null && !parseDocument(out, { version: '1.2', schema: 'core' }).errors.length ? out : null;
}
