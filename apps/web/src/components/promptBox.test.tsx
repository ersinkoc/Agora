// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ChatLine, ChatSource } from '../net/chat';
import { keepPosition } from '../net/follow';
import { groupFlag } from '../net/transcript';
import { sendsOnEnter } from './composer';
import { PromptBox } from './PromptBox';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
// jsdom has no ResizeObserver: this one is fired by hand, as the browser would after a layout that changed an observed size.
const observers = new Set<() => void>();
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class {
  private fire: () => void;
  constructor(cb: () => void) { this.fire = () => cb(); }
  observe() { observers.add(this.fire); }
  unobserve() {}
  disconnect() { observers.delete(this.fire); }
};
const frames = () => new Promise<void>((r) => requestAnimationFrame(() => requestAnimationFrame(() => r())));
const resizeObserved = () => act(() => { for (const fire of observers) fire(); });

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: 'n/a', name: 'a', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle', preview: '', terminal: false, ...over });
const user = (id: number): ChatLine => ({ id, atMs: 0, role: 'user', kind: 'text', text: `request ${id}`, path: '' });
const chunk = (id: number): ChatLine => ({ id, atMs: 0, role: 'agent', kind: 'text', text: 'x', path: '' });

// jsdom has no layout: every drawn child of the log is 100 px tall, the log is 500 px tall unless a test resizes it, and it remembers its
// own scrollTop (clamped to its end, as a browser does). `room` is the log's height where something beside it decides that: every read then
// lays the log out first, as a browser's does, and the offset is cut to the way there is.
function layout(log: HTMLElement, room?: () => number) {
  let top = 0;
  let height = 500;
  let extra = 0; // content that grew in place (a fold opened)
  const scrollHeight = () => (log.firstElementChild?.children.length ?? log.children.length) * 100 + extra;
  Object.defineProperty(log, 'scrollHeight', { get: scrollHeight });
  const laid = () => { if (room) { height = room(); top = Math.max(0, Math.min(top, scrollHeight() - height)); } };
  Object.defineProperty(log, 'clientHeight', { get: () => { laid(); return height; } });
  Object.defineProperty(log, 'scrollTop', { get: () => { laid(); return top; }, set: (v: number) => { laid(); top = Math.max(0, Math.min(v, scrollHeight() - height)); } });
  return { resize: (h: number) => { height = h; }, grow: (px: number) => { extra += px; } };
}
const gap = (log: HTMLElement) => log.scrollHeight - log.scrollTop - log.clientHeight;
const scroll = (log: HTMLElement, top: number) => act(() => { log.scrollTop = top; log.dispatchEvent(new Event('scroll')); });

