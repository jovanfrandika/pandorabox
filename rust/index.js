// The Rust engine with the same functions as ../src. Build it first: npm run rust:wasm
import { readFileSync } from 'node:fs';
import { createEngine } from './engine.js';

export const { ask, API_VERSION, KINDS, LIMITS, SETTINGS, MASK_SETTINGS, CURVES, PHOTO, SHAPES, FUNCTIONS, MAX_LENGTH, compile, apply, update, rename, toName, resolvePath, write, writeMask, shapeValue, compileFormula } = createEngine(readFileSync(new URL('pandora.wasm', import.meta.url)));
