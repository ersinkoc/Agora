import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { withoutJson } from './threeJson';

const core = readFileSync(new URL('./node_modules/three/build/three.core.js', import.meta.url), 'utf8').replace(/\r\n/g, '\n');

/** What three's core exports, run from its text. */
function run(code: string): Record<string, unknown> {
  const body = code.replace(/^export \{([\s\S]*?)\};/m, (_, names: string) => `return {${names.replace(/([\w$]+) as ([\w$]+)/g, '$2: $1')}};`);
  return new Function('window', body)(undefined) as Record<string, unknown>;
}

/** Every method of every class it exports, by class and name, with its text. */
function methods(all: Record<string, unknown>): Map<string, string> {
  const out = new Map<string, string>();
  for (const [name, value] of Object.entries(all)) {
    if (typeof value !== 'function') continue;
    if (!/^class\b/.test(String(value))) { out.set(name, String(value)); continue; }
    for (const [where, holder] of [['', value.prototype], ['static ', value]] as const) for (const [key, d] of Object.entries(Object.getOwnPropertyDescriptors(holder))) {
      if (key !== 'constructor') for (const f of [d.value, d.get, d.set]) if (typeof f === 'function') out.set(`${name} ${where}${key}`, String(f));
    }
  }
  return out;
}

describe("three's JSON methods", () => {
  it('are left out of the build, and every other method and function stays as it was', () => {
    const before = methods(run(core)), after = methods(run(withoutJson(core)));
    const json = [...before.keys()].filter((name) => /\b(?:toJSON|fromJSON)$/.test(name));
    expect(json.length).toBeGreaterThan(60);
    expect([...before].filter(([name]) => !json.includes(name))).toEqual([...after]);
  }, 30_000);

  it('were called only by the loaders of its own format', () => {
    const callers = new Set<string>();
    let at = '';
    for (const line of withoutJson(core).split('\n')) {
      at = /^(?:class|function) ([\w$]+)/.exec(line)?.[1] ?? at;
      if (/\b(?:toJSON|fromJSON)\b/.test(line) && !/^\s*(?:\*|\/\/)/.test(line)) callers.add(at);
    }
    // The two functions only served the methods that are gone.
    expect([...callers].sort()).toEqual(['BufferGeometryLoader', 'MaterialLoader', 'ObjectLoader', 'toJSON', 'toJSON$1']);
    // The renderer is in the other file.
    expect(readFileSync(new URL('./node_modules/three/build/three.module.js', import.meta.url), 'utf8')).not.toMatch(/\b(?:toJSON|fromJSON)\b/);
  });

  it('stop the build when a new three writes them another way', () => {
    expect(() => withoutJson('export const REVISION = "999";')).toThrow(/look at the new three/);
    expect(() => withoutJson(core.replace('\n\ttoJSON() {\n', '\n\t\ttoJSON() {\n'))).toThrow(/look at the new three/);
  });
});
