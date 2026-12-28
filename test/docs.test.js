import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { compile } from '../src/index.js';

const read = (p) => readFileSync(new URL(`../${p}`, import.meta.url), 'utf8');
const load = (p) => { try { return read(`examples/${p}`); } catch { return null; } };

test('the YAML in the documents is valid', () => {
  let n = 0;
  for (const file of ['README.md', 'docs/reference.md']) {
    for (const [, yaml] of read(file).matchAll(/```yaml\n([\s\S]*?)```/g)) {
      const text = /^(pandora|look|values|extends):/m.test(yaml) ? yaml : `values:\n  mood: 1\nlook:\n  ${yaml}`;
      const { preset, errors } = compile(text.startsWith('pandora') ? text : `pandora: 1\n${text}`, { load });
      assert.deepEqual(errors, [], yaml);
      assert.ok(preset.render().look);
      n++;
    }
  }
  assert.equal(n, 5);
});
