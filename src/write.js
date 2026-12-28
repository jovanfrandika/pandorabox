// A finished look -> a Pandora file.
import { Document, isSeq } from 'yaml';
import { toName } from './names.js';
import { API_VERSION } from './preset.js';
import { CURVES, MASK_SETTINGS, SETTINGS, SHAPES } from './settings.js';

const isLine = (p) => p.length === 2 && p[0][0] === 0 && p[0][1] === 0 && p[1][0] === 1 && p[1][1] === 1;
const short = (v) => Number(v.toFixed(4));

/** write({ name, description, look }) -> YAML with only the settings that do something. Any text can be the name, see toName. */
export function write({ name = '', description = '', look = {} } = {}) {
  const out = {};
  for (const { path, key } of SETTINGS) {
    if (!Number.isFinite(look[key]) || look[key] === 0) continue;
    let at = out;
    for (const p of path.slice(0, -1)) at = at[p] ??= {};
    at[path.at(-1)] = look[key];
  }
  for (const [name, channel] of Object.entries(CURVES)) {
    const p = look.curves?.[channel];
    if (Array.isArray(p) && !isLine(p)) (out.curves ??= {})[name] = p.map((q) => q.map(short));
  }
  const doc = new Document({ apiVersion: API_VERSION, kind: 'Preset', metadata: { name: toName(name), ...(description && { description }) }, spec: { look: out } }, { version: '1.2', aliasDuplicateObjects: false });
  for (const { value } of doc.getIn(['spec', 'look', 'curves'])?.items ?? []) if (isSeq(value)) for (const point of value.items) point.flow = true;
  return doc.toString({ lineWidth: 0, flowCollectionPadding: false });
}

/** writeMask({ name, shape, look }) -> YAML. shape: as a mask renders it. */
export function writeMask({ name = '', shape, look = {} }) {
  const lines = Object.entries(SHAPES[shape.type]).filter(([k, p]) => JSON.stringify(shape[k]) !== JSON.stringify(p.default)).map(([k]) => `    ${k}: ${shapeValue(shape.type, k, shape[k])}\n`);
  const sets = MASK_SETTINGS.filter(({ key }) => look[key]).map(({ key }) => `    ${key}: ${look[key]}\n`);
  return `apiVersion: ${API_VERSION}\nkind: Mask\nmetadata:\n  name: ${toName(name)}\nspec:\n  ${shape.type}:\n${lines.join('')}${shape.invert ? '  invert: true\n' : ''}  look:\n${sets.join('')}`;
}

/** One part of a shape as YAML: [50%, 12.5%]. */
export function shapeValue(type, name, v) {
  const p = SHAPES[type][name], one = (n) => `${Number(Math.min(p.max, Math.max(p.min, n)).toFixed(2)) + 0}${p.unit ?? ''}`;
  return !p.pair ? one(v) : p.one && one(v[0]) === one(v[1]) ? one(v[0]) : `[${v.map(one).join(', ')}]`;
}