describe('older entries and streaming', () => {
  it('keeps the reader where they were after "Show earlier", and a streamed chunk does not jump them to the bottom', () => {
    let push: (l: ChatLine[]) => void = () => {};
    const source: ChatSource = { connect(on) { push = (l) => on(l, false); on(Array.from({ length: 400 }, (_, i) => user(i + 1)), true); return { close() {} }; } };
    act(() => root.render(<PromptBox agent={agent()} source={source} />));
    const log = host.querySelector<HTMLElement>('[role=log]') as HTMLElement;
    layout(log);
    // The reader scrolls to the top of what is drawn.
    act(() => { log.scrollTop = 0; log.dispatchEvent(new Event('scroll')); });
    const button = [...host.querySelectorAll('button')].find((b) => /Show earlier/.test(b.textContent ?? '')) as HTMLElement;
    expect(button).toBeTruthy();
    const heightBefore = log.scrollHeight;
    act(() => button.click());
    const added = log.scrollHeight - heightBefore;
    expect(added).toBeGreaterThan(0);
    // The line they were reading is still in view: the position moved down by exactly what was drawn above it.
    expect(log.scrollTop).toBe(added);
    const kept = log.scrollTop;
    act(() => push([chunk(1000)]));
    act(() => push([chunk(1001)]));
    expect(log.scrollTop).toBe(kept); // not at the bottom: a streamed chunk leaves them alone
    expect(host.textContent).toContain('Jump to latest, 2 new');
  });
  // t-16010: what was drawn on the way back through a long conversation goes again once the reader is back at its end, and nothing else does.
  it('draws only the newest page again after "Jump to latest", at the bottom, and "Show earlier" still finds the rest', () => {
    let push: (l: ChatLine[]) => void = () => {};
    const source: ChatSource = { connect(on) { push = (l) => on(l, false); on(Array.from({ length: 400 }, (_, i) => user(i + 1)), true); return { close() {} }; } };
    act(() => root.render(<PromptBox agent={agent()} source={source} />));
    const log = host.querySelector<HTMLElement>('[role=log]') as HTMLElement;
    layout(log);
    const press = (words: RegExp) => act(() => ([...host.querySelectorAll('button')].find((b) => words.test(b.textContent ?? '')) as HTMLElement).click());
    const drawn = () => log.querySelectorAll('[data-user-message]').length;
    const first = drawn();
    expect(first).toBe(120);
    press(/Show earlier/); press(/Show earlier/);
    expect(drawn()).toBe(360);
    // Reading on by hand to the end takes nothing away: only the button (or sending) goes back to one page.
    scroll(log, log.scrollHeight);
    expect(drawn()).toBe(360);
    scroll(log, 0);
    press(/Jump to latest/);
    expect(drawn()).toBe(first);
    expect(gap(log)).toBe(0);
    expect(host.textContent).not.toContain('Jump to latest');
    expect(host.textContent).toContain('request 400');
    act(() => push([chunk(1000)]));
    expect(gap(log)).toBe(0); // still following
    press(/Show earlier/); press(/Show earlier/); press(/Show earlier/);
    expect(host.textContent).toContain('request 1');
    expect(drawn()).toBe(400);
  });
  it('follows the tail while the reader is at the bottom', () => {
    let push: (l: ChatLine[]) => void = () => {};
    const source: ChatSource = { connect(on) { push = (l) => on(l, false); on(Array.from({ length: 20 }, (_, i) => user(i + 1)), true); return { close() {} }; } };
    act(() => root.render(<PromptBox agent={agent()} source={source} />));
    const log = host.querySelector<HTMLElement>('[role=log]') as HTMLElement;
    layout(log);
    act(() => push([chunk(100)]));
    expect(log.scrollHeight).toBeGreaterThan(log.clientHeight + 64);
    expect(gap(log)).toBe(0);
  });
  it('computes the compensation from the heights', () => expect(keepPosition(0, 1000, 13000)).toBe(12000));
});

