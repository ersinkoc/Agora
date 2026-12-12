// @vitest-environment jsdom
// t-6420 (agent-224's decision): an explicit terminal copy (the copy key, the terminal's right-click Copy) that the browser refuses is
// said in the window's Copy refused notice; copy on select stays silent, its selection still there to copy by hand. The real
// XtermRenderer, over an xterm that takes anything (only the selection, the key handler and the selection event matter here).
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

const xterm = vi.hoisted(() => ({
  selection: '',
  key: undefined as ((e: KeyboardEvent) => boolean) | undefined,
  selected: undefined as (() => void) | undefined,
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

const { copyRefused } = await import('../net/copyRefused');
const { XtermRenderer } = await import('./renderer');
const { setTerminalPrefs, DEFAULT_PREFS } = await import('./prefs');

let written: string[];
const browser = (refuses: boolean) => {
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async (text: string) => { if (refuses) throw new DOMException('', 'NotAllowedError'); written.push(text); } } });
  Object.defineProperty(document, 'execCommand', { configurable: true, value: () => false });
};
const settle = async () => { for (let i = 0; i < 5; i++) await Promise.resolve(); };
// The copy key on this platform (jsdom is not a Mac): Ctrl+Shift+C.
const copyKey = () => new KeyboardEvent('keydown', { key: 'C', code: 'KeyC', ctrlKey: true, shiftKey: true, cancelable: true });

beforeEach(() => { written = []; xterm.selection = 'cargo test -p agora'; });
afterEach(() => {
  copyRefused.close();
  Reflect.deleteProperty(navigator, 'clipboard');
  Reflect.deleteProperty(document, 'execCommand');
  setTerminalPrefs(DEFAULT_PREFS);
});

it('says a refused copy by the copy key in the notice, with the selection', async () => {
  browser(true);
  new XtermRenderer();
  expect(xterm.key?.(copyKey())).toBe(false);
  await settle();
  expect(copyRefused.get()).toBe('cargo test -p agora');
});

it("says a refused right-click Copy (copySelection) in the notice, and keeps copySelection's answer", async () => {
  browser(true);
  const r = new XtermRenderer();
  expect(r.copySelection()).toBe(true);
  await settle();
  expect(copyRefused.get()).toBe('cargo test -p agora');
  xterm.selection = '';
  expect(r.copySelection()).toBe(false);
});

it('keeps copy on select silent when the browser refuses it, and copies when it does not', async () => {
  setTerminalPrefs({ copyOnSelect: true });
  browser(true);
  new XtermRenderer();
  xterm.selected?.();
  await settle();
  expect(copyRefused.get()).toBeUndefined();
  browser(false);
  xterm.selected?.();
  await settle();
  expect(written).toEqual(['cargo test -p agora']);
  expect(copyRefused.get()).toBeUndefined();
});

it('an explicit copy that works says nothing', async () => {
  browser(false);
  new XtermRenderer();
  xterm.key?.(copyKey());
  await settle();
  expect(written).toEqual(['cargo test -p agora']);
  expect(copyRefused.get()).toBeUndefined();
});
