// The desktop app's zoom keys (net/desktopZoom.ts, ADR-0048 Amendment C): which keys ask the shell to zoom, and that a terminal keeps
// its Control keys.
import { describe, expect, it, vi } from 'vitest';
import { COMMANDS } from '../keys/commands';
import { askDesktopZoom, installDesktopZoom, ZOOM_COMMANDS, zoomStep, type ZoomKey } from './desktopZoom';

const key = (code: string, mods: Partial<Omit<ZoomKey, 'code'>> = {}): ZoomKey => ({
  code, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...mods,
});

describe('the zoom keys on Windows and Linux', () => {
  it('Ctrl+=, Ctrl++ and the keypad zoom in; Ctrl+- and the keypad zoom out; Ctrl+0 and the keypad reset', () => {
    expect(zoomStep(key('Equal', { ctrlKey: true }), false, false)).toBe('in');
    expect(zoomStep(key('Equal', { ctrlKey: true, shiftKey: true }), false, false)).toBe('in');
    expect(zoomStep(key('NumpadAdd', { ctrlKey: true }), false, false)).toBe('in');
    expect(zoomStep(key('Minus', { ctrlKey: true }), false, false)).toBe('out');
    expect(zoomStep(key('NumpadSubtract', { ctrlKey: true }), false, false)).toBe('out');
    expect(zoomStep(key('Digit0', { ctrlKey: true }), false, false)).toBe('reset');
    expect(zoomStep(key('Numpad0', { ctrlKey: true }), false, false)).toBe('reset');
  });

  it('leaves every key to a terminal that has the keyboard (Ctrl+- is undo in shells and editors)', () => {
    for (const code of ['Equal', 'Minus', 'Digit0', 'NumpadAdd']) expect(zoomStep(key(code, { ctrlKey: true }), false, true)).toBeUndefined();
  });

  it('takes no other key: no Control, Alt or Meta with it, Shift only on zoom in, and other keys', () => {
    expect(zoomStep(key('Equal'), false, false)).toBeUndefined();
    expect(zoomStep(key('Equal', { ctrlKey: true, altKey: true }), false, false)).toBeUndefined();
    expect(zoomStep(key('Equal', { ctrlKey: true, metaKey: true }), false, false)).toBeUndefined();
    expect(zoomStep(key('Minus', { ctrlKey: true, shiftKey: true }), false, false)).toBeUndefined();
    expect(zoomStep(key('Digit0', { ctrlKey: true, shiftKey: true }), false, false)).toBeUndefined();
    expect(zoomStep(key('KeyK', { ctrlKey: true }), false, false)).toBeUndefined();
  });
});

describe('the zoom key on macOS', () => {
  it('⌘+Shift+= zooms in, in a terminal too; ⌘=, ⌘- and ⌘0 stay the native menu\'s', () => {
    expect(zoomStep(key('Equal', { metaKey: true, shiftKey: true }), true, false)).toBe('in');
    expect(zoomStep(key('Equal', { metaKey: true, shiftKey: true }), true, true)).toBe('in');
    expect(zoomStep(key('Equal', { metaKey: true }), true, false)).toBeUndefined();
    expect(zoomStep(key('Minus', { metaKey: true }), true, false)).toBeUndefined();
    expect(zoomStep(key('Digit0', { metaKey: true }), true, false)).toBeUndefined();
    // Control keys belong to terminal programs on a Mac too.
    expect(zoomStep(key('Equal', { ctrlKey: true }), true, false)).toBeUndefined();
  });
});

type Listener = (e: KeyboardEvent) => void;
const fakeWindow = (invoke?: (cmd: string, args: Record<string, unknown>) => Promise<unknown>) => {
  const listeners = new Set<Listener>();
  return {
    ...(invoke ? { isTauri: true, __TAURI_INTERNALS__: { invoke } } : {}),
    addEventListener: (_: string, l: Listener) => { listeners.add(l); },
    removeEventListener: (_: string, l: Listener) => { listeners.delete(l); },
    press(k: ZoomKey, target: unknown = null) {
      const e = { ...k, target, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; } };
      for (const l of listeners) l(e as unknown as KeyboardEvent);
      return e;
    },
    listeners,
  };
};

describe('listening in the app', () => {
  it('asks the shell for the step and keeps the key from the page', () => {
    const invoke = vi.fn(async () => undefined);
    const w = fakeWindow(invoke);
    const stop = installDesktopZoom(false, w as never);
    const e = w.press(key('Minus', { ctrlKey: true }));
    expect(e.defaultPrevented).toBe(true);
    expect(invoke).toHaveBeenCalledWith('page_zoom', { step: 'out' });
    stop();
    expect(w.listeners.size).toBe(0);
  });

  it('lets a terminal keep the key and asks nothing', () => {
    const invoke = vi.fn(async () => undefined);
    const w = fakeWindow(invoke);
    installDesktopZoom(false, w as never);
    const terminal = { closest: (s: string) => (s === '.xterm' ? {} : null), tagName: 'TEXTAREA', getAttribute: () => null };
    const e = w.press(key('Minus', { ctrlKey: true }), terminal);
    expect(e.defaultPrevented).toBe(false);
    expect(invoke).not.toHaveBeenCalled();
  });

  it('does nothing in a browser, and a refused or busy step is quiet', async () => {
    const w = fakeWindow();
    installDesktopZoom(false, w as never);
    expect(w.listeners.size).toBe(0);
    const refusing = fakeWindow(async () => { throw 'refused'; });
    installDesktopZoom(false, refusing as never);
    expect(() => refusing.press(key('Equal', { ctrlKey: true }))).not.toThrow();
  });
});

describe('the zoom commands (t-3985)', () => {
  it('are three commands of the window, one per step, whose default keys are the app\'s zoom keys', () => {
    expect(ZOOM_COMMANDS.map((z) => z.step)).toEqual(['in', 'out', 'reset']);
    for (const { id } of ZOOM_COMMANDS) {
      const c = COMMANDS.find((x) => x.id === id);
      expect(c, id).toBeDefined();
      expect(c?.group).toBe('appearance');
    }
    const keys = (id: string) => COMMANDS.find((x) => x.id === id)?.keys;
    expect(keys('window.zoom-in')).toEqual(['ctrl+=', 'meta+=']);
    expect(keys('window.zoom-out')).toEqual(['ctrl+-', 'meta+-']);
    expect(keys('window.zoom-reset')).toEqual(['ctrl+0', 'meta+0']);
  });

  it('ask the app for their step, and nothing in a browser', () => {
    const invoke = vi.fn(async () => undefined);
    for (const { step } of ZOOM_COMMANDS) expect(askDesktopZoom(step, fakeWindow(invoke))).toBe(true);
    expect(invoke.mock.calls).toEqual([['page_zoom', { step: 'in' }], ['page_zoom', { step: 'out' }], ['page_zoom', { step: 'reset' }]]);
    expect(askDesktopZoom('in', fakeWindow())).toBe(false);
    expect(askDesktopZoom('in', undefined)).toBe(false);
  });

  it('a refused or busy step is quiet', () => {
    expect(() => askDesktopZoom('out', fakeWindow(async () => { throw 'busy'; }))).not.toThrow();
  });
});
