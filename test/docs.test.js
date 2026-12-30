import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { compile } from './engine.js';
import { file as whole } from './kit.js';

const read = (p) => readFileSync(new URL(`../${p}`, import.meta.url), 'utf8');
const load = (p) => { try { return read(`examples/${p}`); } catch { return null; } };

test('the YAML in the documents is valid', () => {
  let n = 0;
  for (const file of ['README.md', 'docs/reference.md']) {
    for (const [, yaml] of read(file).matchAll(/```yaml\n([\s\S]*?)```/g)) {
      const spec = /^(process|look|values|extends):/m.test(yaml) ? yaml : `values:\n  mood: 1\nlook:\n  ${yaml}`;
      const { preset, errors } = compile(/^apiVersion:/.test(yaml) ? yaml : whole(spec), { load });
      assert.deepEqual(errors, [], yaml);
      assert.ok(preset.render().look);
      n++;
    }
  }
  assert.equal(n, 12);
});
