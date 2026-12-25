import { describe, expect, it } from 'vitest';
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import protobuf from 'protobufjs';
import { pruneCodecs, pruneMethod, pruneTypes, pruneUnknowns } from './pruneEncode';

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
function receivedTypes() {
  const root = new protobuf.Root();
  root.resolvePath = (_, file) => resolve('../../schema', file);
  const files = readdirSync('../../schema/agora/v1')
    .filter(n => n.endsWith('.proto') && n !== 'adapter.proto' && n !== 'replica.proto');
  root.loadSync(files.map(n => 'agora/v1/' + n)).resolveAll();
  const types = new Set<protobuf.Type>();
  for (const name of receiveRoots) {
    types.add(root.lookupType('agora.v1.' + name));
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
async function productionModule() {
  const source = readFileSync('src/gen/agora.js', 'utf8');
  const code = pruneCodecs(source, 'src');
  const dir = mkdtempSync(join(tmpdir(), 'web-codecs-'));
  try {
    const file = join(dir, 'pruned.mjs');
    const runtime = createRequire(import.meta.url).resolve('protobufjs/minimal.js');
    writeFileSync(file, code.replace('"protobufjs/minimal.js"', JSON.stringify(pathToFileURL(runtime).href)));
    return await import(/* @vite-ignore */ pathToFileURL(file).href);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const { agora } = await productionModule();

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
