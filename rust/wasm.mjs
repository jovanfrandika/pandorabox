// Builds aureliano.wasm: npm run rust:wasm
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

const here = import.meta.dirname, target = 'wasm32-unknown-unknown', cargo = process.env.CARGO_HOME ?? join(homedir(), '.cargo');
const flags = [
  '-C', 'link-arg=--max-memory=67108864', // a mistake that eats memory stops the engine at 64 MB; engine.js then starts a new one
  `--remap-path-prefix=${cargo}=cargo`, `--remap-path-prefix=${here}=engine`, // not where it was built, or by whom
];
const { status } = spawnSync('cargo', ['build', '--release', '--locked', '-p', 'aureliano-ffi', '--target', target], { cwd: here, stdio: 'inherit', env: { ...process.env, CARGO_ENCODED_RUSTFLAGS: flags.join('\x1f') } });
if (status) process.exit(status ?? 1);
const out = join(here, 'aureliano.wasm');
copyFileSync(join(here, 'target', target, 'release', 'aureliano_ffi.wasm'), out);
console.log(`sha256 ${createHash('sha256').update(readFileSync(out)).digest('hex')}`);