// #1060: a window or pane resize scrolls the log (the browser moves or clamps its offset), and that is not the reader scrolling away.
describe('following through a resize', () => {
  const following = () => {
    let push: (l: ChatLine[]) => void = () => {};
    const source: ChatSource = { connect(on) { push = (l) => on(l, false); on(Array.from({ length: 20 }, (_, i) => user(i + 1)), true); return { close() {} }; } };
    act(() => root.render(<PromptBox agent={agent()} source={source} />));
    const log = host.querySelector<HTMLElement>('[role=log]') as HTMLElement;
    const size = layout(log);
    act(() => push([chunk(100)]));
    expect(gap(log)).toBe(0);
    return { log, size, push: (l: ChatLine[]) => push(l) };
  };
  const pill = () => /Jump to latest/.test(host.textContent ?? '');

  it('keeps following when the log is shrunk and the browser scrolls it off its bottom', () => {
    const { log, size } = following();
    size.resize(300);
    scroll(log, log.scrollHeight - 300 - 200); // the scroll the resize caused: 200 px off the bottom
    expect(pill()).toBe(false);
    expect(gap(log)).toBe(0); // pinned back to the newest entry
  });
  it('pins to the bottom when the log or its content changes size while following, with no scroll event', () => {
    const { log, size } = following();
    const top = log.scrollTop;
    size.resize(300); // shorter: the same offset is now 200 px off the bottom, and no scroll event comes
    expect(gap(log)).toBe(200);
    resizeObserved();
    expect(log.scrollTop).toBe(top + 200);
    expect(gap(log)).toBe(0);
    expect(pill()).toBe(false);
  });
  it('keeps following when a resize clamped the offset and the scroll event comes once the size is back', async () => {
    // A full-page capture resizes the window 900 -> 1 -> 900: the observer sees the log taller, its offset is clamped, and the scroll
    // event arrives after the size is back, about 66 px off the bottom with the same sizes as before.
    const { log, size } = following();
    size.resize(566);
    resizeObserved();
    const clamped = log.scrollHeight - 566; // the offset the taller log clamped to
    size.resize(500);
    scroll(log, clamped);
    expect(pill()).toBe(false);
    expect(gap(log)).toBe(0);
    // Once the frames after the resize have passed, a scroll up is the reader's again.
    await act(frames);
    scroll(log, log.scrollTop - 300);
    expect(pill()).toBe(true);
  });
  it('still stops following when the reader scrolls up, and a resize then leaves them where they are', () => {
    const { log, size } = following();
    scroll(log, log.scrollTop - 400);
    expect(pill()).toBe(true);
    const top = log.scrollTop;
    size.resize(300);
    resizeObserved();
    scroll(log, top); // the resize's own scroll event
    expect(log.scrollTop).toBe(top);
    expect(pill()).toBe(true);
    scroll(log, log.scrollTop - 100); // and the reader keeps reading upwards
    expect(pill()).toBe(true);
  });
  it('pins when the content grows in place while following, but not when the reader opened something in the log', () => {
    const { log, size } = following();
    size.grow(150);
    resizeObserved();
    expect(gap(log)).toBe(0); // content that grew on its own: still on the newest entry
    act(() => (log.firstElementChild as HTMLElement).dispatchEvent(new MouseEvent('click', { bubbles: true })));
    size.grow(150); // the fold the reader opened
    resizeObserved();
    expect(gap(log)).toBe(150); // what they opened stays under the pointer
    expect(pill()).toBe(true); // and the log has left the tail
  });
  // t-18152: the message box measures its text by going back to its rows for a moment. The log is taller in that moment, the browser cuts
  // its offset, and the box is as high as before when anyone looks: no observer fires, only a scroll event comes.
  const typing = (up: number, wrapped: number) => {
    const source: ChatSource = { connect(on) { on(Array.from({ length: 20 }, (_, i) => user(i + 1)), true); return { close() {} }; } };
    act(() => root.render(<PromptBox agent={agent()} source={source} send={async () => true} />));
    const log = host.querySelector<HTMLElement>('[role=log]') as HTMLElement;
    const box = host.querySelector('textarea') as HTMLTextAreaElement;
    // The box is 20 px at rest and `wrapped` px with its text, and the log has what the box leaves. A read of either lays both out.
    const boxHeight = () => (box.style.height ? parseFloat(box.style.height) : 20);
    layout(log, () => 520 - boxHeight());
    const read = () => { void log.scrollTop; return boxHeight(); };
    Object.defineProperty(box, 'clientHeight', { get: read });
    Object.defineProperty(box, 'scrollHeight', { get: () => Math.max(read(), wrapped) });
    const type = (words: string) => act(() => {
      (Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value') as PropertyDescriptor).set?.call(box, words);
      box.dispatchEvent(new Event('input', { bubbles: true }));
    });
    type('a request that wraps');
    expect(box.style.height).toBe(`${wrapped}px`);
    resizeObserved(); // the box did grow: the log is shorter now, and stays on its newest entry
    expect(gap(log)).toBe(0);
    if (up > 0) scroll(log, log.scrollTop - up);
    const top = log.scrollTop;
    type('a request that wraps, one key on');
    act(() => { log.dispatchEvent(new Event('scroll')); });
    expect(box.style.height).toBe(`${wrapped}px`);
    return { log, top };
  };
  it('stays at the newest entry while a request of several lines is typed', () => {
    const { log } = typing(0, 80); // three lines more than at rest: 60 px, which still counts as "at the end"
    expect(gap(log)).toBe(0);
    expect(pill()).toBe(false);
  });
  it('goes on following when the request is longer than what counts as "at the end"', () => {
    const { log } = typing(0, 140);
    expect(gap(log)).toBe(0);
    expect(pill()).toBe(false);
  });
  it('leaves a reader who scrolled up where they are while they type', () => {
    const { log, top } = typing(90, 140);
    expect(log.scrollTop).toBe(top);
    expect(gap(log)).toBe(90);
    expect(pill()).toBe(true);
  });
  it('lets the reader scroll away while entries stream in', () => {
    const { log, push } = following();
    act(() => push([chunk(101)]));
    scroll(log, log.scrollTop - 300);
    expect(pill()).toBe(true);
    act(() => push([chunk(102)]));
    expect(host.textContent).toContain('Jump to latest, 1 new');
  });
});

describe('the composer', () => {
  it.each([
    ['en', { terminal: true }, 'Sent to the terminal.'],
    ['tr', { terminal: true }, 'Terminale gönderildi.'],
    ['en', { terminal: false }, 'Sent.'],
    ['tr', { terminal: false }, 'Gönderildi.'],
    ['en', { terminal: undefined }, 'Sent.'],
    ['en', { terminal: true, surfaceUnknown: true }, 'Sent.'],
  ] as const)('reports a successful send in %s for %o', async (language, surface, expected) => {
    setLanguage(language);
    act(() => root.render(<PromptBox agent={agent(surface)} send={async () => true} />));
    const box = host.querySelector('textarea') as HTMLTextAreaElement;
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(box, 'hello');
      box.dispatchEvent(new Event('input', { bubbles: true }));
    });
    await act(async () => { host.querySelector<HTMLButtonElement>('button[type=submit]')!.click(); });
    expect(host.querySelector('[data-send-wait][role=status]')?.textContent).toBe(expected);
  });

  it('does not send on the Enter that confirms an input method candidate (Safari fires it after compositionend)', () => {
    expect(sendsOnEnter({ key: 'Enter', shiftKey: false, isComposing: false, keyCode: 13 }, 1000)).toBe(true);
    expect(sendsOnEnter({ key: 'Enter', shiftKey: true, keyCode: 13 }, 1000)).toBe(false);
    expect(sendsOnEnter({ key: 'Enter', shiftKey: false, isComposing: true, keyCode: 13 }, 1000)).toBe(false);
    expect(sendsOnEnter({ key: 'Enter', shiftKey: false, isComposing: false, keyCode: 229 }, 1000)).toBe(false);
    expect(sendsOnEnter({ key: 'Enter', shiftKey: false, isComposing: false, keyCode: 13 }, 10)).toBe(false); // just after compositionend
  });
  it('waits before announcing a slow send, keeps the draft and clears the notice on an answer or switch', async () => {
    vi.useFakeTimers();
    try {
      let finish: (ok: boolean) => void = () => {};
      const send = vi.fn(() => new Promise<boolean>((r) => { finish = r; }));
      act(() => root.render(<PromptBox agent={agent()} send={send} />));
      const box = host.querySelector('textarea') as HTMLTextAreaElement;
      const submit = host.querySelector('button[type=submit]') as HTMLButtonElement;
      const wait = () => host.querySelector('[data-send-wait]')?.textContent;
      const start = () => act(() => {
        Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(box, 'hello');
        box.dispatchEvent(new Event('input', { bubbles: true }));
      });
      start();
      act(() => submit.click());
      act(() => { vi.advanceTimersByTime(1499); });
      expect(wait()).toBeFalsy();
      act(() => { vi.advanceTimersByTime(1); });
      expect(wait()).toBe('Waiting for delivery confirmation…');
      expect(box.value).toBe('hello');
      expect(submit.disabled).toBe(true);
      await act(async () => { finish(true); });
      expect(wait()).toBe('Sent.');
      expect(box.value).toBe('');
      start();
      act(() => submit.click());
      act(() => { vi.advanceTimersByTime(1500); });
      expect(wait()).toBeTruthy();
      act(() => root.render(<PromptBox agent={agent({ id: 'other' })} send={send} />));
      expect(wait()).toBeFalsy();
      await act(async () => { finish(false); });
      expect(wait()).toBeFalsy();
      expect(send).toHaveBeenCalledTimes(2);
    } finally { vi.useRealTimers(); }
  });
  it('keeps text typed while a send is in flight, and is off with a reason once the agent has ended', async () => {
    let finish: (ok: boolean) => void = () => {};
    const send = vi.fn(() => new Promise<boolean>((r) => { finish = r; }));
    act(() => root.render(<PromptBox agent={agent()} send={send} />));
    const box = host.querySelector('textarea') as HTMLTextAreaElement;
    const type = (v: string) => act(() => { Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(box, v); box.dispatchEvent(new Event('input', { bubbles: true })); });
    type('first');
    await act(async () => { (host.querySelector('button[type=submit]') as HTMLElement).click(); });
    type('first and more');
    await act(async () => { finish(true); });
    expect(box.value).toBe('first and more');
    // t-11614: the draft stays readable once the agent ends, and nothing can send it.
    act(() => root.render(<PromptBox agent={agent({ closed: true })} send={send} />));
    expect((host.querySelector('textarea') as HTMLTextAreaElement).readOnly).toBe(true);
    expect(host.querySelector('button[type=submit]')).toBeNull();
    expect(host.textContent).toContain('This agent has ended');
  });
  it('keeps what is typed but sends nothing while the agent\'s machine is away, and sends once it is back (t-10673)', async () => {
    const send = vi.fn(async () => true);
    act(() => root.render(<PromptBox agent={agent({ machine: 'Build server' })} send={send} machineAway />));
    const box = host.querySelector('textarea') as HTMLTextAreaElement;
    act(() => { Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(box, 'hello'); box.dispatchEvent(new Event('input', { bubbles: true })); });
    expect(host.querySelector('[data-machine-away]')?.textContent).toContain('Waiting for \u2068Build server\u2069 to connect again');
    const submit = host.querySelector('button[type=submit]') as HTMLButtonElement;
    expect(submit.disabled).toBe(true);
    await act(async () => { box.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); });
    expect(send).not.toHaveBeenCalled();
    expect(box.disabled).toBe(false);
    act(() => root.render(<PromptBox agent={agent({ machine: 'Build server' })} send={send} />));
    expect(host.querySelector('[data-machine-away]')).toBeNull();
    expect(box.value).toBe('hello');
    await act(async () => { (host.querySelector('button[type=submit]') as HTMLElement).click(); });
    expect(send).toHaveBeenCalledTimes(1);
  });
  it('says the machine is away in its session row and leaves out the invitation above the waiting line (t-10753)', () => {
    const send = vi.fn(async () => true);
    // The invitation is the empty conversation's title (t-11614 F12).
    const intro = () => !!host.querySelector('[data-chat-empty]');
    act(() => root.render(<PromptBox agent={agent({ machine: 'Build server', state: 'idle' })} send={send} machineAway />));
    expect(host.querySelector('[data-state-pill]')?.textContent).toBe(t('agent-machine-away'));
    expect(intro()).toBe(false);
    act(() => root.render(<PromptBox agent={agent({ machine: 'Build server', state: 'idle' })} send={send} />));
    expect(host.querySelector('[data-state-pill]')?.textContent).toBe(t('state-idle'));
    expect(intro()).toBe(true);
  });
});

