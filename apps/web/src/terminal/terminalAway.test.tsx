// @vitest-environment jsdom
// t-10820 (after t-10753): the Terminal tab of an agent whose machine is away stood empty. A terminal that has drawn nothing yet now
// says when it will ("Shown when <machine> is back"); it draws once the machine is back and its snapshot arrives, and a terminal that
// has drawn keeps its last screen when the machine goes away.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { TerminalEvent } from './frames';
import type { TerminalSession, TerminalSource } from './source';
import { TerminalView } from './TerminalView';

const resets: [string, string | undefined][] = [];
let alt = false;
vi.mock('./renderer', () => ({ XtermRenderer: class {
  onPasteConfirm() {} onInput() {}
  mount() {} write() {} resize() {}
  reset(screen: Uint8Array, history?: Uint8Array) { resets.push([new TextDecoder().decode(screen), history && new TextDecoder().decode(history)]); }
  historyLines() { return 1000; }
  onAlternateScreen() { return alt; }
  measure() { return { cols: 80, rows: 24 }; }
  setPrefs() {} setFontSize() {} onScrollState() {} onClipboardOffer() {} onLinkHover() {} onFindRequest() {} onMenuRequest() {} selectAll() {} onBell() {}
  applicationCursor() { return false; }
  focus() {} dispose() {} paste() {}
  scrollToBottom() {} copySelection() { return false; } find() { return false; } clearFind() {}
} }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLDivElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  alt = false;
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  vi.stubGlobal('matchMedia', (media: string) => ({ media, matches: false, addEventListener() {}, removeEventListener() {} }));
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.restoreAllMocks(); vi.unstubAllGlobals(); vi.useRealTimers();
});

function source() {
  let push: ((e: TerminalEvent) => void) | undefined;
  let given: { lines: number; capped: boolean } | undefined;
  const session: TerminalSession = { sendInput() {}, resize() {}, close() {}, historyGiven: () => given };
  const terminal: TerminalSource = { connect: (fn) => { push = fn; return session; } };
  const snapshot = () => act(() => { push?.({ type: 'snapshot', bytes: new TextEncoder().encode('screen') }); vi.advanceTimersByTime(5000); });
  // A reconnect whose replay the node gave back, `lines` of them.
  const reconnect = ({ bytes, lines }: { bytes: Uint8Array; lines: number }) => act(() => {
    given = { lines, capped: false };
    push?.({ type: 'snapshot', bytes: new TextEncoder().encode('screen'), history: bytes, reconnected: true });
    vi.advanceTimersByTime(5000);
  });
  return { terminal, snapshot, reconnect, resets: () => resets };
}
const said = () => host.querySelector('[data-terminal-away]')?.textContent ?? null;

it('says when an away machine\'s terminal will show, and stops saying it once the screen arrives', () => {
  const s = source();
  act(() => root.render(<TerminalView source={s.terminal} label="Terminal" away="desk" />));
  expect(said()).toBe(t('terminal-past-away', { name: '\u2068desk\u2069' }));
  // The machine is back: its snapshot draws the screen.
  act(() => root.render(<TerminalView source={s.terminal} label="Terminal" />));
  s.snapshot();
  expect(said()).toBeNull();
});

it('keeps a drawn screen without the line when its machine goes away', () => {
  const s = source();
  act(() => root.render(<TerminalView source={s.terminal} label="Terminal" />));
  s.snapshot();
  act(() => root.render(<TerminalView source={s.terminal} label="Terminal" away="desk" />));
  expect(said()).toBeNull();
});

it('says nothing for a terminal whose machine is there', () => {
  const s = source();
  act(() => root.render(<TerminalView source={s.terminal} label="Terminal" />));
  expect(said()).toBeNull();
});

it('offers a reconnect\'s replay when it would replace the pane\'s own lines, and loads it only on the click (ADR-0100 Amendment B)', () => {
  const s = source();
  act(() => root.render(<TerminalView source={s.terminal} label="Terminal" />));
  s.snapshot();
  // The pane holds 1000 lines; the node can give back 50: the replay is offered, not taken.
  s.reconnect({ bytes: new TextEncoder().encode('replay'), lines: 50 });
  const note = () => host.querySelector('[data-load-note]');
  expect(note()?.querySelector('span')?.textContent).toBe(t('terminal-load-missed', { given: 50, own: 1000 }));
  // The pane keeps its history: no reset was made for the offer.
  const before = s.resets().length;
  expect(s.resets().at(-1)).toEqual(['screen', undefined]);
  act(() => host.querySelector<HTMLButtonElement>('[data-load-missed]')?.click());
  expect(s.resets().slice(before)).toEqual([['screen', 'replay']]);
  expect(note()).toBeNull();
});

it('takes a reconnect\'s replay on the alternate screen, which has no scrollback to lose (ADR-0100 Amendment B)', () => {
  const s = source();
  act(() => root.render(<TerminalView source={s.terminal} label="Terminal" />));
  s.snapshot();
  alt = true;
  const before = s.resets().length;
  s.reconnect({ bytes: new TextEncoder().encode('replay'), lines: 2 });
  // Taken, not offered: the pane holds 1000 lines on the normal screen, but the alternate screen has none to replace.
  expect(host.querySelector('[data-load-note]')).toBeNull();
  expect(s.resets().slice(before)).toEqual([['screen', 'replay']]);
  alt = false;
});
