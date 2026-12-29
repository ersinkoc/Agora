import { beforeAll, describe, expect, it } from 'vitest';
import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import protobuf from 'protobufjs/minimal.js';
import { tableCodecs, WRITTEN_OUT } from './codecTable';
import { pruneUnknowns, slimEncode } from './pruneEncode';
import { messageTable } from './src/net/messageTable';

// Every message of the schema, by the generated code and by the table made from it (t-16954). The generated file is not committed: a
// checkout without it has nothing to compare, and its build and typecheck fail before this would matter.
const file = fileURLToPath(new URL('./src/gen/agora.js', import.meta.url));

type Any = Record<string, any>;
interface Field { name: string; type: string; many: string; oneof: string }

describe.skipIf(!existsSync(file))('messages by the table', () => {
  let made: ReturnType<typeof tableCodecs>, source = '', before: Any = {}, after: Any = {};
  const fields = new Map<string, Field[]>();
  const run = (code: string): Any => {
    const body = code.replace(/^import .*;\n/gm, '').replace('$protobuf.roots["default"] || ($protobuf.roots["default"] = {})', '{}')
      .replace('export const agora =', 'return').replace(/^export \{[^}]*\};?$/gm, '');
    return (new Function('$protobuf', 'messageTable', body)(protobuf, messageTable) as Any).v1;
  };
  beforeAll(() => {
    // Every class with all its methods, not only those the window uses; the code for unknown fields the build takes out as well.
    source = slimEncode(pruneUnknowns(readFileSync(file, 'utf8'), '')).code;
    made = tableCodecs(source, []);
    before = run(source);
    after = run(made.code);
    for (const row of made.rows) {
      const [, name, list] = /^(\w+)<?>?\+? (.*)$/.exec(row)!;
      fields.set(name!, list!.split(',').filter(Boolean).map((text) => {
        const [, field, type = 's', many, oneof] = /^\d*([\w$]+)(?::(\w+))?([*%]?)(\?|!\w+)?$/.exec(text)!;
        return { name: field!, type, many: many!, oneof: !oneof ? '' : oneof === '?' ? `_${field}` : oneof.slice(1) };
      }));
    }
  }, 60_000);

  // The same made-up content on every run.
  let seed = 7;
  const any = (n: number) => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return (seed >>> 8) % n; };
  const pick = <T,>(...of: T[]) => of[any(of.length)]!;
  const word = () => pick('', 'a', 'çalışıyor', 'x'.repeat(200), '__proto__', '0');
  const value = (type: string, depth: number): unknown => {
    switch (type) {
      case 's': return word();
      case 'b': return Uint8Array.from({ length: any(3) * 9 }, () => any(256));
      case 'o': return pick(true, false);
      case 'i': return pick(0, 1, -1, 2147483647, -2147483648);
      case 'n': return pick(0, -5, 70000);
      case 'u': return pick(0, 1, 300, 4294967295);
      case 'l': case 'f': return pick(0, 1, 5e9, Number.MAX_SAFE_INTEGER);
      case 'L': return pick(0, -7, 5e9);
      case 'd': return pick(0, -0, 1.5, -1e300, NaN);
      default: return content(type, depth + 1, false);
    }
  };
  const content = (name: string, depth: number, full: boolean): Any => {
    const out: Any = {}, chosen = new Set<string>();
    for (const f of fields.get(name) ?? []) {
      const nested = f.type.length > 1;
      if ((depth > 3 && nested) || (!full && any(3) === 0) || (f.oneof && chosen.has(f.oneof))) continue;
      if (f.oneof && !full && any(3)) continue;
      if (f.oneof) chosen.add(f.oneof);
      out[f.name] = f.many === '*' ? Array.from({ length: any(4) }, () => value(f.type, depth))
        : f.many ? Object.fromEntries(Array.from({ length: any(4) }, (_, i) => [word() + i, value(f.type, depth)])) : value(f.type, depth);
    }
    return out;
  };
  /** What a message says: its own keys in their order, and each field and oneof as read, the default where it has none. */
  const said = (m: Any | null, name: string): unknown => {
    const own = fields.get(name);
    if (m == null || !own) return m && { ...m };
    const out: Any = { ownKeys: Object.keys(m) };
    for (const f of own) {
      const v = m[f.name] as any;
      if (v === undefined) { out[f.name] = v; continue; } // a plain object inside, as it was given
      out[f.name] = f.type.length === 1 ? v : f.many === '*' ? v.map((x: Any) => said(x, f.type))
        : f.many ? Object.keys(v).map((k) => [k, said(v[k], f.type)]) : said(v, f.type);
      if (f.oneof) out[`oneof ${f.oneof}`] = m[f.oneof];
    }
    return out;
  };
  const tried = (f: () => unknown) => { try { return { value: f() }; } catch (e) { return { error: `${(e as Error).name}: ${(e as Error).message}` }; } };

  it('has every class and enum, and the same enums', () => {
    expect(Object.keys(after).sort()).toEqual(Object.keys(before).sort());
    expect(made.enums.length).toBeGreaterThan(50);
    for (const text of made.enums) {
      const name = text.split(':')[0]!;
      expect(Object.entries(after[name]), name).toEqual(Object.entries(before[name]));
      expect(Object.entries(Object.getPrototypeOf(after[name])), name).toEqual(Object.entries(Object.getPrototypeOf(before[name])));
    }
    // A type inside a type stays written out: the only kind that cannot be compared here, as it is the same code.
    expect(made.stayed.length).toBeLessThan(5);
  });

  it('sends the same bytes and reads the same content or gives the same error, for every message', () => {
    const wrong: string[] = [];
    const same = (what: string, a: unknown, b: unknown) => { try { expect(b).toEqual(a); } catch { wrong.push(what); } };
    let errors = 0;
    for (const name of fields.keys()) {
      const a = before[name], b = after[name];
      same(`${name}: methods`, Object.keys(a).sort(), Object.keys(b).sort());
      same(`${name}: defaults`, said(new a(), name), said(new b(), name));
      const some = content(name, 0, true);
      same(`${name}: made`, said(a.create(some), name), said(b.create(some), name));
      for (let i = 0; i < 12; i++) {
        const message = content(name, 0, i < 3);
        const sent = tried(() => a.encode(message).finish()) as { value: Uint8Array };
        same(`${name}: sent`, sent, tried(() => b.encode(message).finish()));
        same(`${name}: sent from a class`, sent, tried(() => b.encode(new b(message)).finish()));
        const bytes = sent.value, damaged = bytes.slice(), bit = bytes.slice();
        if (bytes.length) { damaged[any(bytes.length)] = any(256); bit[any(bytes.length)]! ^= 1 << any(8); }
        // Whole, cut off, damaged twice over, and sent twice with a field nobody knows between.
        for (const input of [bytes, bytes.slice(0, any(bytes.length + 1)), damaged, bit, Uint8Array.from([...bytes, 0xfa, 0xff, 0x01, 3, 1, 2, 3, ...bytes])]) {
          const read = tried(() => said(a.decode(input), name));
          if ('error' in read) errors++;
          same(`${name}: read`, read, tried(() => said(b.decode(input), name)));
        }
      }
    }
    expect([...new Set(wrong)]).toEqual([]);
    expect(fields.size).toBeGreaterThan(500);
    expect(errors).toBeGreaterThan(1000);
  }, 120_000);

  it('stops at the same depth, and at a group that does not end', () => {
    for (const v1 of [before, after]) {
      expect(() => v1.Ping.decode(new Uint8Array([8, 1]), undefined, undefined, 101)).toThrow('max depth exceeded');
      expect(() => v1.Ping.encode({ nonce: 1 }, undefined, 101)).toThrow('max depth exceeded');
      expect(() => v1.Ping.decode(new Uint8Array([8, 1]), undefined, 12)).toThrow('missing end group');
    }
  });

  it('leaves the often used ones written out, each of which the schema still has', () => {
    const { code, stayed } = tableCodecs(source);
    expect(stayed).toEqual(expect.arrayContaining([...WRITTEN_OUT]));
    for (const name of WRITTEN_OUT) expect(code).toContain(`v1.${name} = (function() {`);
    expect(new Set(WRITTEN_OUT).size).toBe(WRITTEN_OUT.length);
    expect(() => tableCodecs(source, ['NoSuchMessage'])).toThrow(/NoSuchMessage/);
  });

  it('stops at a line it does not know', () => {
    const at = source.indexOf('message.nonce = value;'), odd = (to: string) => source.slice(0, at) + to + source.slice(at + 'message.nonce = value;'.length);
    expect(at).toBeGreaterThan(0);
    expect(() => tableCodecs(odd('message.nonce = value + 0;'), [])).toThrow(/not what its row says/);
    expect(() => tableCodecs(source.replace('.prototype.nonce = $longZero;', '.prototype.nonce = 5;'), [])).toThrow(/not what its row says/);
    expect(() => tableCodecs(source.replace(/reader\.uint64\(\)/, 'reader.sint64()'), [])).toThrow(/codecTable/);
    expect(() => tableCodecs('nothing here')).toThrow(/WRITTEN_OUT|another shape/);
  });
});
