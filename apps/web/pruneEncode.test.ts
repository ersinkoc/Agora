import { describe, expect, it } from 'vitest';
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import protobuf from 'protobufjs';
import { pruneCodecs, pruneMethod, pruneTypes, pruneUnknowns, slimEncode } from './pruneEncode';

describe.each(['encode', 'decode', 'create'] as const)('pruning %s', (method) => {
  const params = method === 'encode' ? 'message, writer, _depth' : 'reader, length, _end, _depth, _target';
  const head = method === 'create' ? 'function(properties)' : `function (${params})`;
  const cls = (name: string, calls: string[] = []) => `    ${name}.${method} = ${head} {\n` +
    calls.map(c => `        $root.agora.v1.${c}.${method}();\n`).join('') + '    };\n';
  const filler = Array.from({ length: 120 }, (_, i) => cls(`Filler${i}`)).join('');
  const code = `A\n${cls('Outer', ['Inner'])}${cls('Inner', ['Outer'])}${cls('Unused')}${filler}Z\n`;
  const prune = (app: string) => pruneMethod(code, app, method);

  it('keeps roots and nested calls, including cycles, and ignores text codecs', () => {
    const out = prune(`agora.v1.Outer.${method}({}); enc.encode("x"); new TextDecoder().decode(bytes);`);
    expect(out).toBe(`A\n${cls('Outer', ['Inner'])}${cls('Inner', ['Outer'])}Z\n`);
    expect(prune(`const run = Outer.${method};`)).toBe(out);
  });

  it('fails if the app and generator stop matching', () => {
    expect(() => prune(`agora.v1.Gone.${method}({});`)).toThrow(/Gone/);
    expect(() => prune('const a = 1;')).toThrow(/no message/);
    expect(() => pruneMethod('nothing here', 'unused', method)).toThrow(/no .* functions/);
  });
});

it('leaves out what keeps unknown fields, and refuses an app or a shape it does not know', () => {
  const kept = '  if (!reader.discardUnknown) {\n    a;\n    b;\n  }\n';
  const sent = '  if (message.$unknowns != null && x)\n    for (;;)\n      writer.raw(message.$unknowns[i]);\n';
  expect(pruneUnknowns(`A\n${kept}B\n${sent}C\n`, '')).toBe('A\nB\nC\n');
  expect(() => pruneUnknowns(kept, 'Reader.discardUnknown = false;')).toThrow(/the app sets/);
  expect(() => pruneUnknowns('if (!reader.discardUnknown) keep();', '')).toThrow(/another shape/);
  expect(protobuf.Reader.discardUnknown).toBe(true);
});

it('leaves out a type nobody names, and keeps one that the app or kept code names', () => {
  const type = (name: string, body = '') => `        v1.${name} = (function() {\n${body}        })();\n`;
  const filler = Array.from({ length: 120 }, (_, i) => type(`Filler${i}`)).join('');
  const nested = '            new $root.agora.v1.Inner();\n';
  const code = `A\n${type('Outer', nested)}${type('Inner')}${type('Unused')}${filler}Z\n`;
  expect(pruneTypes(code, 'let x: agora.v1.Outer;')).toBe(`A\n${type('Outer', nested)}${type('Inner')}Z\n`);
  expect(() => pruneTypes(code, 'agora.v1[name]')).toThrow(/computed name/);
  expect(() => pruneTypes('nothing here', '')).toThrow(/no types/);
});

const receiveRoots = ['Welcome', 'Snapshot', 'PositionedEvent', 'CommandResponse', 'ChatSnapshot', 'ChatEntry',
    'Pong', 'PairRequested', 'PairDecided', 'AgentSelfUpdateOutput', 'RepoCloneProgress', 'AgentActivity'];

// A computed receiver or an alias would hide the actual message class from the build scan.
// Check all decode references, including ones the scan itself would miss.
it('names each incoming decoder directly and covers it in the schema walk', () => {
  const found = new Set<string>();
  for (const file of readdirSync('src', { recursive: true, encoding: 'utf8' })) {
    if (!/\.tsx?$/.test(file) || /\.(test|d)\.tsx?$/.test(file)) continue;
    const source = readFileSync(join('src', file), 'utf8');
    for (const match of source.matchAll(/\.\s*decode\b/g)) {
      const prefix = source.slice(0, match.index);
      if (/\bnew TextDecoder\([^()]*\)\s*$/.test(prefix)) continue;
      const name = /\b(\w+)\s*$/.exec(prefix)?.[1];
      if (name && new RegExp(`\\b${name}\\s*=\\s*new TextDecoder\\(`).test(source)) continue;
      expect(name, file).toBeDefined();
      found.add(name!);
    }
  }
  expect(found).toEqual(new Set(receiveRoots));
});

// Walk the schema independently of the generated JS scan. Include every oneof arm,
// even those that the UI does not currently display.
function schemaRoot() {
  const root = new protobuf.Root();
  root.resolvePath = (_, file) => resolve('../../schema', file);
  const files = readdirSync('../../schema/agora/v1')
    .filter(n => n.endsWith('.proto') && n !== 'adapter.proto' && n !== 'replica.proto');
  return root.loadSync(files.map(n => 'agora/v1/' + n)).resolveAll();
}
const schema = schemaRoot();

