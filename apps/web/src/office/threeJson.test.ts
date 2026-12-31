import { readdirSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

// The build leaves three's `toJSON` and `fromJSON` out (apps/web/threeJson.ts, t-17982). In the built app only, a file that asks for one
// fails, and `JSON.stringify` of a colour or a vector gives other text than here. To need them again, take the plugin out of vite.config.ts.
// A class of an addon may have a `static fromJSON` of its own; that is no call.
const NEEDS = /(?<!static )\b(?:toJSON|fromJSON|ObjectLoader|MaterialLoader|BufferGeometryLoader|AnimationClip|KeyframeTrack|userData|structuredClone)\b/;

// Every `JSON.stringify` in a file that uses three, by the first line of its call. All of these write names, numbers and yes or no.
// A new one goes on this list once someone has seen that nothing of three's is in it.
const WRITES = [
  'office/scene.ts: JSON.stringify([selection?.machine, selection?.floor, visible.map((building) => {',
  'office/scene.ts: JSON.stringify([selection?.machine, selection?.floor, route?.key, visible.map((b) => b.id)]);',
  'office/scene.ts: JSON.stringify([layoutKey, selection?.agent]);',
  "office/scene.ts: JSON.stringify([document.documentElement.getAttribute('style'), document.documentElement.dataset.theme]);",
];

const plain = (code: string) => code.replace(/\/\*[\s\S]*?\*\/|(^|\s)\/\/.*$/gm, '$1');
const needs = (code: string) => NEEDS.exec(plain(code))?.[0];
const writes = (code: string) => [...plain(code).matchAll(/JSON\.stringify\b.*$/gm)].map((m) => m[0].trim());

const src = new URL('../', import.meta.url);
const files = (readdirSync(src, { recursive: true }) as string[]).map((f) => f.replace(/\\/g, '/')).filter((f) => /\.[jt]sx?$/.test(f) && !f.includes('.test.') && !f.startsWith('gen/'))
  .map((f) => ({ name: f, code: readFileSync(new URL(f, src), 'utf8') })).filter(({ code }) => /['"]three(?:\/[^'"]*)?['"]/.test(code));
const addons = [...new Set(files.flatMap(({ code }) => [...code.matchAll(/['"]three\/addons\/([^'"]+)['"]/g)].map((m) => m[1]!)))]
  .map((f) => ({ name: f, code: readFileSync(new URL(`../../node_modules/three/examples/jsm/${f}`, import.meta.url), 'utf8') }));

describe('what the app asks of three', () => {
  it('is never its JSON', () => {
    expect(files.map((f) => f.name)).toContain('office/scene.ts');
    expect(addons.length).toBeGreaterThan(0);
    for (const { name, code } of [...files, ...addons]) expect(needs(code), name).toBeUndefined();
    expect([...files, ...addons].flatMap(({ name, code }) => writes(code).map((call) => `${name}: ${call}`)).sort()).toEqual([...WRITES].sort());
  });

  it('is refused when it is, however it is asked', () => {
    expect(needs('const saved = scene.toJSON();')).toBe('toJSON');
    expect(needs('new Color().fromJSON(x)')).toBe('fromJSON');
    expect(needs("import { ObjectLoader } from 'three';")).toBe('ObjectLoader');
    expect(needs('mesh.userData.color = tint;')).toBe('userData');
    expect(needs('static fromJSON( data ) { return new Box( data.width ); }')).toBeUndefined();
    expect(needs('static fromJSON( data ) { return super.fromJSON( data ); }')).toBe('fromJSON');
    expect(needs('// toJSON, once\nscene.clear();')).toBeUndefined();
    expect(writes('const key = JSON.stringify(palette.accent);')).toEqual(['JSON.stringify(palette.accent);']);
  });
});
