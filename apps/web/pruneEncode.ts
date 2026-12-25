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
  return pruneTypes(pruneUnknowns(pruneMethod(pruneMethod(pruneMethod(code, app, 'encode'), app, 'decode'), app, 'create'), app), app);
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
