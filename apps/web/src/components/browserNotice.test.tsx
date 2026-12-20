// @vitest-environment jsdom
// ADR-0196 (D2): an agent's pane says, in one line, that a real browser runs in its process tree on its machine, with Close.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { PreviewActions, PreviewState } from '../layout/panels';
import { applyBrowserGone, applyBrowserSeen, devtoolsViewable, visibleOrigins, type OpenBrowser } from '../net/browsers';
import { withBrowserPorts } from '../net/preview';
import { BrowserNotice, browserNoticeOf } from './BrowserNotice';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const browser = (browserId: string, atMs: number, extra: Record<string, unknown> = {}): OpenBrowser =>
  applyBrowserSeen([], 'laptop', { agentId: 'a1', browserId, kind: 'BROWSER_KIND_CHROMIUM', headed: true, devtoolsPort: 0, ...extra }, atMs)[0]!;
const state = (browsers: OpenBrowser[]): PreviewState => ({ forwards: [], suggestions: [], browsers, hostname: 'localhost' });

describe('the browsers an agent\'s pane says', () => {
  it('are this agent\'s, newest first', () => {
    const list = [browser('b-1', 10), browser('b-2', 30), applyBrowserSeen([], 'laptop', { agentId: 'a2', browserId: 'b-3', kind: 1, headed: true }, 20)[0]!];
    expect(browserNoticeOf(state(list), 'laptop/a1').map((b) => b.browserId)).toEqual(['b-2', 'b-1']);
    expect(browserNoticeOf(undefined, 'laptop/a1')).toEqual([]);
    expect(browserNoticeOf({ hostname: 'x' } as unknown as PreviewState, 'laptop/a1')).toEqual([]);
    expect(browserNoticeOf(state(list), '')).toEqual([]);
  });
});

describe('the line', () => {
  let host: HTMLDivElement;
  let root: Root;
  beforeEach(() => {
    setLanguage('en');
    host = document.createElement('div');
    document.body.append(host);
    root = createRoot(host);
  });
  afterEach(() => {
    act(() => root.unmount());
    host.remove();
  });

  type Close = NonNullable<PreviewActions['closeBrowser']>;
  const actions = (closeBrowser: Close = vi.fn<Close>(async () => ({ ok: true as const }))) => ({ closeBrowser });
  const draw = (s: PreviewState, a: ReturnType<typeof actions> | undefined, online = true) =>
    act(() => root.render(<BrowserNotice agentId="laptop/a1" state={s} actions={a as unknown as PreviewActions} machineName={(n) => (n === 'laptop' ? 'Laptop' : n)} machineOnline={() => online} />));
  const close = () => [...host.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent === 'Close');

  it('says how many browsers are open on the machine in one sentence; Close ends the newest and says so in its name', async () => {
    const a = actions();
    draw(state([browser('b-1', 10), browser('b-2', 30)]), a);
    const line = host.querySelector('[data-browser-notice]');
    expect(line?.getAttribute('data-browser-notice')).toBe('b-2');
    expect(line?.textContent).toContain('2 browsers are open on Laptop');
    expect(close()?.getAttribute('aria-label')).toBe('Close the newest browser');
    await act(async () => { close()?.click(); });
    expect((a.closeBrowser as ReturnType<typeof vi.fn>).mock.calls.map(([b]) => (b as OpenBrowser).browserId)).toEqual(['b-2']);
  });

  it('says a headless one is running, and says why a close failed', async () => {
    const a = actions(vi.fn<Close>(async () => ({ ok: false as const, code: 'browser.gone', reason: '' })));
    draw(state([browser('b-1', 10, { headed: false })]), a);
    expect(host.textContent).toContain('A browser with no window is running on Laptop');
    expect(close()?.getAttribute('aria-label')).toBeNull();
    await act(async () => { close()?.click(); });
    expect(host.querySelector('[role="alert"]')?.textContent).toContain('already closed');
  });

  it('does not offer Close while the browser\'s machine is away, and says one browser plainly', () => {
    draw(state([browser('b-1', 10)]), actions(), false);
    expect(host.textContent).toContain('A browser is open on Laptop');
    expect(close()?.disabled).toBe(true);
    draw(state([browser('b-1', 10)]), actions(), true);
    expect(close()?.disabled).toBe(false);
  });

  it('is not drawn without a browser, without Close, or for another agent', () => {
    draw(state([]), actions());
    expect(host.querySelector('[data-browser-notice]')).toBeNull();
    draw(state([browser('b-1', 10)]), undefined);
    expect(host.querySelector('[data-browser-notice]')).toBeNull();
    draw(state([browser('b-1', 10, { agentId: 'a9' })]), actions());
    expect(host.querySelector('[data-browser-notice]')).toBeNull();
  });
});