function receivedTypes() {
  const types = new Set<protobuf.Type>();
  for (const name of receiveRoots) {
    types.add(schema.lookupType('agora.v1.' + name));
  }
  for (const type of types) {
    for (const field of type.fieldsArray) {
      if (field.resolvedType instanceof protobuf.Type) types.add(field.resolvedType);
    }
  }
  return types;
}

// Load the generated module during collection, like the static imports above. A cold transform under load
// must not spend the decoder test's time budget. The imported module outlives its temporary file.
async function moduleOf(code: string, root: string) {
  const dir = mkdtempSync(join(tmpdir(), 'web-codecs-'));
  try {
    const file = join(dir, 'pruned.mjs');
    const runtime = createRequire(import.meta.url).resolve('protobufjs/minimal.js');
    // Generated code calls a nested message's encoder through the runtime's shared root: each module gets a root of its own.
    writeFileSync(file, code.replace('"protobufjs/minimal.js"', JSON.stringify(pathToFileURL(runtime).href))
      .replaceAll('$protobuf.roots["default"]', `$protobuf.roots["${root}"]`));
    return await import(/* @vite-ignore */ pathToFileURL(file).href);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const generated = readFileSync('src/gen/agora.js', 'utf8');
const slim = slimEncode(pruneUnknowns(generated, ''));
const { agora } = await moduleOf(pruneCodecs(generated, 'src'), 'pruned');
const { agora: before } = await moduleOf(generated, 'before');
const { agora: after } = await moduleOf(slim.code, 'after');

it('decodes every incoming type and skips an unknown field in the production module', () => {
  expect(agora.v1.CommandRequest.encode).toBeTypeOf('function');
  expect(agora.v1.CommandRequest.decode).toBeUndefined();
  expect(agora.v1.CommandRequest.create).toBeUndefined();
  expect(agora.v1.CommandOk.create()).toBeInstanceOf(agora.v1.CommandOk);
  for (const type of receivedTypes()) {
    const field = type.fieldsArray[0];
    const value = !field ? {} : field.resolvedType instanceof protobuf.Type ? {} :
      field.type === 'bytes' ? Uint8Array.of(42) : field.type === 'string' ? 'fixture' : 1;
    const fixture = field ? { [field.name]: field.map ? { key: value } : field.repeated ? [value] : value } : {};
    const bytes = type.encode(fixture).finish();
    const extended = protobuf.Writer.create().raw(bytes).uint32(50000 << 3).uint32(1).finish();
    const decoded = agora.v1[type.name].decode(extended);
    expect([...type.encode(decoded).finish()], type.name).toEqual([...bytes]);
  }
});

describe('the encoders without the question for an own field send the same bytes', () => {
  const Long = protobuf.util.Long;
  const types = schema.lookup('agora.v1') as protobuf.Namespace;
  const messages = types.nestedArray.filter((t): t is protobuf.Type => t instanceof protobuf.Type);
  type Value = Record<string, unknown>;
  type Codec = Record<string, { encode(m: Value): protobuf.Writer; decode(b: Uint8Array): Value; create(p: Value): Value }>;
  const old = before.v1 as Codec;
  const now = after.v1 as Codec;
  const window = agora.v1 as Codec;
  const hex = (bytes: Uint8Array) => Buffer.from(bytes).toString('hex');

  // Mulberry32: the same values in every run.
  let seed = 16249;
  const random = () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const pick = <T,>(of: T[]): T => of[Math.floor(random() * of.length)]!;

  // The zero of each kind comes first; the others are the ends of its range.
  const SCALARS: Record<string, unknown[]> = {
    string: ['', 'a', 'ğ→'], bytes: [new Uint8Array(0), Uint8Array.of(0), Uint8Array.of(1, 255)], bool: [false, true],
    double: [0, -0, 1.5, Infinity, NaN], float: [0, -0, 0.5],
    int32: [0, 1, -1, 2147483647, -2147483648], sint32: [0, 1, -2147483648], sfixed32: [0, -1],
    uint32: [0, 1, 4294967295], fixed32: [0, 4294967295],
  };
  const UNSIGNED = [0, Long.UZERO, Long.ZERO, 1, Number.MAX_SAFE_INTEGER, 2 ** 32, Long.fromBits(0, 1, true), Long.fromBits(5, 0, true), Long.MAX_UNSIGNED_VALUE];
  const SIGNED = [0, Long.ZERO, 1, -1, Number.MIN_SAFE_INTEGER, Long.fromBits(0, 1), Long.MAX_VALUE, Long.MIN_VALUE];
  const single = (f: protobuf.Field, depth: number): unknown[] => {
    if (f.resolvedType instanceof protobuf.Enum) return [0, 1, 99];
    if (f.resolvedType instanceof protobuf.Type) return depth > 0 ? [{}, some(f.resolvedType, depth - 1)] : [{}];
    const of = SCALARS[f.type] ?? (/^u|^fixed64/.test(f.type) ? UNSIGNED : /64$/.test(f.type) ? SIGNED : undefined);
    if (!of) throw new Error(`no values for ${f.type}`);
    return of;
  };
  const values = (f: protobuf.Field, depth: number): unknown[] => {
    const one = single(f, depth);
    if (f.map) return [{}, { '': one[0] }, { k: one[0], ğ: one[one.length - 1] }];
    return f.repeated ? [[], [one[0]], one] : one;
  };
  function some(type: protobuf.Type, depth: number): Value {
    return Object.fromEntries(type.fieldsArray.filter(() => random() < 0.6).map((f) => [f.name, pick([null, undefined, ...values(f, depth)])]));
  }

  const same = (type: string, message: Value) => {
    const was = old[type]!.encode(message).finish();
    const bytes = hex(was);
    const got = [now[type]!.encode(message), now[type]!.encode(now[type]!.create(message)), now[type]!.encode(now[type]!.decode(was))];
    // The window's own module has the encoders the app calls, and those alone.
    if (window[type]?.encode) got.push(window[type].encode(message));
    const expected = [bytes, hex(old[type]!.encode(old[type]!.create(message)).finish()), hex(old[type]!.encode(old[type]!.decode(was)).finish())];
    if (got.length > 3) expected.push(bytes);
    const sent = got.map((w) => hex(w.finish()));
    if (sent.join() !== expected.join()) expect({ type, message, sent }).toEqual({ type, message, sent: expected });
    return was.length;
  };

  it('changes every field of the schema, and the module has the same types', () => {
    expect(Object.keys(now).sort()).toEqual(Object.keys(old).sort());
    const all = messages.flatMap((t) => t.fieldsArray);
    const lists = all.filter((f) => f.repeated && !f.map).length;
    expect([slim.fields, slim.lists]).toEqual([all.length - lists, lists]);
    const long = all.filter((f) => /64$/.test(f.type) && !f.repeated && !f.map && !f.hasPresence).length;
    expect([slim.longTests, slim.longZeros]).toEqual([long, long]);
    expect(slim.code).not.toContain('hasOwnProperty');
  });

  it('for each field alone, at its zero, its ends, null and undefined', () => {
    for (const type of messages) {
      expect(same(type.name, {})).toBe(0);
      for (const f of type.fieldsArray) {
        for (const none of [null, undefined]) expect(same(type.name, { [f.name]: none })).toBe(0);
        const lengths = values(f, 1).map((v) => same(type.name, { [f.name]: v }));
        // What tells "absent" from "zero": a oneof member, an `optional` and a message are sent at their zero, a plain field is not.
        const present = !f.repeated && !f.map && (!!f.hasPresence || f.resolvedType instanceof protobuf.Type);
        expect(lengths[0]! > 0, `${type.name}.${f.name} at zero`).toBe(present);
      }
    }
  });

  it('for whole messages, from a fixed seed', () => {
    for (const type of messages) for (let i = 0; i < 6; i += 1) same(type.name, some(type, 2));
  });

  it('for the published fixtures', () => {
    let read = 0;
    for (const file of readdirSync('../../schema/fixtures', { recursive: true, encoding: 'utf8' })) {
      const name = /(?:^|[/\\])(?:agora\.v1\.)?(\w+)(?:\.[^/\\]*)?\.bin$/.exec(file)?.[1];
      if (!name || !old[name]) continue;
      same(name, old[name].decode(readFileSync(join('../../schema/fixtures', file))));
      read += 1;
    }
    expect(read).toBeGreaterThan(1000);
  });

  it('refuses a field whose test does not pair with its default, and a line of another shape', () => {
    const code = (test: string, def: string, own = '$Object.hasOwnProperty.call(message, "a")') => 'const $root = {};\n' +
      `  M.prototype.a = ${def};\n  M.encode = function (message, writer, _depth) {\n    if (message.a != null && ${own}${test})\n  };\n`;
    expect(slimEncode(code(' && message.a !== ""', '""')).code).toContain('    if (message.a != null && message.a !== "")\n');
    expect(slimEncode(code('', 'null')).fields).toBe(1);
    expect(() => slimEncode(code('', '""'))).toThrow(/does not pair/);
    expect(() => slimEncode(code(' && message.a !== 0', '1'))).toThrow(/does not pair/);
    expect(() => slimEncode(code(' && message.b !== 0', '0'))).toThrow(/does not pair/);
    expect(() => slimEncode(code('', 'null', '$Object.hasOwnProperty.call(message, "b")'))).toThrow(/does not pair/);
    expect(() => slimEncode(code('', 'null', 'Object.hasOwn(message, "a")'))).toThrow(/does not pair/);
    expect(() => slimEncode(code('', 'null').replace('!= null', '!== null'))).toThrow(/1 fields to send, 0 lists, 1 questions, 0 lines/);
    expect(() => slimEncode(`${code('', 'null')}  M.prototype.b = null;\n`)).toThrow(/2 fields to send, 0 lists, 1 questions, 1 lines/);
    expect(() => slimEncode('nothing here')).toThrow(/0 fields/);
  });
});
