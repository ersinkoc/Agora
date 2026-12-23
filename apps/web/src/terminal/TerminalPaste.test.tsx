// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { closeContextMenu, openContextMenuNow } from '../layout/ContextMenu';
import { pasteRefused } from '../net/pasteRefused';
import { ATTENTION_DWELL_MS } from '../net/attention';
import type { PasteConfirm as PasteRequest } from './paste';
import type { TerminalRenderer } from './renderer';
import type { TerminalSession, TerminalSource } from './source';
import { TypingHold } from './typingHold';
import { TerminalView } from './TerminalView';

type QuestionProps = { lines: number; onPaste: () => void; onCancel: () => void; onClose?: () => void };
interface TestRenderer extends TerminalRenderer {
  request(text: string): ReturnType<typeof vi.fn<(paste: boolean) => void>>;
}
type MenuCb = (x: number, y: number, selected: boolean, opener: HTMLElement | undefined) => void;
const fake = vi.hoisted(() => ({ renderers: [] as TestRenderer[], questions: [] as QuestionProps[] }));

// The fake deliberately leaves decisions live after disposal. These tests exercise the View's identity checks, independently of
// PasteGate's own one-shot/disposal checks, and observe exactly which source its input callback reaches.
vi.mock('./renderer', () => ({ XtermRenderer: class {
  private input: ((data: string, binary?: boolean) => void) | undefined;
  private confirm: PasteRequest | undefined;
  menu: MenuCb | undefined;
  constructor() { fake.renderers.push(this as unknown as TestRenderer); }
  request(text: string) {
    const decide = vi.fn((paste: boolean) => { if (paste) this.input?.(text); });
    this.confirm?.(text, decide);
    return decide;
  }
  paste = vi.fn((text: string) => { this.request(text); });
  onPasteConfirm(cb: PasteRequest) { this.confirm = cb; }
  onInput(cb: (data: string, binary?: boolean) => void) { this.input = cb; }
  mount() {} write() {} reset() {} resize() {}
  historyLines() { return 0; }
  historyTail() { return []; }
  rebuild() {}
  measure() { return { cols: 80, rows: 24 }; }
  setPrefs() {} setFontSize() {} onScrollState() {} onClipboardOffer() {} onLinkHover() {} onFindRequest() {} onMenuRequest(cb: MenuCb) { this.menu = cb; } selectAll() {} onBell() {}
  applicationCursor() { return false; }
  focus = vi.fn();
  dispose = vi.fn();
  scrollToBottom() {} copySelection() { return false; } find() { return false; } clearFind() {}
} }));

// Render the real dialog (including its dwell), while retaining an old View callback as a delayed event could do.
vi.mock('./PasteConfirm', async (original) => {
  const { PasteConfirm } = await original<typeof import('./PasteConfirm')>();
  const { createElement } = await import('react');
  return { PasteConfirm: (props: QuestionProps) => { fake.questions.push(props); return createElement(PasteConfirm, props); } };
});

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLDivElement;
let root: Root;
let touch = false;
let clipboardBefore: PropertyDescriptor | undefined;
const touchListeners = new Set<() => void>();

beforeEach(() => {
  setLanguage('en');
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('visible');
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  vi.stubGlobal('matchMedia', (media: string) => ({
    media,
    get matches() { return media === '(pointer: coarse)' && touch; },
    addEventListener(_type: string, callback: () => void) { if (media === '(pointer: coarse)') touchListeners.add(callback); },
    removeEventListener(_type: string, callback: () => void) { touchListeners.delete(callback); },
  }));
  touch = false;
  clipboardBefore = Object.getOwnPropertyDescriptor(navigator, 'clipboard');
  fake.renderers.length = 0;
  fake.questions.length = 0;
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  if (clipboardBefore) Object.defineProperty(navigator, 'clipboard', clipboardBefore);
  else Reflect.deleteProperty(navigator, 'clipboard');
  touchListeners.clear();
  vi.restoreAllMocks(); vi.unstubAllGlobals(); vi.useRealTimers();
});

