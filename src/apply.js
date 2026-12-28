// Several presets on one photo, in order. A later one replaces the settings it
// has itself and leaves the others alone.
import { LIMITS, compile } from './preset.js';
import { CURVES, SETTINGS } from './settings.js';

const LINE = [[0, 0], [1, 1]];

/**
 * apply([{ file, text, values }], { photo, load }) -> { look, errors, files, from }.
 * files: what each one gave, in the same order: { file, preset, look, errors }.
 * from: which file a setting comes from, for example { contrast: 1, 'curves.rgb': 0 }.
 * look is null when any file has a mistake. A file can bring its own `load`.
 */
export function apply(list, { photo, load } = {}) {
  const names = new Map(), files = [], from = {};
  for (const { file = 'preset.yaml', text, values, load: own = load } of list) {
    const { preset, errors } = compile(text, { file, load: own });
    const r = preset?.render({ values, photo }) ?? { look: null, errors: [] };
    const all = [...errors, ...r.errors].map((e) => ({ ...e, file: e.file ?? file }));
    if (preset && names.has(preset.name)) all.push({ message: `"${preset.name}" is already the name in ${names.get(preset.name)}. Give one of them another name.`, file, ...preset.at });
    else if (preset) names.set(preset.name, file);
    files.push({ file, preset, look: r.look, errors: all });
  }
  const errors = files.flatMap((f) => f.errors);
  if (list.length > LIMITS.files) errors.push({ message: `At most ${LIMITS.files} files fit on one photo.`, file: null, line: null, column: null });
  if (errors.length) return { look: null, errors, files, from };

  const look = Object.fromEntries(SETTINGS.map((s) => [s.key, 0]));
  look.curves = null;
  files.forEach((f, i) => {
    for (const id of f.preset.sets) {
      from[id] = i;
      if (!id.startsWith('curves.')) { look[id] = f.look[id]; continue; }
      look.curves ??= Object.fromEntries(Object.values(CURVES).map((c) => [c, LINE]));
      look.curves[id.slice(7)] = f.look.curves[id.slice(7)];
    }
  });
  return { look, errors, files, from };
}
