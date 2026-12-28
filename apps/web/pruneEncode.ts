// Each generated class has all its methods attached, so tree shaking cannot remove just one.
// `create` is only `new` for the app (generated code never calls it), so just the ones the app names stay.
// Follow the app's encode and decode roots separately through the generated calls. A sent
// command needs its encoder, and receiving a response needs its decoder.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';

const ENCODE = /^([ ]*)(\$?[A-Za-z0-9_]+)\.encode = function \(message, writer, _depth\) \{\n/gm;

const DECODE = /^([ ]*)(\$?[A-Za-z0-9_]+)\.decode = function \(reader, length, _end, _depth, _target\) \{\n/gm;

function sources(dir: string, out: string[] = []): string[] {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) { if (name !== 'gen') sources(path, out); continue; }
    if (/\.(ts|tsx)$/.test(name) && !/\.test\.(ts|tsx)$/.test(name) && !name.endsWith('.d.ts')) out.push(path);
  }
  return out;
}

const CREATE = /^([ ]*)(\$?[A-Za-z0-9_]+)\.create = function\(properties\) \{\n/gm;
const HEADS = { encode: ENCODE, decode: DECODE, create: CREATE };
type Method = keyof typeof HEADS;

export function pruneCodecs(code: string, appDir: string): string {
  const app = sources(appDir).map(file => readFileSync(file, 'utf8')).join('\n');
  return slimEncode(pruneTypes(pruneUnknowns(pruneMethod(pruneMethod(pruneMethod(code, app, 'encode'), app, 'decode'), app, 'create'), app), app)).code;
}

// Message classes and enum tables whose name the app never writes, not even as a type, and that no kept code names.
const TYPE = /^ {8}v1\.([A-Za-z0-9_]+) = \(function\(\) \{\n[^]*?^ {8}\}\)\(\);\n/gm;
export function pruneTypes(code: string, app: string): string {
  if (/\bv1\s*\[/.test(app)) throw new Error('pruneCodecs: the app looks a type up by a computed name');
  const used = new Set<string>(app.match(/\b[A-Z][A-Za-z0-9_]*\b/g) ?? []);
  for (const m of code.matchAll(/\$root\.agora\.v1\.([A-Za-z0-9_]+)/g)) used.add(m[1]!);
  let types = 0;
  const out = code.replace(TYPE, (all, name: string) => { types++; return used.has(name) ? all : ''; });
  if (types < 100) throw new Error('pruneCodecs: the generated code has no types to read; update the pattern');
  return out;
}

// protobufjs drops fields it does not know unless `discardUnknown` is turned off, so the code that would keep them and write them
// again never runs in the window. An app that turns it off, or a generator that writes these blocks otherwise, stops the build.
const KEPT_UNKNOWN = /^ *if \(!reader\.discardUnknown\) \{\n.*\n.*\n *\}\n/gm;
const SENT_UNKNOWN = /^ *if \(message\.\$unknowns != null && .*\n *for \(.*\n *writer\.raw\(message\.\$unknowns\[i\]\);\n/gm;
export function pruneUnknowns(code: string, app: string): string {
  if (/\bdiscardUnknown\b/.test(app)) throw new Error('pruneCodecs: the app sets discardUnknown, so unknown fields may be kept');
  const out = code.replace(KEPT_UNKNOWN, '').replace(SENT_UNKNOWN, '');
  if (/\bdiscardUnknown\b|message\.\$unknowns/.test(out)) throw new Error('pruneCodecs: a block for unknown fields has another shape; update the pattern');
  return out;
}

export function pruneMethod(code: string, app: string, method: Method): string {
  const defs = new Map<string, [number, number]>();
  for (const m of code.matchAll(HEADS[method])) {
    const name = m[2]!;
    const close = `\n${m[1]}};\n`;
    const stop = code.indexOf(close, m.index! + m[0].length - 1);
    if (stop < 0) throw new Error(`pruneCodecs: unterminated ${name}.${method}`);
    const end = stop + close.length;
    if (defs.has(name)) throw new Error(`pruneCodecs: two classes named ${name}`);
    defs.set(name, [m.index!, end]);
  }
  if (defs.size < 100) throw new Error(`pruneCodecs: the generated code has no ${method} functions to read; update the pattern`);
  const wanted = new Set<string>();
  // Keep method references too. TextEncoder and TextDecoder instances name no message class.
  const calls = new RegExp(String.raw`\b(v1\.)?([A-Z][A-Za-z0-9_]*)\s*\.\s*${method}\b`, 'g');
  for (const m of app.matchAll(calls)) {
    if (m[1] || defs.has(m[2]!)) wanted.add(m[2]!);
  }
  if (wanted.size === 0) throw new Error(`pruneCodecs: the app calls no message ${method}; update the scan`);
  const nested = new RegExp(String.raw`\$root\.[A-Za-z0-9_.]*?\.([A-Za-z0-9_]+)\.${method}\(`, 'g');
  const keep = new Set<string>();
  const todo = [...wanted];
  while (todo.length) {
    const name = todo.pop()!;
    if (keep.has(name)) continue;
    const at = defs.get(name);
    if (!at) throw new Error(`pruneCodecs: ${name}.${method} is called but the generated code has no such class`);
    keep.add(name);
    for (const m of code.slice(at[0], at[1]).matchAll(nested)) todo.push(m[1]!);
  }
  let out = '';
  let pos = 0;
  for (const [name, [start, end]] of [...defs].sort((a, b) => a[1][0] - b[1][0])) {
    if (keep.has(name)) continue;
    out += code.slice(pos, start);
    pos = end;
  }
  return out + code.slice(pos);
}

// Before it sends a field, a generated encoder asks whether the message has the field itself or only its class's default. The test
// next to it already leaves a default out: a field with presence (a oneof member, an `optional`, a message) has the default null, and
// every other test names the very value that is the default. So the question goes (t-16249), and the 64-bit test and zero are written
// once. Each field's test is held against its default here; one that does not pair, or a line of another shape, stops the build.
const LONG_ZERO = '$util.Long ? $util.Long.fromBits(0,0,true) : 0';
const LONG_TEST = ' && (typeof F === "object" ? F.low || F.high : F !== 0)';
const LEFT_OUT: Record<string, string[]> = {
  '': ['null', '$util.emptyObject'],
  ' && F !== ""': ['""'],
  ' && F !== 0': ['0'],
  ' && !$Object.is(F, 0)': ['0'],
  ' && F !== false': ['false'],
  ' && F.length': ['$util.newBuffer([])'],
  [LONG_TEST]: [LONG_ZERO],
};
const DEFAULT = /^ *(\$?[A-Za-z0-9_]+)\.prototype(\.[A-Za-z0-9_]+|\["[A-Za-z0-9_]+"\]) = (.*);$/gm;
const SENT = /^( *)(?:(\$?[A-Za-z0-9_]+)\.encode = function .*|if \(message(\.[A-Za-z0-9_]+|\["[A-Za-z0-9_]+"\]) != null(?: && \$Object\.hasOwnProperty\.call\(message, "([A-Za-z0-9_]+)"\))?(.*)\))$/gm;
const count = (code: string, text: string) => code.split(text).length - 1;

/** The code with those lines made short, and how many fields, 64-bit tests and 64-bit zeros it changed (a list never had the question). */
export function slimEncode(code: string): { code: string; fields: number; lists: number; longTests: number; longZeros: number } {
  const stop = (why: string) => new Error(`pruneCodecs: ${why}; read the generated encoders again before changing them`);
  const defaults = new Map<string, Map<string, string>>();
  for (const [, cls, field, value] of code.matchAll(DEFAULT)) {
    const of = defaults.get(cls!) ?? new Map<string, string>();
    defaults.set(cls!, of.set(field!, value!));
  }
  let cls = '';
  let expected = 0;
  let fields = 0;
  let lists = 0;
  let longTests = 0;
  let out = code.replace(SENT, (line: string, indent: string, encoder: string | undefined, field: string, name: string | undefined, test: string) => {
    if (encoder) {
      cls = encoder;
      expected += defaults.get(cls)?.size ?? 0;
      return line;
    }
    const value = `message${field}`;
    const shape = test.split(value).join('F');
    const def = defaults.get(cls)?.get(field);
    // A list asks for its length alone, as it is.
    if (name === undefined && shape === ' && F.length' && def === '$util.emptyArray') {
      lists++;
      return line;
    }
    if ((field !== `.${name}` && field !== `["${name}"]`) || def === undefined || !LEFT_OUT[shape]?.includes(def)) {
      throw stop(`${cls}${field} is sent by a test that does not pair with its default (${def})`);
    }
    fields++;
    if (shape !== LONG_TEST) return `${indent}if (${value} != null${test})`;
    longTests++;
    return `${indent}if (${value} != null && $long(${value}))`;
  });
  const longZeros = count(out, `= ${LONG_ZERO};`);
  out = out.split(`= ${LONG_ZERO};`).join('= $longZero;');
  // Every field of every encoder is counted three ways: its default, the question in the code, and the line read.
  const asked = count(code, 'hasOwnProperty');
  if (fields === 0 || fields + lists !== expected || fields !== asked) throw stop(`${expected} fields to send, ${lists} lists, ${asked} questions, ${fields} lines changed`);
  if (/fromBits|typeof message/.test(out)) throw stop('a 64-bit field has another shape');
  const root = /^const \$root = .*\n/m;
  if (!root.test(out)) throw stop('no line for the root');
  return {
    code: out.replace(root, (line) => `${line}const $longZero = ${LONG_ZERO};\n` +
      'const $long = (value) => typeof value === "object" ? value.low || value.high : value !== 0;\n'),
    fields, lists, longTests, longZeros,
  };
}