function source() {
  const sent = vi.fn<(bytes: Uint8Array, opts?: { automatic?: boolean }) => void>();
  const close = vi.fn();
  const session: TerminalSession = { sendInput: sent, resize() {}, close };
  const terminal: TerminalSource = { connect: vi.fn(() => session) };
  return { terminal, sent, close, text: () => sent.mock.calls.map(([bytes]) => new TextDecoder().decode(bytes)) };
}
const show = (source: TerminalSource) => act(() => root.render(<TerminalView source={source} label="Test terminal" />));
const renderer = () => fake.renderers.at(-1)!;
const question = () => fake.questions.at(-1)!;
const dialog = () => document.querySelector<HTMLElement>('[data-terminal-paste-confirm]');
const accept = () => document.querySelector<HTMLButtonElement>('[data-terminal-paste-accept]')!;
const cancel = () => document.querySelector<HTMLButtonElement>('[data-terminal-paste-cancel]')!;
const dwell = (ms = ATTENTION_DWELL_MS) => act(() => vi.advanceTimersByTime(ms));
const ask = (r: TestRenderer, text = 'one\ntwo') => {
  let answer!: ReturnType<TestRenderer['request']>;
  act(() => { answer = r.request(text); });
  return answer;
};
const setTouch = (next: boolean) => act(() => { touch = next; touchListeners.forEach((notify) => notify()); });

describe('terminal paste source and renderer lifetimes', () => {
  for (const change of ['source replacement', 'touch remount'] as const) {
    it(`cancels the pending decision on ${change}; an old question cannot approve the replacement's paste`, () => {
      const first = source(); const second = change === 'source replacement' ? source() : first;
      show(first.terminal);
      const old = renderer();
      const oldAnswer = ask(old);
      const oldQuestion = question();
      expect(dialog()).not.toBeNull();
      expect(first.sent).not.toHaveBeenCalled();
      if (change === 'source replacement') show(second.terminal); else setTouch(true);
      expect(oldAnswer.mock.calls).toEqual([[false]]);
      expect(old.dispose).toHaveBeenCalledTimes(1);
      expect(first.close).toHaveBeenCalledTimes(1);
      expect(dialog()).toBeNull();
      const current = renderer();
      expect(current).not.toBe(old);
      const newAnswer = ask(current, 'new\npaste');
      act(() => oldQuestion.onPaste());
      expect(newAnswer).not.toHaveBeenCalled();
      expect(first.sent).not.toHaveBeenCalled();
      expect(second.sent).not.toHaveBeenCalled();
      // Even a late request from the old renderer is refused and cannot replace the visible question.
      const late = ask(old, 'late\nrequest');
      expect(late.mock.calls).toEqual([[false]]);
      expect(newAnswer).not.toHaveBeenCalled();
      dwell(); act(() => accept().click());
      expect(newAnswer.mock.calls).toEqual([[true]]);
      expect(second.text()).toEqual(['new\npaste']);
      expect(oldAnswer.mock.calls).toEqual([[false]]);
    });
  }

  it('cancels the pending decision when the view unmounts and ignores its stale UI callback', () => {
    const first = source();
    show(first.terminal);
    const old = renderer(); const answer = ask(old); const oldQuestion = question();
    act(() => root.render(null));
    expect(answer.mock.calls).toEqual([[false]]);
    expect(dialog()).toBeNull();
    act(() => oldQuestion.onPaste());
    expect(answer.mock.calls).toEqual([[false]]);
    expect(first.sent).not.toHaveBeenCalled();
  });

  it('closing a dismissed question returns focus to its own renderer', () => {
    const first = source(); show(first.terminal);
    const r = renderer(); ask(r); const shown = question();
    act(() => shown.onCancel());
    vi.mocked(r.focus).mockClear();
    act(() => shown.onClose?.());
    expect(r.focus).toHaveBeenCalledTimes(1);
  });

  it('an old close callback neither focuses a replacement renderer nor steals focus from a new question', () => {
    const first = source(); const second = source(); show(first.terminal);
    const old = renderer(); ask(old); const oldQuestion = question();
    show(second.terminal);
    const current = renderer();
    vi.mocked(old.focus).mockClear(); vi.mocked(current.focus).mockClear();
    act(() => oldQuestion.onClose?.());
    expect(old.focus).not.toHaveBeenCalled(); expect(current.focus).not.toHaveBeenCalled();
    ask(current); const previous = question();
    act(() => previous.onCancel());
    ask(current, 'another\npaste');
    vi.mocked(current.focus).mockClear();
    act(() => previous.onClose?.());
    expect(current.focus).not.toHaveBeenCalled();
    expect(dialog()).not.toBeNull();
  });

  it('a new question with the same line count starts a fresh dwell and cannot be answered through the previous question', () => {
    const first = source();
    show(first.terminal);
    const r = renderer(); const oldAnswer = ask(r, 'first\n'); const oldQuestion = question();
    expect(accept().disabled).toBe(true);
    dwell(); expect(accept().disabled).toBe(false);
    act(() => cancel().click());
    expect(oldAnswer.mock.calls).toEqual([[false]]);
    const nextAnswer = ask(r, 'second\n');
    expect(question().lines).toBe(oldQuestion.lines);
    expect(accept().disabled).toBe(true);
    act(() => oldQuestion.onPaste());
    expect(nextAnswer).not.toHaveBeenCalled();
    dwell(ATTENTION_DWELL_MS - 1); expect(accept().disabled).toBe(true);
    dwell(1); expect(accept().disabled).toBe(false);
    act(() => accept().click());
    expect(nextAnswer.mock.calls).toEqual([[true]]);
    expect(first.text()).toEqual(['second\n']);
  });
});