describe('a folded group never hides what needs you', () => {
  it('flags the newest group while the agent needs you or ended with an error, and opens it', () => {
    expect(groupFlag({ state: 'needs-you' }, true)).toBe('needs-you');
    expect(groupFlag({ state: 'needs-you' }, false)).toBeUndefined();
    expect(groupFlag({ state: 'working' }, true)).toBeUndefined();
    expect(groupFlag({ state: 'finished', closed: true, exitCode: 1 }, true)).toBe('failed');
    expect(groupFlag({ state: 'finished', closed: true, exitCode: 0 }, true)).toBeUndefined();
    const tool: ChatLine = { id: 1, atMs: 0, role: 'agent', kind: 'tool', text: '{"tool":"Bash","arguments":{"command":"ls"}}', path: '' };
    const source: ChatSource = { connect(on) { on([tool], true); return { close() {} }; } };
    act(() => root.render(<PromptBox agent={agent({ state: 'needs-you' })} source={source} />));
    const group = host.querySelector('details[data-steps]') as HTMLDetailsElement;
    expect(group.open).toBe(true);
    expect(group.dataset.flag).toBe('needs-you');
    expect(group.textContent).toContain('Waiting for you');
  });
});

// t-16175: a pane too low for the empty page shows its top, and the first line begins the following whatever the reader did before it.
describe('an empty conversation in a low pane', () => {
  it('stands at its top, scrolls as the reader likes, and follows from the first line', () => {
    let push: (l: ChatLine[], replace?: boolean) => void = () => {};
    const source: ChatSource = { connect(on) { push = (l, replace = false) => on(l, replace); on([], true); return { close() {} }; } };
    act(() => root.render(<PromptBox agent={agent()} source={source} send={async () => true} />));
    const log = host.querySelector<HTMLElement>('[role=log]') as HTMLElement;
    let top = 0;
    let height = 400;
    Object.defineProperty(log, 'scrollHeight', { get: () => height });
    Object.defineProperty(log, 'clientHeight', { get: () => 150 });
    Object.defineProperty(log, 'scrollTop', { get: () => top, set: (v: number) => { top = v; } });
    const scrollTo = (v: number) => act(() => { top = v; log.dispatchEvent(new Event('scroll')); });
    act(() => push([], true));
    expect(top).toBe(0);
    scrollTo(250);
    scrollTo(60);
    expect(top).toBe(60); // the reader's place among the starts stays theirs
    height = 500;
    act(() => push([user(1)], false));
    expect(top).toBe(500);
    height = 700;
    act(() => push([user(2)], false));
    expect(top).toBe(700);
    expect(host.textContent).not.toContain('new)');
  });
});

