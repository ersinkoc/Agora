// @vitest-environment jsdom
// ADR-0199 step 4: Alt+V in a pane that takes images reads the clipboard; an image goes as a pasted one, and anything else gives the
// program the key's own bytes. The real XtermRenderer, over an xterm that takes anything (only the key handler and input matter here).
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

const xterm = vi.hoisted(() => ({
  selection: '',
  key: undefined as ((e: KeyboardEvent) => boolean) | undefined,
  selected: undefined as (() => void) | undefined,
  input: [] as string[],
  textarea: undefined as HTMLTextAreaElement | undefined,
}));

vi.mock('@xterm/xterm', () => {
  // Any other member is a function that returns a disposable that is itself anything, so the constructor's set-up goes through.
  const anything = (): unknown => new Proxy(function () {}, {
    get: (_t, key) => (key === 'dispose' ? () => {} : key === Symbol.toPrimitive ? () => 0 : anything()),
    apply: () => anything(),
    set: () => true,
  });
  class Terminal {
    constructor() {
      return new Proxy(this, {
        get: (target, key) => {
          if (key === 'hasSelection') return () => xterm.selection !== '';
          if (key === 'getSelection') return () => xterm.selection;
          if (key === 'attachCustomKeyEventHandler') return (fn: (e: KeyboardEvent) => boolean) => { xterm.key = fn; };
          if (key === 'textarea') return xterm.textarea;
          if (key === 'input') return (data: string) => { xterm.input.push(data); };
          if (key === 'onSelectionChange') return (fn: () => void) => { xterm.selected = fn; return { dispose() {} }; };
          return key in target ? Reflect.get(target, key) : anything();
        },
        set: () => true,
      });
    }
  }
  return { Terminal };
});
vi.mock('@xterm/addon-fit', () => ({ FitAddon: class {} }));
vi.mock('@xterm/addon-search', () => ({ SearchAddon: class {} }));
vi.mock('@xterm/addon-unicode11', () => ({ Unicode11Addon: class {} }));
vi.mock('@xterm/addon-webgl', () => ({ WebglAddon: class {} }));
vi.mock('@xterm/addon-web-links', () => ({ WebLinksAddon: class {} }));
vi.mock('@xterm/xterm/css/xterm.css', () => ({}));

const { XtermRenderer } = await import('./renderer');

const settle = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };
const altV = (m: Partial<{ shiftKey: boolean; ctrlKey: boolean; repeat: boolean }> = {}) =>
  new KeyboardEvent('keydown', { key: 'v', code: 'KeyV', altKey: true, cancelable: true, ...m });
let reads: number;
const clipboard = (types: string[] | 'refused' | Promise<never>) => {
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { read: async () => {
    reads++;
    if (types === 'refused') throw new DOMException('', 'NotAllowedError');
    if (types instanceof Promise) return types;
    return [{ types, getType: async (t: string) => new Blob(['GIF89a'], { type: t }) }];
  } } });
};
let taken: File[][];
let refusals: unknown[];
let takes: boolean;
const renderer = () => {
  const r = new XtermRenderer();
  r.onImagePaste((files, refused) => { taken.push(files); refusals.push(refused); }, () => takes);
  return r;
};

// The desktop app around the page: its answer to `read_clipboard_image`, thrown when it is a string.
let asked: string[];
const app = (gives: Uint8Array | string | undefined) => {
  asked = [];
  Object.assign(window, gives === undefined ? { isTauri: undefined, __TAURI_INTERNALS__: undefined } : { isTauri: true, __TAURI_INTERNALS__: { invoke: async (cmd: string) => {
    asked.push(cmd);
    if (typeof gives === 'string') throw gives;
    return gives.buffer;
  } } });
};

// The terminal's own text field has the focus, as when a person types in it.
beforeEach(() => {
  xterm.input = []; reads = 0; taken = []; refusals = []; takes = true;
  xterm.textarea = document.createElement('textarea');
  document.body.append(xterm.textarea);
  xterm.textarea.focus();
});
afterEach(() => { app(undefined); Reflect.deleteProperty(navigator, 'clipboard'); xterm.textarea?.remove(); vi.useRealTimers(); });

it('sends an image on the clipboard as a pasted one, and types nothing', async () => {
  clipboard(['image/png']);
  renderer();
  const e = altV();
  expect(xterm.key?.(e)).toBe(false);
  expect(e.defaultPrevented).toBe(true);
  await settle();
  expect(taken.map((f) => f.map((x) => x.type))).toEqual([['image/png']]);
  expect(xterm.input).toEqual([]);
});

