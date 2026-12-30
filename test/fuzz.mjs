// Damaged and random files for a while. Nothing may throw, hang, reach outside
// the ranges, or disagree with itself. SEED=n repeats a run, TIME=seconds.
import assert from 'node:assert/strict';
import { CURVES, FUNCTIONS, LIMITS, MORE_SETTINGS, SETTINGS, SHAPES, apply, compile, readPipeline, update, write, writeMask } from './engine.js';
import { built, damaged, files, load, photo, pipelines, random, texts } from './random.mjs';

const { r, int, pick, SEED } = random(), END = Date.now() + (Number(process.env.TIME) || 30) * 1000, tools = { r, int, pick };

function inRange(look) {
  for (const { key, min, max } of SETTINGS) assert.ok(Number.isInteger(look[key]) && look[key] >= min && look[key] <= max && !Object.is(look[key], -0), `${key} = ${look[key]}`);
  for (const { key, min, max } of MORE_SETTINGS) assert.ok(!(key in look) || (look.process === 2 && Number.isInteger(look[key]) && look[key] >= min && look[key] <= max), `${key} = ${look[key]}`);
  for (const c of look.curves ? Object.values(CURVES) : []) assert.ok(look.curves[c].length >= 2 && look.curves[c].flat().every((v) => v >= 0 && v <= 1));
}

function lies({ crop = [0, 0, 100, 100], turn = 0, straighten = 0, perspectiveVertical: v = 0, perspectiveHorizontal: h = 0, longSide = 0, lensDistortion: bend = 0, lensDarkCorners: dark = 0, lensPurpleFringes: purple = 0, lensGreenFringes: green = 0 }) {
  assert.ok(Math.abs(bend) <= 100 && Math.abs(dark) <= 100 && [purple, green].every((v) => v >= 0 && v <= 100), 'lens');
  assert.ok([0, 90, 180, 270].includes(turn) && Math.abs(straighten) <= 45 && Math.abs(v) <= 100 && Math.abs(h) <= 100, 'turned');
  assert.ok(crop.length === 4 && crop.every((n) => n >= 0 && n <= 100) && crop[0] < crop[2] && crop[1] < crop[3], `crop ${crop}`);
  assert.ok(Number.isInteger(longSide) && longSide >= 0 && longSide <= 65535, 'long side');
}

