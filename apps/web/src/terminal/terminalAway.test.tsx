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
const rebuilds: [string, string][] = [];
let own = 1000;
let tail: string[] = ['older'];
let renderers = 0;
vi.mock('./renderer', () => ({ XtermRenderer: class {
  onPasteConfirm() {} onInput() {}
  constructor() { renderers++; }
  mount() {} write() {} resize() {}
  reset(screen: Uint8Array, history?: Uint8Array) { resets.push([new TextDecoder().decode(screen), history && new TextDecoder().decode(history)]); }
  rebuild(screen: Uint8Array, history: Uint8Array) { rebuilds.push([new TextDecoder().decode(screen), new TextDecoder().decode(history)]); }
  historyLines() { return own; }
  historyTail() { return tail; }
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
  own = 1000;
  tail = ['older'];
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
  const asked: (number | undefined)[] = [];
  const terminal: TerminalSource = { connect: (fn, options) => { push = fn; asked.push(options?.historyLines); return session; } };
  const snapshot = () => act(() => { push?.({ type: 'snapshot', bytes: new TextEncoder().encode('screen') }); vi.advanceTimersByTime(5000); });
  // A reconnect whose replay the node gave back, `lines` of them.
  const reconnect = ({ bytes, lines }: { bytes: Uint8Array; lines: number }) => act(() => {
    given = { lines, capped: false };
    push?.({ type: 'snapshot', bytes: new TextEncoder().encode('screen'), history: bytes, reconnected: true });
    vi.advanceTimersByTime(5000);
  });
  return { terminal, snapshot, reconnect, resets: () => resets, asked };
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

it('says after 5 s when a terminal gets no first picture, and clears it when the screen arrives (t-19445)', () => {
  const s = source();
  act(() => root.render(<TerminalView source={s.terminal} label="Terminal" places={{ machine: 'desk' }} />));
  act(() => { vi.advanceTimersByTime(4999); });
  expect(said()).toBeNull();
  act(() => { vi.advanceTimersByTime(1); });
  expect(said()).toBe(t('last-reply-timeout'));
  s.snapshot();
  expect(said()).toBeNull();
});

it('shows no sentence when the first picture arrives at 4 s (t-19445)', () => {
  const s = source();
  act(() => root.render(<TerminalView source={s.terminal} label="Terminal" places={{ machine: 'desk' }} />));
  act(() => { vi.advanceTimersByTime(4000); });
  expect(said()).toBeNull();
  s.snapshot();
  expect(said()).toBeNull();
});

it('shows no sentence when no machine name is given (t-19445)', () => {
  const s = source();
  act(() => root.render(<TerminalView source={s.terminal} label="Terminal" />));
  act(() => { vi.advanceTimersByTime(5000); });
  expect(said()).toBeNull();
});

it('restarts the 5 s wait when away clears before anything is drawn (t-19445)', () => {
  const s = source();
  act(() => root.render(<TerminalView source={s.terminal} label="Terminal" places={{ machine: 'desk' }} away="desk" />));
  act(() => { vi.advanceTimersByTime(10_000); });
  expect(said()).toBe(t('terminal-past-away', { name: '\u2068desk\u2069' }));
  act(() => root.render(<TerminalView source={s.terminal} label="Terminal" places={{ machine: 'desk' }} />));
  expect(said()).toBeNull();
  act(() => { vi.advanceTimersByTime(4999); });
  expect(said()).toBeNull();
  act(() => { vi.advanceTimersByTime(1); });
  expect(said()).toBe(t('last-reply-timeout'));
  s.snapshot();
  expect(said()).toBeNull();
});

it('restarts the 5 s wait when a new source connects just before the time (t-19445)', () => {
  const first = source();
  const second = source();
  act(() => root.render(<TerminalView source={first.terminal} label="Terminal" places={{ machine: 'desk' }} />));
  act(() => { vi.advanceTimersByTime(4999); });
  expect(said()).toBeNull();
  act(() => root.render(<TerminalView source={second.terminal} label="Terminal" places={{ machine: 'desk' }} />));
  act(() => { vi.advanceTimersByTime(4999); });
  expect(said()).toBeNull();
  act(() => { vi.advanceTimersByTime(1); });
  expect(said()).toBe(t('last-reply-timeout'));
});

it('offers a reconnect\'s replay when it would replace the pane\'s own lines, and reloads the pane only on the click (ADR-0100 Amendment B)', () => {
  const s = source();
  act(() => root.render(<TerminalView source={s.terminal} label="Terminal" />));
  s.snapshot();
  const before = s.resets().length;
  const made = renderers;
  // The pane holds 1000 lines; the node can give back 50: the pane keeps its lines and shows the reconnect, and offers the replay.
  s.reconnect({ bytes: new TextEncoder().encode('replay'), lines: 50 });
  const note = () => host.querySelector('[data-load-note]');
  expect(note()?.querySelector('span')?.textContent).toBe(t('terminal-load-missed', { given: 50, own: 1000 }));
  expect(rebuilds).toEqual([]);
  const painted = s.resets().slice(before);
  expect(painted).toHaveLength(1);
  expect(painted[0]?.[0]).toBe('screen');
  // The replay is not written over the pane's lines (the note already says "Reconnected").
  expect(painted[0]?.[1]).not.toBe('replay');
  // The click draws the pane anew, as a first open: a new terminal that asks for the window's own history.
  act(() => host.querySelector<HTMLButtonElement>('[data-load-missed]')?.click());
  expect(renderers).toBe(made + 1);
  expect(s.asked).toHaveLength(2);
  expect(note()).toBeNull();
});

it('rebuilds the pane from a reconnect\'s replay that holds at least its own lines, replacing them (ADR-0100 Amendment B)', () => {
  rebuilds.length = 0;
  const s = source();
  act(() => root.render(<TerminalView source={s.terminal} label="Terminal" />));
  s.snapshot();
  own = 40;
  s.reconnect({ bytes: new TextEncoder().encode('replay'), lines: 40 });
  expect(host.querySelector('[data-load-note]')).toBeNull();
  // A rebuild, not a write on top of the scrollback the pane already holds (t-8862 fix).
  expect(rebuilds).toEqual([['screen', 'replay']]);
});

it('offers nothing when the replay ends as the pane\'s scrollback does: nothing was missed (t-8862 fix)', () => {
  rebuilds.length = 0;
  const s = source();
  act(() => root.render(<TerminalView source={s.terminal} label="Terminal" />));
  s.snapshot();
  // The pane holds 1000 lines and the node 50, but the replay's last line is the pane's: nothing scrolled while it was away.
  tail = ['replay'];
  const before = s.resets().length;
  s.reconnect({ bytes: new TextEncoder().encode('\x1b[1mreplay\x1b[0m\r\n'), lines: 50 });
  expect(host.querySelector('[data-load-note]')).toBeNull();
  expect(rebuilds).toEqual([]);
  expect(s.resets().slice(before).map(([screen]) => screen)).toEqual(['screen']);
});
