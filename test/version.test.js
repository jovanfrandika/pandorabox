// One version for the whole repo, as semver: see "Versions" in the README.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

const read = (p) => readFileSync(new URL(`../${p}`, import.meta.url), 'utf8');

test('package.json, its lock file and the Rust crates have the same version', () => {
  const { version } = JSON.parse(read('package.json')), lock = JSON.parse(read('package-lock.json'));
  assert.match(version, /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/);
  assert.equal(lock.version, version);
  assert.equal(lock.packages[''].version, version);
  assert.equal(/^\[workspace\.package\][^[]*^version = "(.+)"/m.exec(read('rust/Cargo.toml'))?.[1], version);
});
