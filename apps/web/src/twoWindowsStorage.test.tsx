// @vitest-environment jsdom
// F519015's shape outside Settings (agent-313 found it in terminal/prefs.ts): two windows of one browser share its storage, and a window
// that writes back its whole copy from when it loaded undoes what the other window chose meanwhile. Each "window" here is a fresh copy
// of the module (vi.resetModules and a dynamic import) over the one jsdom localStorage; a `storage` event is what a browser sends to the
// other windows when one writes.
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { checkPackage } from './plugins/package';
import { createPluginStore } from './plugins/store';
import { ENTRY, baseManifest, bundle } from './plugins/testPackage';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

beforeEach(() => { localStorage.clear(); vi.resetModules(); });
afterEach(() => { localStorage.clear(); });

const window2 = async <T,>(path: string): Promise<T> => { vi.resetModules(); return await import(/* @vite-ignore */ path) as T; };
const told = (key: string) => window.dispatchEvent(new StorageEvent('storage', { key }));

describe('closed agents cleared from the list (net/dismissed.ts)', () => {
  type M = typeof import('./net/dismissed');
  it("one window's clearing is kept when another window clears others", async () => {
    const a = await window2<M>('./net/dismissed');
    const b = await window2<M>('./net/dismissed');
    a.dismiss(['n1/a-1']);
    b.dismiss(['n1/a-2']);
    expect(JSON.parse(localStorage.getItem('agora.dismissed')!).sort()).toEqual(['n1/a-1', 'n1/a-2']);
  });
  it('the other window follows a clearing', async () => {
    const a = await window2<M>('./net/dismissed');
    const b = await window2<M>('./net/dismissed');
    const heard = vi.fn();
    b.subscribeDismissed(heard);
    a.dismiss(['n1/a-1']);
    told('agora.dismissed');
    expect(b.dismissedIds().has('n1/a-1')).toBe(true);
    expect(heard).toHaveBeenCalled();
  });
});

describe("plugins' mute and order (plugins/presentation.ts)", () => {
  type M = typeof import('./plugins/presentation');
  it("one window's mute is kept when another window mutes another plugin", async () => {
    const a = (await window2<M>('./plugins/presentation')).createPresentation();
    const b = (await window2<M>('./plugins/presentation')).createPresentation();
    a.mute('p1', true);
    b.mute('p2', true);
    expect(JSON.parse(localStorage.getItem('agora.plugins.notice-mutes.v1')!).sort()).toEqual(['p1', 'p2']);
  });
  it('a window whose storage takes no writes keeps its own mutes and moves, one after another', async () => {
    const p = (await window2<M>('./plugins/presentation')).createPresentation();
    const refuse = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('QuotaExceededError'); });
    try {
      p.mute('p1', true);
      p.mute('p2', true);
      expect([...p.state().muted].sort()).toEqual(['p1', 'p2']);
      p.move(['x', 'y', 'z'], 'z', -1); // x z y
      p.move(['x', 'y', 'z'], 'x', 1); // z x y
      expect(p.state().order).toEqual(['z', 'x', 'y']);
    } finally { refuse.mockRestore(); }
  });
  it("one window's move is kept when another window moves another plugin", async () => {
    const a = (await window2<M>('./plugins/presentation')).createPresentation();
    const b = (await window2<M>('./plugins/presentation')).createPresentation();
    a.move(['x', 'y', 'z'], 'z', -1); // x z y
    b.move(['x', 'y', 'z'], 'x', 1); // onto x z y: z x y
    const order = JSON.parse(localStorage.getItem('agora.plugins.presentation-order.v1')!) as string[];
    expect(order.indexOf('z')).toBeLessThan(order.indexOf('y'));
    expect(order.indexOf('z')).toBeLessThan(order.indexOf('x'));
  });
});

describe("a board's lanes (components/boardColumnPrefs.ts)", () => {
  type M = typeof import('./components/boardColumnPrefs');
  it("one window's folded lane stays folded when another window widens another lane", async () => {
    const setters: ((lane: string, pref: { fold?: boolean; width?: number } | undefined) => void)[] = [];
    for (let i = 0; i < 2; i++) {
      const { useLanePrefs } = await window2<M>('./components/boardColumnPrefs');
      const Board = () => { setters[i] = useLanePrefs('p1')[1]; return null; };
      const host = document.createElement('div');
      act(() => createRoot(host).render(<Board />));
    }
    act(() => setters[0]!('done', { fold: true }));
    act(() => setters[1]!('doing', { width: 400 }));
    const kept = JSON.parse(localStorage.getItem('agora.board.lanes.v1')!);
    expect(kept.boards.p1).toEqual({ done: { fold: true }, doing: { width: 400 } });
  });
});

describe("the sidebars' widths and pins (net/layout.ts, written by Console)", () => {
  type M = typeof import('./net/layout');
  it("one window's width is kept when another window only switches agent", async () => {
    localStorage.setItem('agora.layout', JSON.stringify({ pinned: ['n1/a-1'], layout: 'single', touched: true, leftWidth: 240 }));
    const a = await window2<M>('./net/layout');
    const b = await window2<M>('./net/layout');
    const was = a.loadLayout()!;
    const seen = b.loadLayout()!;
    a.saveLayout({ ...was, leftWidth: 320 });
    b.saveLayout({ ...seen, active: 'n1/a-1' });
    const kept = () => JSON.parse(localStorage.getItem('agora.layout')!);
    expect(kept().leftWidth).toBe(320);
    expect(kept().active).toBe('n1/a-1');
    // B switches agent again, still holding its old width: A's width stays (agent-305).
    b.saveLayout({ ...seen, active: 'n1/a-2' });
    expect(kept().leftWidth).toBe(320);
    expect(kept().active).toBe('n1/a-2');
    // B really changes the width: B's wins.
    b.saveLayout({ ...seen, active: 'n1/a-2', leftWidth: 280 });
    expect(kept().leftWidth).toBe(280);
  });
});

describe('development plugins kept in this browser (plugins/store.ts)', () => {
  const memory = () => {
    const m = new Map<string, string>();
    return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => { m.set(k, v); }, removeItem: (k: string) => { m.delete(k); } };
  };
  const pkg = async (id: string) => {
    const files = { 'panel.js': ENTRY };
    const bytes = bundle(files, { manifest: baseManifest(files, { id }) });
    const r = await checkPackage(bytes, '0.3.39');
    if (!r.ok) throw new Error(r.code);
    return { plugin: r.plugin, text: new TextDecoder().decode(bytes) };
  };
  it("one window's plugin is kept when another window adds another", async () => {
    const kv = memory();
    const a = createPluginStore({ kv, version: '0.3.39' });
    const b = createPluginStore({ kv, version: '0.3.39' });
    await a.start();
    await b.start();
    const one = await pkg('one');
    const two = await pkg('two');
    a.install(one.plugin, one.text, []);
    b.install(two.plugin, two.text, []);
    expect(createPluginStore({ kv, version: '0.3.39' }).kept().map((p) => p.id).sort()).toEqual(['one', 'two']);
  });
});