it('gives the program ESC v when the clipboard holds text, or the browser refuses the read', async () => {
  clipboard(['text/plain']);
  renderer();
  expect(xterm.key?.(altV())).toBe(false);
  await settle();
  clipboard('refused');
  expect(xterm.key?.(altV())).toBe(false);
  await settle();
  expect(xterm.input).toEqual(['\x1bv', '\x1bv']);
  expect(taken).toEqual([]);
});

it('leaves Alt+V to xterm in a pane that takes no images, without a clipboard, and other keys always', async () => {
  clipboard(['image/png']);
  takes = false;
  renderer();
  expect(xterm.key?.(altV())).toBe(true);
  takes = true;
  expect(xterm.key?.(altV({ shiftKey: true }))).toBe(true);
  expect(xterm.key?.(altV({ ctrlKey: true }))).toBe(true);
  await settle();
  expect(reads).toBe(0);
  Reflect.deleteProperty(navigator, 'clipboard');
  expect(xterm.key?.(altV())).toBe(true);
  expect(xterm.input).toEqual([]);
});

it('drops the answer of a pane closed while the clipboard was read', async () => {
  clipboard(['image/png']);
  const r = renderer();
  expect(xterm.key?.(altV())).toBe(false);
  r.dispose();
  await settle();
  expect(taken).toEqual([]);
  expect(xterm.input).toEqual([]);
});

it("reads nothing for a held key's repeats, or a key away from the terminal: the terminal's own path, as before", async () => {
  clipboard(['image/png']);
  renderer();
  expect(xterm.key?.(altV({ repeat: true }))).toBe(true);
  xterm.textarea?.blur();
  expect(xterm.key?.(altV())).toBe(true);
  await settle();
  expect(reads).toBe(0);
  expect(taken).toEqual([]);
});

it('gives the program ESC v when the pane stops taking images during the read, and uploads nothing', async () => {
  clipboard(['image/png']);
  renderer();
  expect(xterm.key?.(altV())).toBe(false);
  takes = false;
  await settle();
  expect(taken).toEqual([]);
  expect(xterm.input).toEqual(['\x1bv']);
});

it('gives the program ESC v when the clipboard has not answered in time, and drops a late answer', async () => {
  vi.useFakeTimers();
  let late!: (items: unknown) => void;
  clipboard(new Promise<never>((resolve) => { late = resolve as (items: unknown) => void; }));
  renderer();
  expect(xterm.key?.(altV())).toBe(false);
  await vi.advanceTimersByTimeAsync(1999);
  expect(xterm.input).toEqual([]);
  await vi.advanceTimersByTimeAsync(1);
  expect(xterm.input).toEqual(['\x1bv']);
  late([{ types: ['image/png'], getType: async (t: string) => new Blob(['GIF89a'], { type: t }) }]);
  await settle();
  expect(taken).toEqual([]);
  expect(xterm.input).toEqual(['\x1bv']);
});

// ADR-0204: the Linux desktop app's webview refuses the page's read.
it('takes the image the desktop app reads when its webview refuses the read or has none', async () => {
  app(new Uint8Array([1, 2, 3]));
  clipboard('refused');
  renderer();
  expect(xterm.key?.(altV())).toBe(false);
  await settle();
  Reflect.deleteProperty(navigator, 'clipboard');
  expect(xterm.key?.(altV())).toBe(false);
  await settle();
  expect(asked).toEqual(['read_clipboard_image', 'read_clipboard_image']);
  expect(taken.map((f) => f.map((x) => [x.name, x.type, x.size]))).toEqual([[['clipboard-1.png', 'image/png', 3]], [['clipboard-1.png', 'image/png', 3]]]);
  expect(xterm.input).toEqual([]);
});

it("asks the desktop app only after a refusal, says an image that is too large, and gives the program ESC v for the rest", async () => {
  app(new Uint8Array([1]));
  clipboard(['text/plain']);
  renderer();
  expect(xterm.key?.(altV())).toBe(false);
  await settle();
  expect(asked).toEqual([]);
  expect(xterm.input).toEqual(['\x1bv']);
  clipboard('refused');
  app('clipboard.no_image');
  expect(xterm.key?.(altV())).toBe(false);
  await settle();
  expect(xterm.input).toEqual(['\x1bv', '\x1bv']);
  expect(taken).toEqual([]);
  app('clipboard.too_large');
  expect(xterm.key?.(altV())).toBe(false);
  await settle();
  expect(taken).toEqual([[]]);
  expect(refusals).toEqual([['too-large']]);
});
