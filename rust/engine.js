// The engine for JavaScript, in browsers and in Node. Give it the bytes of
// aureliano.wasm; index.js does that for Node.

/** The longest question, in bytes: many times what 20 files of 64 KB need. */
const LONGEST = 16 * 1024 * 1024;
const BROKEN = 'This file could not be read: it is too much for the engine.';

/** The engine stopped in the middle. The next question gets a new one. */
export class EngineStopped extends Error {}

/** start: only for tests. */
export function createEngine(bytes, start = (module) => new WebAssembly.Instance(module).exports) {
  const module = new WebAssembly.Module(bytes);
  let running = null;

  /** One question to the engine: JSON in, JSON out. */
  function ask(question) {
    const asked = new TextEncoder().encode(JSON.stringify(question, (_, v) => (typeof v === 'string' ? v.toWellFormed() : v)));
    if (asked.length > LONGEST) throw new EngineStopped(BROKEN);
    let text;
    try {
      running ??= start(module);
      const { memory, aureliano_alloc, aureliano_ask, aureliano_free } = running, at = aureliano_alloc(asked.length), out = aureliano_alloc(8);
      new Uint8Array(memory.buffer, at, asked.length).set(asked);
      aureliano_ask(at, asked.length, out);
      const [ptr, len] = new Uint32Array(memory.buffer, out, 2);
      text = new TextDecoder().decode(new Uint8Array(memory.buffer, ptr, len));
      aureliano_free(ptr, len);
      aureliano_free(out, 8);
      aureliano_free(at, asked.length);
    } catch (e) {
      running = null; // what is in its memory now is anybody's guess
      throw new EngineStopped(BROKEN, { cause: e });
    }
    const answer = JSON.parse(text);
    if (answer.error) throw new Error(answer.error);
    return answer;
  }
  /** The answer, or what `broken` makes of the message when the engine stopped. */
  function safely(run, broken) {
    try { return run(); } catch (e) { if (e instanceof EngineStopped) return broken({ message: e.message, file: null, line: null, column: null }); throw e; }
  }

  /** Asks again with the files it needs. load(path) gives their text, or null. */
  function withFiles(question, load = () => null) {
    const files = Object.create(null); // a file can be called __proto__
    for (;;) {
      const answer = ask({ ...question, files });
      if (!answer.need) return [answer, files];
      for (const p of answer.need) files[p] = load(p) ?? null;
    }
  }

  const about = ask({ ask: 'about' });
  const { apiVersion: API_VERSION, kinds: KINDS, limits: LIMITS, settings: SETTINGS, moreSettings: MORE_SETTINGS, maskSettings: MASK_SETTINGS, curves: CURVES, photo: PHOTO, shapes: SHAPES, functions: FUNCTIONS, formulaLength: MAX_LENGTH } = about;

  const plain = (o) => (o && typeof o === 'object' ? o : null);
  const wrap = (preset, text, file, files) => preset && { ...preset, render: ({ values, photo } = {}) => {
    const r = safely(() => ask({ ask: 'render', text, file, files, values: plain(values), photo: plain(photo) }), (e) => ({ look: null, shape: null, errors: [{ ...e, file }] }));
    return r.shape || preset.kind === 'Mask' ? r : { look: r.look, errors: r.errors };
  } };

  function compile(source, { file = 'preset.yaml', load } = {}) {
    const text = String(source), [{ preset, errors }, files] = safely(() => withFiles({ ask: 'compile', text, file }, load), (e) => [{ preset: null, errors: [{ ...e, file }] }, {}]);
    return { preset: wrap(preset, text, file, files), errors };
  }

  function apply(list, { photo, load } = {}) {
    const broken = (e) => ({ look: null, masks: null, errors: [e], files: list.map(({ file = 'preset.yaml' }) => ({ file, preset: null, look: null, shape: null, errors: [] })), from: {} });
    let items;
    const r = safely(() => {
      items = list.map(({ file = 'preset.yaml', text, values, load: own = load }) => ({ file, text, values: plain(values), files: withFiles({ ask: 'compile', text, file }, own)[1] }));
      return ask({ ask: 'apply', list: items, photo: plain(photo) });
    }, broken);
    return { ...r, files: r.files.map((f, i) => ({ ...f, preset: f.preset && wrap(f.preset, items[i].text, f.file, items[i].files) })) };
  }

  const update = (text, changes, { file = 'preset.yaml', load, values, photo } = {}) => safely(() => withFiles({ ask: 'update', text, changes, file, values: plain(values), photo: plain(photo) }, load)[0].text, () => null);
  const rename = (text, name) => safely(() => ask({ ask: 'rename', text, name }).text, () => null);
  const toName = (v) => ask({ ask: 'name', name: String(v ?? '') }).text;
  const resolvePath = (from, to) => ask({ ask: 'path', from, to }).text;
  const write = ({ name = '', description = '', look = {} } = {}) => ask({ ask: 'write', name, description, look }).text;
  const writeMask = ({ name = '', shape, look = {} }) => ask({ ask: 'writeMask', name, shape, look }).text;
  const shapeValue = (type, name, value) => ask({ ask: 'shapeValue', type, name, value }).text;

  /** An edit as plain data -> { text, errors }; and the other way around -> { manifest, errors }. */
  const writeManifest = (edit) => safely(() => ask({ ask: 'writeManifest', edit }), (e) => ({ text: null, errors: [e] }));
  const readManifest = (text, { file = 'edit.yaml' } = {}) => safely(() => ask({ ask: 'readManifest', text: String(text), file }), (e) => ({ manifest: null, errors: [{ ...e, file }] }));

  /** The jobs and outputs of a pipeline as plain data. load: as for `compile`. */
  const readPipeline = (text, { file = 'pipeline.yaml', load } = {}) => safely(() => withFiles({ ask: 'readPipeline', text: String(text), file }, load)[0], (e) => ({ pipeline: null, errors: [{ ...e, file }], skipped: [] }));

  /**
   * One job on the picture it starts from: { runs, look, masks, errors }, as from `apply`.
   * photo: the facts of the photo, with the width and height of that picture. runs: false
   * when the job is off for it. Of a blend: only its mask, if it has one.
   */
  const applyJob = (text, job, { file = 'pipeline.yaml', photo, load } = {}) => { const { runs = false, look, masks = null, errors } = safely(() => withFiles({ ask: 'applyJob', text: String(text), job, file, photo: plain(photo) }, load)[0], (e) => ({ look: null, errors: [e] })); return { runs, look, masks, errors }; };
  /** The same text with one job changed, or null. changes: { from, off, use, values }, for a blend { with, amount, mask }, or one of { add: { from, file } }, { add: { from, with, amount } }, { remove: true }, { output: name }, { removeOutput: name }. */
  const updatePipeline = (text, job, changes, { file = 'pipeline.yaml', load } = {}) => safely(() => withFiles({ ask: 'updatePipeline', text: String(text), job, changes, file }, load)[0].text, () => null);

  function compileFormula(text, scope) {
    const question = { ask: 'formula', text, values: Object.fromEntries(scope.values), photo: Object.fromEntries(scope.photo) };
    const { message, at, type, maybe } = ask(question);
    if (message) throw Object.assign(new Error(message), { at });
    return { type, maybe, run: ({ values, photo }) => ask({ ...question, facts: { values: Object.fromEntries(values), photo: Object.fromEntries(photo) } }).value };
  }

  return { ask, API_VERSION, KINDS, LIMITS, SETTINGS, MORE_SETTINGS, MASK_SETTINGS, CURVES, PHOTO, SHAPES, FUNCTIONS, MAX_LENGTH, compile, apply, update, rename, toName, resolvePath, write, writeMask, writeManifest, readManifest, readPipeline, updatePipeline, applyJob, shapeValue, compileFormula };
}
