// Formulas: "= values.mood * 0.5". They have their own small parser and are never run as
// JavaScript. Types are checked before anything is calculated, so a formula
// that compiles can only fail by giving a number that is not finite.
//
// A node is { type, maybe, run }. maybe: the result can be missing (null),
// because the photo does not say. run(ctx) gives the result.

export const MAX_LENGTH = 500;
const MAX_DEPTH = 32;

export class FormulaError extends Error {
  constructor(message, at) { super(message); this.at = at; }
}

const clamp = (x, lo, hi) => Math.min(hi, Math.max(lo, x));
const N = 'number', T = 'text', B = 'yes/no';

// name: [parameter types, result type, function]. '...' repeats the last one.
const TABLE = new Map(Object.entries({
  min: [[N, N, '...'], N, Math.min],
  max: [[N, N, '...'], N, Math.max],
  clamp: [[N, N, N], N, clamp],
  round: [[N], N, Math.round],
  floor: [[N], N, Math.floor],
  ceil: [[N], N, Math.ceil],
  abs: [[N], N, Math.abs],
  sqrt: [[N], N, Math.sqrt],
  log2: [[N], N, Math.log2],
  mix: [[N, N, N], N, (a, b, t) => a + (b - a) * t],
  // ramp(x, from, to, a, b): a when x is at `from`, b at `to`, even in between.
  ramp: [[N, N, N, N, N], N, (x, from, to, a, b) => a + (b - a) * (from === to ? +(x >= to) : clamp((x - from) / (to - from), 0, 1))],
}));
export const FUNCTIONS = Object.freeze([...TABLE.keys(), 'if', 'contains'].sort());

