// onFontsLoaded measures again a frame after the fonts load (loadingdone and fonts.ready), and not once stopped. A tab strip that did
// not kept the give-way it chose in the fallback font (e2e-tab-frame at 390 px, from 3a23d378d until this helper).
import { afterEach, describe, expect, it, vi } from 'vitest';
import { onFontsLoaded } from './fontsLoaded';

const frames: (() => void)[] = [];
const listeners = new Set<() => void>();
let ready: () => void = () => {};
const install = () => {
  const fonts = { ready: new Promise<void>((r) => { ready = r; }), addEventListener: (_: string, f: () => void) => listeners.add(f), removeEventListener: (_: string, f: () => void) => listeners.delete(f) };
  vi.stubGlobal('document', { fonts });
  vi.stubGlobal('requestAnimationFrame', (f: () => void) => frames.push(f));
  vi.stubGlobal('cancelAnimationFrame', () => {});
};
const flushFrames = () => { while (frames.length) frames.shift()?.(); };

describe('onFontsLoaded', () => {
  afterEach(() => { vi.unstubAllGlobals(); frames.length = 0; listeners.clear(); });

  it('measures a frame after a font finishes loading and after fonts.ready', async () => {
    install();
    const measure = vi.fn();
    onFontsLoaded(measure);
    expect(listeners.size).toBe(1);
    for (const f of listeners) f();
    expect(measure).not.toHaveBeenCalled(); // waits a frame
    flushFrames();
    expect(measure).toHaveBeenCalledTimes(1);
    ready();
    await Promise.resolve(); await Promise.resolve();
    flushFrames();
    expect(measure).toHaveBeenCalledTimes(2);
  });

  it('stops listening and never measures once stopped', async () => {
    install();
    const measure = vi.fn();
    const stop = onFontsLoaded(measure);
    for (const f of listeners) f();
    stop();
    expect(listeners.size).toBe(0);
    flushFrames();
    ready();
    await Promise.resolve(); await Promise.resolve();
    flushFrames();
    expect(measure).not.toHaveBeenCalled();
  });

  it('is a no-op without a document', () => {
    vi.stubGlobal('document', undefined);
    expect(() => onFontsLoaded(() => {})()).not.toThrow();
  });
});