// t-16001: a file changed in two turns: each turn's line goes to that turn's own change, the conversation's line to the last one.
describe('the changed files of a turn', () => {
  it('are drawn while the turn runs, with the way to the review', () => {
    const source: ChatSource = { connect(on) { on([user(1), { id: 2, atMs: 1, role: 'agent', kind: 'diff', text: '@@ -1 +1 @@\n-a\n+b\n', path: 'src/a.ts' }], true); return { close() {} }; } };
    act(() => root.render(<PromptBox agent={agent({ state: 'working' })} source={source} send={async () => true} onReview={() => {}} />));
    expect(host.querySelectorAll('[data-turn] [data-files-changed]')).toHaveLength(1);
    expect(host.querySelector('[data-files-changed]')?.textContent).toContain('Review changes');
  });

  it('go to the change made in that turn, not to a later turn\'s', () => {
    const diff = (id: number): ChatLine => ({ id, atMs: 1, role: 'agent', kind: 'diff', text: `@@ -1,1 +1,1 @@\n-a${id}\n+b${id}\n`, path: 'src/a.ts' });
    const source: ChatSource = { connect(on) { on([user(1), diff(2), diff(3), user(4), diff(5), user(6)], true); return { close() {} }; } };
    const went: string[] = [];
    const was = Element.prototype.scrollIntoView;
    Element.prototype.scrollIntoView = function (this: Element) { if (this instanceof HTMLElement && this.dataset.diffPath) went.push(/b\d/.exec(this.textContent ?? '')?.[0] ?? ''); };
    try {
      act(() => root.render(<PromptBox agent={agent({ state: 'idle' })} source={source} send={async () => true} />));
      const files = [...host.querySelectorAll<HTMLButtonElement>('[data-files-changed] li button')];
      expect(files).toHaveLength(3);
      for (const f of files) act(() => f.click());
      expect(went).toEqual(['b3', 'b5', 'b5']);
    } finally { Element.prototype.scrollIntoView = was; }
  });
});

// mac/agent-40 (t-937): the mark where a resumed conversation goes on is a divider, not "Something went wrong"; a real failure still is.
describe('notices', () => {
  it('draws the resumed mark as a divider and a failed turn as an error', () => {
    const notice = (id: number, code: string, params: Record<string, string> = {}): ChatLine =>
      ({ id, atMs: 0, role: 'agent', kind: 'notice', text: '', path: '', code, params });
    const source: ChatSource = { connect(on) { on([user(1), notice(2, 'agent.resumed'), notice(3, 'adapter.turn_failed', { rpc_code: '-32603', stderr_tail: '' })], true); return { close() {} }; } };
    act(() => root.render(<PromptBox agent={agent()} source={source} />));
    const notes = [...host.querySelectorAll<HTMLElement>('[role=note]')];
    const mark = notes.find((n) => n.textContent?.includes('goes on here'));
    const failed = notes.find((n) => n.textContent?.includes('turn failed'));
    expect(mark?.dataset.notice).toBe('mark');
    expect(mark?.textContent).not.toContain('Something went wrong');
    expect(mark?.querySelector('.text-danger')).toBeNull();
    expect(failed?.dataset.notice).toBeUndefined();
    expect(failed?.textContent).toContain('Something went wrong');
  });
});
