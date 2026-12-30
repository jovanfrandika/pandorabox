// The engine for Node. Build it first: npm run rust:wasm
import { readFileSync } from 'node:fs';
import { createEngine } from './engine.js';

export const { ask, API_VERSION, KINDS, LIMITS, SETTINGS, MORE_SETTINGS, MASK_SETTINGS, CURVES, PHOTO, SHAPES, FUNCTIONS, MAX_LENGTH, compile, apply, update, rename, toName, resolvePath, write, writeMask, writeManifest, readManifest, readPipeline, updatePipeline, applyJob, shapeValue, compileFormula } = createEngine(readFileSync(new URL('aureliano.wasm', import.meta.url)));
