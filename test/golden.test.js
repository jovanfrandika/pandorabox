import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { golden } from './golden.mjs';

test('every example gives the expected settings (npm run golden writes them again)', () => {
  assert.deepEqual(golden(), JSON.parse(readFileSync(new URL('golden.json', import.meta.url), 'utf8')));
});
