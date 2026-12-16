// @vitest-environment jsdom
// t-6188: the Clipboard tab: the copies made in this window, a click pasting into the terminal used last, the other targets in the
// row's menu, a masked secret, and the history switch. Step 4: the shared clipboard's line, the send switch, and the other devices' items.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { registerClipboardTarget } from '../net/clipboardTarget';
import { copyHistory } from '../net/copyHistory';
import type { SharedEntry, SharedState } from '../net/sharedClipboard';
import { ClipboardPanel, type SharedView } from './ClipboardPanel';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
const unregister: (() => void)[] = [];

function terminal(label: string, paste = vi.fn((_text: string, _refused: () => void) => true)) {
  const element = document.createElement('div');
  const field = document.createElement('textarea');
  element.append(field);
  document.body.append(element);
  element.getClientRects = () => [{}] as unknown as DOMRectList;
  unregister.push(registerClipboardTarget(element, paste, { label, machine: 'laptop', kind: 'terminal' }));
  return { field, paste };
}
const draw = () => act(() => root.render(<ClipboardPanel now={60_000} />));
const button = (name: RegExp) => [...host.querySelectorAll('button')].find((b) => name.test(b.textContent ?? '') || name.test(b.getAttribute('aria-label') ?? ''));

beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  for (const off of unregister.splice(0)) off();
  copyHistory.setKeep(true);
  copyHistory.clear();
  document.body.replaceChildren();
});

describe('the Clipboard tab', () => {
  it('says what it is for while nothing was copied', () => {
    draw();
    expect(host.textContent).toContain('Nothing copied yet');
    expect(host.querySelector('[role=switch]')?.getAttribute('aria-checked')).toBe('true');
  });

  it('lists copies newest first with where they came from, and pastes one into the terminal used last', async () => {
    const amber = terminal('claude · amber');
    const teal = terminal('codex · teal');
    copyHistory.record('first line\nsecond\nthird', { source: 'codex · teal', machine: 'server' });
    copyHistory.record('npm test');
    amber.field.focus();
    draw();
    const rows = [...host.querySelectorAll('[data-clipboard-item]')];
    expect(rows.map((row) => row.querySelector('.clipboard-row__text')?.textContent)).toEqual(['npm test', 'first line\nsecond\nthird']);
    expect(rows[1]?.textContent).toContain('server · codex · teal');
    expect(rows[1]?.textContent).toContain('3 lines');
    expect(rows[0]?.textContent).toContain('This window');
    const paste = rows[0]?.querySelector<HTMLButtonElement>('[data-clipboard-paste]');
    expect(paste?.textContent).toBe('Paste into claude · amber');
    await act(async () => { paste?.click(); });
    expect(amber.paste).toHaveBeenCalledWith('npm test', expect.any(Function));
    expect(teal.paste).not.toHaveBeenCalled();
    expect(host.textContent).toContain('Pasted into claude · amber.');
  });

  it('says so when no terminal was used yet and more than one is open', () => {
    terminal('claude · amber');
    terminal('codex · teal');
    copyHistory.record('ls');
    draw();
    const paste = host.querySelector<HTMLButtonElement>('[data-clipboard-paste]');
    expect(paste?.disabled).toBe(true);
    expect(paste?.textContent).toBe('Click into a terminal first');
  });

  it('says when the terminal refused the paste', async () => {
    const amber = terminal('claude · amber', vi.fn((_text: string, refused: () => void) => { refused(); return true; }));
    copyHistory.record('rm -rf build');
    amber.field.focus();
    draw();
    await act(async () => { host.querySelector<HTMLButtonElement>('[data-clipboard-paste]')?.click(); });
    expect(host.textContent).toContain('claude · amber did not take the paste.');
  });

  it('masks a copy that looks like a secret until it is hovered or focused', () => {
    copyHistory.record('API_KEY=sk-proj-abcdefghijklmnopqrstuvwxyz012345');
    draw();
    const text = host.querySelector<HTMLElement>('.clipboard-row__text')!;
    expect(text.textContent).not.toContain('sk-proj');
    expect(text.getAttribute('aria-label')).toBe('Hidden text that looks like a secret. Hover or focus to show it.');
    act(() => text.focus());
    expect(text.textContent).toContain('sk-proj');
  });

  it('empties with Clear, and turning history off empties it and keeps it empty', () => {
    copyHistory.record('one');
    draw();
    act(() => button(/^Clear$/)?.click());
    expect(copyHistory.state().items).toEqual([]);
    copyHistory.record('two');
    draw();
    act(() => host.querySelector<HTMLButtonElement>('[role=switch]')?.click());
    expect(copyHistory.state()).toEqual({ items: [], keep: false });
    expect(host.textContent).toContain('History is off');
  });
});

