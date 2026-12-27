// A finished look -> a Pandora file.
import { Document, isSeq } from 'yaml';
import { CURVES, SETTINGS } from './settings.js';

const isLine = (p) => p.length === 2 && p[0][0] === 0 && p[0][1] === 0 && p[1][0] === 1 && p[1][1] === 1;
const short = (v) => Number(v.toFixed(4));

/** write({ name, description, look }) -> YAML with only the settings that do something. */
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
  const doc = new Document({ pandora: 1, ...(name && { name }), ...(description && { description }), look: out }, { version: '1.2', aliasDuplicateObjects: false });
  for (const { value } of doc.getIn(['look', 'curves'])?.items ?? []) if (isSeq(value)) for (const point of value.items) point.flow = true;
  return doc.toString({ lineWidth: 0, flowCollectionPadding: false });
}