describe('looking at a browser (ADR-0196 D3)', () => {
  const own = 'https://hub.test:44100';
  const b = (extra: Record<string, unknown>) => browser('b-1', 10, extra);
  it('is offered only for a Chromium with a port whose allowed origins hold the word *, whole words only', () => {
    for (const a of ['*', 'http://x.test,*', '*,http://x.test']) expect(devtoolsViewable(b({ devtoolsPort: 9222, allowOrigins: a })), a).toBe(true);
    // An exact origin is never offered: the origin the forward carries is the preview's, not this window's.
    const no = ['', 'http://x.test', own, `http://x.test,${own}`, 'x*', '**', '* ', '.*', '*.test'];
    for (const a of no) expect(devtoolsViewable(b({ devtoolsPort: 9222, allowOrigins: a })), a).toBe(false);
    expect(devtoolsViewable(b({ devtoolsPort: 0, allowOrigins: '*' }))).toBe(false);
    expect(devtoolsViewable(b({ devtoolsPort: 9222, allowOrigins: '*', kind: 'BROWSER_KIND_FIREFOX' }))).toBe(false);
  });
  it('keeps the machine\'s words as data: long or odd ones are none', () => {
    expect(visibleOrigins('*')).toBe('*');
    expect(visibleOrigins('a'.repeat(257))).toBe('');
    expect(visibleOrigins('a b')).toBe('');
    expect(visibleOrigins('é')).toBe('');
    expect(visibleOrigins(5)).toBe('');
    expect(b({ devtoolsPort: 9222, allowOrigins: '*' }).allowOrigins).toBe('*');
    expect(b({ devtoolsPort: 9222 }).allowOrigins).toBe('');
  });
  const sug = (port: number) => ({ node: 'laptop', agentId: 'laptop/a1', port, note: '', atMs: 1 });
  it('marks the port\'s card as the browser\'s, makes one when there is none, and never takes a card away', () => {
    const ok = b({ devtoolsPort: 9222, allowOrigins: '*' });
    expect(withBrowserPorts([sug(3000)], [ok]).map((s) => [s.port, !!s.browser])).toEqual([[3000, false], [9222, true]]);
    // The machine also noticed the port by itself: one card, marked.
    expect(withBrowserPorts([sug(9222)], [ok]).map((s) => [s.port, !!s.browser])).toEqual([[9222, true]]);
    // Not viewable: every card stays, unmarked (before → now: nothing leaves).
    const closed = b({ devtoolsPort: 9222, allowOrigins: own });
    expect(withBrowserPorts([sug(9222), sug(3000)], [closed]).map((s) => [s.port, !!s.browser])).toEqual([[9222, false], [3000, false]]);
    expect(withBrowserPorts([sug(3000)], [])).toEqual([sug(3000)]);
    // The browser ended (the list the window keeps drops it): its own card goes, the marker with it.
    const gone = applyBrowserGone([ok], 'laptop', { agentId: 'a1', browserId: 'b-1' });
    expect(withBrowserPorts([], gone)).toEqual([]);
  });
  it('the line says View only then, and View opens the Preview pane', () => {
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    setLanguage('en');
    const onPreview = vi.fn();
    const a = { closeBrowser: vi.fn(async () => ({ ok: true as const })) } as unknown as PreviewActions;
    const draw = (extra: Record<string, unknown>) => act(() => root.render(
      <BrowserNotice agentId="laptop/a1" state={state([b(extra)])} actions={a} machineName={(n) => n} onPreview={onPreview} />));
    const view = () => [...host.querySelectorAll<HTMLButtonElement>('button')].find((x) => x.textContent === 'View');
    draw({ devtoolsPort: 9222, allowOrigins: '' });
    expect(view()).toBeUndefined();
    expect(host.textContent).not.toMatch(/DevTools/i);
    draw({ devtoolsPort: 9222, allowOrigins: '*' });
    act(() => view()?.click());
    expect(onPreview).toHaveBeenCalledTimes(1);
    act(() => root.unmount());
    host.remove();
  });
});