// A shared clipboard fixed by the test: its state, and what the tab asked of it.
function fakeShared(state: Partial<SharedState>, bodies: Record<string, string> = {}) {
  let current: SharedState = { status: 'ready', entries: [], send: true, sent: new Set(), ...state };
  const listeners = new Set<() => void>();
  const calls: string[] = [];
  const view: SharedView = {
    subscribe: (l) => { listeners.add(l); return () => { listeners.delete(l); }; },
    state: () => current,
    refresh: async () => { calls.push('refresh'); },
    share: async (text) => { calls.push(`share:${text}`); current = { ...current, sent: new Set([...current.sent, text]) }; for (const l of listeners) l(); return 'sent'; },
    setSend: (send) => { calls.push(`send:${send}`); current = { ...current, send }; for (const l of listeners) l(); },
    take: async (entry) => { calls.push(`take:${entry.id}`); return bodies[entry.id]; },
    hide: (id) => { calls.push(`hide:${id}`); },
    expire: () => {},
    open: () => { calls.push('open'); },
  };
  return { view, calls };
}
const entry = (id: string, preview: string, source?: SharedEntry['source']): SharedEntry => ({ id, at: 30_000, expires: 900_000, preview, ...(source ? { source } : {}) });

describe('the Clipboard tab with the shared clipboard', () => {
  it('asks this device to set up the shared clipboard, and opens it', async () => {
    const { view, calls } = fakeShared({ status: 'setup' });
    await act(async () => root.render(<ClipboardPanel now={60_000} shared={view} />));
    const line = host.querySelector('[data-clipboard-shared-line=setup]');
    expect(line?.textContent).toContain('Copies made here stay in this window.');
    act(() => button(/^Set up$/)?.click());
    expect(calls).toContain('open');
    expect(calls).toContain('refresh');
  });

  it('shows the send switch on by default once ready, and turns it off', async () => {
    const { view, calls } = fakeShared({ status: 'ready' });
    await act(async () => root.render(<ClipboardPanel now={60_000} shared={view} />));
    const send = host.querySelector('[data-clipboard-send] [role=switch]');
    expect(send?.getAttribute('aria-checked')).toBe('true');
    expect(host.textContent).toContain('Send my copies to my other devices');
    act(() => (send as HTMLButtonElement).click());
    expect(calls).toContain('send:false');
  });

  it('offers Send for a secret-looking copy, and marks it sent', async () => {
    const { view, calls } = fakeShared({ status: 'ready' });
    copyHistory.record('password: hunter2hunter2');
    await act(async () => root.render(<ClipboardPanel now={60_000} shared={view} />));
    act(() => host.querySelector<HTMLButtonElement>('[aria-label="More for this copy"]')?.click());
    const send = [...document.querySelectorAll<HTMLElement>('[role=menu] [role^=menuitem]')].find((x) => x.textContent?.includes('Send to my other devices'));
    expect(send).toBeDefined();
    await act(async () => { send?.click(); });
    expect(calls).toContain('share:password: hunter2hunter2');
    expect(host.querySelector('[data-clipboard-sent]')?.textContent).toBe('Sent');
  });

  it("lists the other devices' items and pastes one by taking its whole text", async () => {
    const amber = terminal('claude · amber');
    amber.field.focus();
    const { view, calls } = fakeShared({ status: 'ready', entries: [entry('ab12', 'docker compose up', { machine: 'build', agent: 'codex · teal' })] }, { ab12: 'docker compose up -d --build' });
    await act(async () => root.render(<ClipboardPanel now={60_000} shared={view} />));
    const section = host.querySelector('[data-clipboard-shared]');
    expect(section?.textContent).toContain('From your other devices');
    expect(section?.textContent).toContain('build · codex · teal');
    await act(async () => { section?.querySelector<HTMLButtonElement>('[data-clipboard-paste]')?.click(); });
    expect(calls).toContain('take:ab12');
    expect(amber.paste).toHaveBeenCalledWith('docker compose up -d --build', expect.any(Function));
  });

  it('says so when an item of the other devices is gone', async () => {
    const amber = terminal('claude · amber');
    amber.field.focus();
    const { view } = fakeShared({ status: 'ready', entries: [entry('cd34', 'old')] });
    await act(async () => root.render(<ClipboardPanel now={60_000} shared={view} />));
    expect(host.textContent).toContain('Another device');
    await act(async () => { host.querySelector<HTMLButtonElement>('[data-clipboard-shared] [data-clipboard-paste]')?.click(); });
    expect(amber.paste).not.toHaveBeenCalled();
    expect(host.textContent).toContain('It is no longer there: it expired or was cleared.');
  });

  it('ignores duplicate paste clicks while taking an item is still in flight', async () => {
    const amber = terminal('claude · amber');
    amber.field.focus();
    const resolvers: ((v: string | undefined) => void)[] = [];
    const takeCalls: string[] = [];
    const state: SharedState = { status: 'ready', entries: [entry('ab12', 'echo hi')], send: true, sent: new Set() };
    const view: SharedView = {
      subscribe: () => () => {},
      state: () => state,
      refresh: async () => {},
      share: async () => 'sent',
      setSend: () => {},
      take: (e) => {
        takeCalls.push(e.id);
        return new Promise((r) => { resolvers.push(r); });
      },
      hide: () => {},
      expire: () => {},
      open: () => {},
    };
    await act(async () => root.render(<ClipboardPanel now={60_000} shared={view} />));
    const btn = host.querySelector<HTMLButtonElement>('[data-clipboard-shared] [data-clipboard-paste]')!;
    act(() => {
      btn.click();
      btn.click();
    });
    expect(takeCalls).toHaveLength(1);
    await act(async () => { resolvers[0]?.('echo hi'); });
    expect(amber.paste).toHaveBeenCalledTimes(1);
  });
});