const TOKEN = /\s*(?:(\d+(?:\.\d+)?|\.\d+)|([A-Za-z_]\w*)|("[^"]*"|'[^']*')|(\?\?|&&|\|\||[=!<>]=|[-+*/%<>!(),.]))/y;

function tokens(src) {
  const out = [];
  let at = 0;
  while (src.slice(at).trim()) {
    TOKEN.lastIndex = at;
    const m = TOKEN.exec(src);
    if (!m) {
      const bad = at + src.slice(at).search(/\S/);
      throw new FormulaError(src[bad] === '"' || src[bad] === "'" ? 'This text has no closing quote.' : `"${src[bad]}" cannot be used here.`, bad);
    }
    const kind = m[1] ? 'number' : m[2] ? 'name' : m[3] ? 'text' : 'op';
    const text = m[1] ?? m[2] ?? m[3] ?? m[4];
    out.push({ kind, text, at: TOKEN.lastIndex - text.length });
    at = TOKEN.lastIndex;
  }
  out.push({ kind: 'end', text: 'the end', at: src.length });
  return out;
}

const LEVELS = [['||'], ['&&'], ['==', '!='], ['<', '<=', '>', '>='], ['+', '-'], ['*', '/', '%']];
const MATHS = { '+': (a, b) => a + b, '-': (a, b) => a - b, '*': (a, b) => a * b, '/': (a, b) => a / b, '%': (a, b) => a % b };
const ORDER = { '<': (a, b) => a < b, '<=': (a, b) => a <= b, '>': (a, b) => a > b, '>=': (a, b) => a >= b };

/**
 * scope: { values: Map(name -> type), photo: Map(name -> type) }.
 * Returns a node; run({ values: Map, photo: Map }).
 */
export function compileFormula(src, scope) {
  if (src.length > MAX_LENGTH) throw new FormulaError(`A formula can have at most ${MAX_LENGTH} characters.`, 0);
  const list = tokens(src);
  let i = 0, depth = 0;
  const peek = () => list[i];
  const isOp = (text) => peek().kind === 'op' && peek().text === text;
  const expect = (text) => { if (!isOp(text)) throw new FormulaError(`Expected "${text}" but found ${show(peek())}.`, peek().at); i++; };
  const show = (t) => (t.kind === 'end' ? 'the end' : `"${t.text}"`);
  const deeper = (at, fn) => {
    if (++depth > MAX_DEPTH) throw new FormulaError('This formula is nested too deeply.', at);
    const out = fn();
    depth--;
    return out;
  };
  const need = (n, type, what) => {
    if (n.type !== type) throw new FormulaError(`${what} needs a ${type} but this is a ${n.type}.`, n.at);
    return n;
  };
  const sure = (n, type, what) => {
    need(n, type, what);
    if (n.maybe) throw new FormulaError(`The photo may not say this. Add a fallback, like (${src.slice(n.at, n.end).trim()} ?? ${type === N ? 100 : type === T ? '""' : 'false'}).`, n.at);
    return n;
  };
  const node = (at, type, maybe, run) => ({ at, end: list[i - 1].at + list[i - 1].text.length, type, maybe, run });

  function fallback() { // ?? binds loosest
    const a = binary(0);
    if (!isOp('??')) return a;
    i++;
    const b = deeper(a.at, fallback);
    need(b, a.type, 'This fallback');
    return node(a.at, a.type, a.maybe && b.maybe, (c) => a.run(c) ?? b.run(c));
  }

  function binary(level) {
    if (level === LEVELS.length) return unary();
    let a = binary(level + 1);
    while (peek().kind === 'op' && LEVELS[level].includes(peek().text)) {
      const op = list[i++].text, l = a, r = binary(level + 1), what = `"${op}"`;
      if (op === '||' || op === '&&') {
        sure(l, B, what); sure(r, B, what);
        a = node(l.at, B, false, op === '||' ? (c) => l.run(c) || r.run(c) : (c) => l.run(c) && r.run(c));
      } else if (op === '==' || op === '!=') {
        need(r, l.type, what);
        a = node(l.at, B, false, op === '==' ? (c) => l.run(c) === r.run(c) : (c) => l.run(c) !== r.run(c));
      } else if (ORDER[op]) {
        need(l, N, what); need(r, N, what);
        a = node(l.at, B, false, (c) => { const x = l.run(c), y = r.run(c); return x !== null && y !== null && ORDER[op](x, y); });
      } else {
        sure(l, N, what); sure(r, N, what);
        a = node(l.at, N, false, (c) => MATHS[op](l.run(c), r.run(c)));
      }
    }
    return a;
  }

  function unary() {
    const { at } = peek();
    if (isOp('-')) { i++; const n = sure(deeper(at, unary), N, '"-"'); return node(at, N, false, (c) => -n.run(c)); }
    if (isOp('!')) { i++; const n = sure(deeper(at, unary), B, '"!"'); return node(at, B, false, (c) => !n.run(c)); }
    return atom();
  }

  function atom() {
    const t = peek();
    if (t.kind === 'end') throw new FormulaError(list.length === 1 ? 'This formula is empty.' : 'This formula stops too early.', t.at);
    i++;
    if (t.kind === 'number') { const v = Number(t.text); return node(t.at, N, false, () => v); }
    if (t.kind === 'text') { const v = t.text.slice(1, -1); return node(t.at, T, false, () => v); }
    if (t.text === '(' && t.kind === 'op') {
      const n = deeper(t.at, fallback);
      expect(')');
      return node(t.at, n.type, n.maybe, n.run);
    }
    if (t.kind !== 'name') throw new FormulaError(`${show(t)} cannot be used here.`, t.at);
    if (t.text === 'true' || t.text === 'false') { const v = t.text === 'true'; return node(t.at, B, false, () => v); }
    if (isOp('(')) return call(t);
    if (t.text !== 'values' && t.text !== 'photo') {
      throw new FormulaError(scope.values.has(t.text) ? `Write values.${t.text}.` : scope.photo.has(t.text) ? `Write photo.${t.text}.` : `Unknown name "${t.text}". Use values.… or photo.…`, t.at);
    }
    expect('.');
    const name = peek();
    if (name.kind !== 'name') throw new FormulaError(`Expected a name after "${t.text}."`, name.at);
    i++;
    const from = t.text, key = name.text, type = scope[from].get(key);
    if (!type) throw new FormulaError(`There is no ${from}.${key}.${suggest(key, [...scope[from].keys()])}`, name.at);
    return node(t.at, type, from === 'photo', (c) => c[from].get(key) ?? null);
  }

  function call(t) {
    i++;
    const args = [];
    deeper(t.at, () => {
      while (!isOp(')')) {
        if (args.length) expect(',');
        args.push(fallback());
      }
    });
    i++;
    const count = (n) => { if (args.length !== n) throw new FormulaError(`${t.text}() needs ${n} ${n === 1 ? 'part' : 'parts'}, not ${args.length}.`, t.at); };
    if (t.text === 'if') {
      count(3);
      const [q, a, b] = args;
      sure(q, B, 'if()');
      need(b, a.type, 'The last part of if()');
      return node(t.at, a.type, a.maybe || b.maybe, (c) => (q.run(c) ? a : b).run(c));
    }
    if (t.text === 'contains') {
      count(2);
      const [a, b] = args;
      need(a, T, 'contains()'); need(b, T, 'contains()');
      return node(t.at, B, false, (c) => { const x = a.run(c), y = b.run(c); return x !== null && y !== null && x.toLowerCase().includes(y.toLowerCase()); });
    }
    const f = TABLE.get(t.text);
    if (!f) throw new FormulaError(`There is no function ${t.text}().${suggest(t.text, FUNCTIONS)}`, t.at);
    const [params, type, fn] = f, many = params.at(-1) === '...';
    if (!many) count(params.length);
    else if (args.length < params.length - 1) throw new FormulaError(`${t.text}() needs at least ${params.length - 1} parts.`, t.at);
    args.forEach((a, k) => sure(a, many ? params[0] : params[k], `${t.text}()`));
    return node(t.at, type, false, (c) => fn(...args.map((a) => a.run(c))));
  }

  const out = fallback();
  if (peek().kind !== 'end') throw new FormulaError(`${show(peek())} cannot be used here.`, peek().at);
  return out;
}

/** ' Did you mean "x"?' for a small spelling mistake, or ''. */
export function suggest(word, known) {
  if (word.length > 40) return '';
  let best = null, least = Math.max(1, Math.floor(word.length / 3)) + 1;
  for (const k of known) {
    const d = distance(word.toLowerCase(), k.toLowerCase());
    if (d < least) { least = d; best = k; }
  }
  return best ? ` Did you mean "${best}"?` : '';
}

function distance(a, b) {
  let row = Array.from({ length: b.length + 1 }, (_, j) => j);
  for (let i = 1; i <= a.length; i++) {
    const next = [i];
    for (let j = 1; j <= b.length; j++) next[j] = Math.min(next[j - 1] + 1, row[j] + 1, row[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
    row = next;
  }
  return row[b.length];
}
