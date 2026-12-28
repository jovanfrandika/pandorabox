// The engine under test: the JavaScript one, or with ENGINE=rust the Rust one.
// Both have to pass the same tests.
const engine = process.env.ENGINE === 'rust' ? await import('../rust/index.js') : { ...await import('../src/index.js'), ...await import('../src/formula.js') };
export const { API_VERSION, KINDS, compile, resolvePath, LIMITS, apply, rename, update, toName, shapeValue, write, writeMask, SETTINGS, MASK_SETTINGS, SHAPES, CURVES, PHOTO, FUNCTIONS, MAX_LENGTH, compileFormula } = engine;
