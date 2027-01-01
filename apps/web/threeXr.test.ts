import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { describe, expect, it } from 'vitest';
import { ANSWERED, asked, withoutXr } from './threeXr';

const file = new URL('./node_modules/three/build/three.module.js', import.meta.url);
const three = readFileSync(file, 'utf8').replace(/\r\n/g, '\n');
type Xr = Record<string, unknown> & { addEventListener(n: string, f: () => void): void; dispatchEvent(e: { type: string }): void };

/** The headset part of a renderer file, made as the renderer makes it. */
async function made(code: string, dir: string, name: string): Promise<Xr> {
  const core = new URL('./three.core.js', file).href;
  writeFileSync(join(dir, name), `${code.replaceAll("'./three.core.js'", `'${core}'`)}\nexport { WebXRManager as Part };\n`);
  const { Part } = await import(/* @vite-ignore */ pathToFileURL(join(dir, name)).href) as { Part: new (renderer: unknown, gl: unknown) => Xr };
  return new Part({}, { getContextAttributes: () => ({}) });
}

describe("three's headset part", () => {
  it('answers the renderer as the real one does while no headset is in use', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'three-xr-'));
    try {
      const real = await made(three, dir, 'real.mjs'), empty = await made(withoutXr(three), dir, 'empty.mjs');
      const answers = (xr: Xr) => Object.fromEntries(ANSWERED.map((name) => {
        const value = xr[name];
        if (typeof value !== 'function') return [name, value];
        // The camera is asked for only while a headset presents; the real one then hands out its own.
        if (name === 'getCamera') return [name, 'a function'];
        return [name, (value as (...a: unknown[]) => unknown).call(xr, name.endsWith('Listener') ? 'x' : undefined, () => undefined) ?? null];
      }));
      expect(answers(empty)).toEqual(answers(real));
      let heard = 0;
      empty.addEventListener('sessionstart', () => { heard += 1; });
      empty.dispatchEvent({ type: 'sessionstart' });
      expect(heard).toBe(1);
    } finally { rmSync(dir, { recursive: true, force: true }); }
  }, 30_000);

  it('is the only thing that changes in the renderer', () => {
    const out = withoutXr(three);
    const cut = (code: string) => code.replace(/^class WebXRManager [\s\S]*?^\}\n/m, '');
    expect(cut(out)).toBe(cut(three));
    expect(out.length).toBeLessThan(three.length - 20_000);
    expect(asked(cut(three))).toEqual(ANSWERED);
  });

  it('is not used by the Office', () => {
    const dir = new URL('./src/office/', import.meta.url);
    const uses = readdirSync(dir).filter((name) => /\.tsx?$/.test(name) && !name.includes('.test.') && /\.xr\b|WebXR|VRButton|ARButton/.test(readFileSync(new URL(name, dir), 'utf8')));
    expect(uses).toEqual([]);
  });

  it('stops the build when three writes it another way, or asks for more', () => {
    const red = (code: string) => expect(() => withoutXr(code)).toThrow(/look at the new three/);
    red('export const REVISION = "999";');
    red(three.replace('class WebXRManager extends', 'class XRManager extends'));
    red(three.replace('class WebXRManager extends EventDispatcher {', 'class WebXRManager {'));
    red(three.replace('new WebXRManager(', 'createXRManager('));
    red(three.replace('xr.dispose();', 'xr.dispose(); xr.getFoveation();'));
    red(`${three}\nclass WebXRManager extends EventDispatcher {\n\tthis.setAnimationLoop = 1;\n}\n`);
  });
});