it('touch Esc drops held typing without joining it, and leaves an answer in progress alone', () => {
  setTouch(true);
  const sent: number[] = [];
  const hold = new TypingHold((bytes, answer) => { sent.push(bytes[0]!); answer(bytes[0] === 97); });
  show({ connect: () => ({
    sendInput: (bytes) => hold.type(bytes), resize() {}, close() {},
    typing: {
      node: 'desk', ask: { scope: 'agent:a', commands: ['terminal.input'], kind: 'typing' },
      state: () => hold.state(), subscribe: (f) => hold.subscribe(f), drop: () => hold.drop(),
      answer: (on) => hold.answer(on), release: () => hold.release(), retry: () => hold.retry(),
    },
  }) });
  const esc = [...host.querySelectorAll<HTMLButtonElement>('.key-bar button')].find((b) => b.textContent === 'Esc')!;
  act(() => esc.click());
  expect(sent).toEqual([27]);
  act(() => hold.type(Uint8Array.of(97)));
  expect(hold.state().held).toBe(1);
  act(() => esc.click());
  expect(hold.state().held).toBe(0);
  act(() => { hold.type(Uint8Array.of(97)); hold.answer(true); });
  act(() => esc.click());
  expect(hold.state()).toMatchObject({ held: 1, answering: true });
  expect(sent).toEqual([27, 97, 97]);
});

describe('KeyBar asynchronous clipboard reads', () => {
  function clipboard() {
    let resolve!: (text: string) => void;
    const readText = vi.fn(() => new Promise<string>((done) => { resolve = done; }));
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { readText } });
    return { readText, resolve: async (text: string) => act(async () => { resolve(text); await Promise.resolve(); }) };
  }
  const pressPaste = () => {
    const button = [...host.querySelectorAll<HTMLButtonElement>('[role=toolbar] button')].find((b) => b.textContent === 'Paste');
    expect(button).toBeDefined();
    act(() => button!.click());
  };

  for (const change of ['source replacement', 'touch remount'] as const) {
    it(`drops a clipboard read that resolves after ${change}`, async () => {
      const clip = clipboard();
      setTouch(true);
      const first = source(); const second = change === 'source replacement' ? source() : first;
      show(first.terminal);
      const old = renderer();
      pressPaste(); expect(clip.readText).toHaveBeenCalledTimes(1);
      if (change === 'source replacement') show(second.terminal); else setTouch(false);
      const current = renderer();
      await clip.resolve('old\nclipboard');
      expect(old.paste).not.toHaveBeenCalled();
      expect(current.paste).not.toHaveBeenCalled();
      expect(dialog()).toBeNull();
      expect(first.sent).not.toHaveBeenCalled(); expect(second.sent).not.toHaveBeenCalled();
    });
  }

  it('an unchanged terminal asks about the read text and sends it only after confirmation', async () => {
    const clip = clipboard();
    setTouch(true);
    const first = source(); show(first.terminal);
    const r = renderer(); pressPaste();
    await clip.resolve('one\ntwo');
    expect(r.paste).toHaveBeenCalledWith('one\ntwo');
    expect(dialog()).not.toBeNull(); expect(first.sent).not.toHaveBeenCalled();
    dwell(); act(() => accept().click());
    expect(first.text()).toEqual(['one\ntwo']);
  });

  for (const from of ['menu', 'key bar'] as const) {
    it(`a refused read from the ${from} is said, and the terminal keeps the keyboard (t-13191)`, async () => {
      const readText = vi.fn(async () => { throw new DOMException('', 'NotAllowedError'); });
      Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { readText } });
      setTouch(from === 'key bar');
      const first = source(); show(first.terminal);
      const r = renderer();
      vi.mocked(r.focus).mockClear();
      if (from === 'menu') {
        act(() => (r as unknown as { menu: MenuCb }).menu(1, 1, false, undefined));
        await act(async () => { openContextMenuNow()?.items.find((x) => x.label === 'Paste')?.run?.(); });
        act(() => closeContextMenu());
      } else { pressPaste(); await act(async () => {}); }
      expect(readText).toHaveBeenCalledTimes(1);
      expect(pasteRefused.get()).toEqual({ into: from === 'menu' ? 'terminal' : 'touch' });
      expect(r.focus).toHaveBeenCalled();
      expect(first.sent).not.toHaveBeenCalled();
      pasteRefused.close();
    });
  }
});
