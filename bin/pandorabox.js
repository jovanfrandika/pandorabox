#!/usr/bin/env node
import { readFileSync, realpathSync, statSync } from 'node:fs';
import { basename, dirname, relative, resolve, sep } from 'node:path';
import { LIMITS, PHOTO, apply, compile } from '../src/index.js';

const USAGE = `Usage:
  pandorabox check <file>...       Look for mistakes
  pandorabox values <file>         List the values you can change
  pandorabox render <file>... [--set name=value]... [--photo name=value]...
                                   Print the finished settings as JSON

With several files, a later one replaces the settings of the ones before it, and
--set needs the name of the preset or mask: --set film.strength=30

Facts about the photo: ${Object.keys(PHOTO).join(', ')}`;

const stop = (message) => { console.error(message); process.exit(2); };

// `extends` can reach files in the folder you are in, or the preset's own
// folder when it is somewhere else. A link that points outside is refused.
function open(path) {
  let real;
  try { real = realpathSync(path); } catch { stop(`Cannot find ${path}`); }
  const cwd = realpathSync('.');
  const root = real.startsWith(cwd + sep) ? cwd : dirname(real);
  const read = (p) => {
    try {
      const full = realpathSync(resolve(root, p));
      if (!full.startsWith(root === sep ? sep : root + sep)) return null;
      const s = statSync(full);
      return s.isFile() && s.size <= LIMITS.fileSize * 4 ? readFileSync(full, 'utf8') : null;
    } catch { return null; }
  };
  const file = relative(root, real).split(sep).join('/') || basename(real);
  const text = read(file);
  if (text === null) stop(`Cannot read ${path}. It must be a file of at most ${LIMITS.fileSize / 1024} KB.`);
  return { file, text, load: read };
}

// Names and messages can come from a stranger's file: no terminal codes.
const safe = (s) => String(s).replace(/\p{C}/gu, '');
const show = (e) => console.error(safe(e.file && e.line ? `${e.file}:${e.line}:${e.column}  ${e.message}` : e.message));

function assign(list, types) {
  const out = {};
  for (const item of list) {
    const at = item.indexOf('='), k = item.slice(0, at), v = item.slice(at + 1);
    if (at < 1) stop(`Write name=value, not ${item}`);
    if (!types.has(k)) stop(`There is no "${k}". Use one of: ${[...types.keys()].join(', ') || '(none)'}`);
    const type = types.get(k);
    if (type === 'number' && (!v.trim() || !Number.isFinite(+v))) stop(`${k} must be a number`);
    if (type === 'yes/no' && v !== 'true' && v !== 'false') stop(`${k} must be true or false`);
    out[k] = type === 'number' ? +v : type === 'yes/no' ? v === 'true' : v;
  }
  return out;
}

const [command, ...args] = process.argv.slice(2);
if (!command || command === 'help' || command === '--help') { console.log(USAGE); process.exit(0); }
if (!['check', 'values', 'render'].includes(command)) stop(USAGE);
const files = [], options = { '--set': [], '--photo': [] };
for (let i = 0; i < args.length; i++) {
  if (command === 'render' && Object.hasOwn(options, args[i])) options[args[i]].push(args[++i] ?? '');
  else if (args[i].startsWith('--')) stop(`Unknown option ${args[i]}`);
  else files.push(args[i]);
}
if (!files.length || (command === 'values' && files.length > 1)) stop(USAGE);

if (command === 'render') {
  const list = files.map(open), presets = list.map((f) => compile(f.text, f).preset), one = list.length === 1;
  const types = new Map(presets.flatMap((p) => (p?.values ?? []).map((d) => [one ? d.key : `${p.name}.${d.key}`, d.type])));
  // With a mistake in a file its values are not known: show the mistake instead.
  const set = Object.entries(presets.every(Boolean) ? assign(options['--set'], types) : {});
  const { look, masks, errors } = apply(list.map((f, i) => {
    const before = one ? '' : `${presets[i]?.name}.`;
    return { ...f, values: Object.fromEntries(set.filter(([k]) => k.startsWith(before)).map(([k, v]) => [k.slice(before.length), v])) };
  }), { photo: assign(options['--photo'], new Map(Object.entries(PHOTO))) });
  errors.forEach(show);
  if (look) console.log(JSON.stringify(masks.length ? { ...look, masks: masks.map((m) => ({ name: m.name, shape: m.shape, look: m.look })) } : look, null, 2));
  process.exit(look ? 0 : 1);
}

let failed = false;
for (const f of files) {
  const from = open(f), { preset, errors } = compile(from.text, from);
  const all = [...errors, ...(preset?.render().errors ?? [])];
  all.forEach(show);
  if (all.length) { failed = true; continue; }
  if (command === 'check') console.log(`${safe(f)}: fine`);
  else for (const d of preset.values) console.log(safe(`${d.key} (${d.type}) = ${d.default}${d.type === 'number' ? `, ${d.min} to ${d.max}` : d.options ? `, one of: ${d.options.join(', ')}` : ''}${d.label ? `  ${d.label}` : ''}`));
}
process.exit(failed ? 1 : 0);