let runs = 0, fine = 0, piped = 0, text = '', slowest = 0;
try {
  assert.ok(FUNCTIONS.length);
  while (Date.now() < END) {
    if (r() < 0.1) {
      const file = 'pipeline.yaml', start = performance.now();
      text = damaged(pick(pipelines), tools);
      const { pipeline, errors } = readPipeline(text, { file, load });
      assert.equal(!pipeline, errors.length > 0);
      for (const e of errors) assert.ok(e.message && e.line >= 1 && e.column >= 1);
      if (pipeline) {
        const { jobs, outputs } = pipeline, before = (n) => jobs.find((j) => j.name === n);
        assert.ok(jobs.length && jobs.length <= LIMITS.jobs && outputs.every((o) => before(o.from)));
        const ends = (j, open = []) => { assert.ok(!open.includes(j), 'a circle'); for (const n of [j.from, j.blend?.with ?? null]) if (n !== null) { assert.ok(before(n), 'no such job'); ends(before(n), [...open, j]); } };
        for (const j of jobs) { ends(j); assert.ok(j.blend ? !j.use.length && j.blend.amount >= 0 && j.blend.amount <= 100 && j.blend.with !== j.from : j.use.length, 'use or blend'); }
        piped++;
      }
      slowest = Math.max(slowest, performance.now() - start);
      runs++;
      continue;
    }
    const file = pick(files);
    const masked = texts[file].includes('kind: Mask'), lying = texts[file].includes('kind: Geometry');
    if (masked || lying || r() < 0.6) text = damaged(texts[file], tools);
    else { text = built(tools); assert.deepEqual(compile(text).errors, [], 'a right formula was refused'); }
    const start = performance.now(), { preset, errors } = compile(text, { file, load }), facts = photo(tools);
    assert.equal(!preset, errors.length > 0);
    for (const e of errors) assert.ok(e.message && e.line >= 1 && e.column >= 1);
    const out = preset?.render({ photo: facts });
    if (out) {
      assert.equal(!out.look, out.errors.length > 0);
      assert.deepEqual(preset.render({ photo: facts }), out, 'not the same twice');
    }
    // On top of another file: its own settings win, the rest is what was there.
    const under = pick(files), both = apply([{ file: under, text: texts[under] }, { file, text }], { photo: facts, load });
    assert.equal(!both.look, both.errors.length > 0);
    if (both.look && masked) assert.ok(both.masks.length && both.files[1].look.exposure === both.masks.at(-1).look.exposure);
    else if (both.look) {
      inRange(both.look);
      if (both.look.geometry) lies(both.look.geometry);
      if (!both.masks.length && ![file, under].some((f) => texts[f].includes('kind: Geometry'))) for (const { key } of SETTINGS) assert.equal(both.look[key], both.files[preset.sets.includes(key) ? 1 : 0].look[key], `applied ${key}`);
    }
    if (out?.shape) {
      fine++;
      const { type, invert, ...parts } = out.shape, s = { ...parts, invert };
      for (const [k, p] of Object.entries(SHAPES[type])) for (const v of [parts[k]].flat()) assert.ok(v >= p.min && v <= p.max, `${k} = ${v}`);
      const again = compile(writeMask({ name: preset.name, ...out })).preset.render(), near = (a, b) => [a].flat().every((v, i) => Math.abs(v - [b].flat()[i]) < 0.006);
      assert.deepEqual(again.look, out.look);
      for (const k of Object.keys(parts)) assert.ok(near(again.shape[k], parts[k]), `written ${k}`);
      const k = pick(Object.keys(parts)), p = SHAPES[type][k], n = () => Number((p.min + r() * (Math.min(p.max, 200) - p.min)).toFixed(2)), v = p.pair ? [n(), n()] : n();
      const next = update(text, { exposure: 7, shape: { ...s, [k]: v } }, { file, load, photo: facts });
      if (next !== null) { const now = compile(next, { file, load }).preset.render({ photo: facts }); assert.equal(now.look.exposure, 7); assert.ok(near(now.shape[k], v), `moved ${k}`); }
    } else if (out?.look?.geometry) {
      fine++;
      lies(out.look.geometry);
      assert.equal(update(text, { exposure: 7 }, { file, load, photo: facts }), null);
    } else if (out?.look) {
      fine++;
      inRange(out.look);
      const again = compile(write({ name: preset.name, look: out.look }));
      assert.deepEqual(again.errors, []);
      for (const s of SETTINGS) assert.equal(again.preset.render().look[s.key], out.look[s.key], `written ${s.key}`);
      for (const s of MORE_SETTINGS) assert.equal(again.preset.render().look[s.key] ?? s.rest, out.look[s.key] ?? s.rest, `written ${s.key}`);
      const s = pick(out.look.process === 2 ? [...SETTINGS, ...MORE_SETTINGS] : SETTINGS), v = s.min + int(s.max - s.min + 1), next = update(text, { [s.key]: v }, { file, load, photo: facts });
      if (next !== null) assert.equal(compile(next, { file, load }).preset.render({ photo: facts }).look[s.key] ?? s.rest, v);
    }
    slowest = Math.max(slowest, performance.now() - start);
    runs++;
  }
  assert.ok(fine > runs / 10, 'too few valid files to mean anything');
  assert.ok(piped, 'no valid pipeline');
  assert.ok(slowest < 3000, `one file took ${slowest} ms`);
  console.log(`${runs} files, ${fine} of them valid, slowest ${slowest.toFixed(0)} ms. SEED=${SEED}`);
} catch (e) {
  console.error(`FAILED after ${runs} files. SEED=${SEED}\n${JSON.stringify(text)}\n`, e);
  process.exitCode = 1;
}
