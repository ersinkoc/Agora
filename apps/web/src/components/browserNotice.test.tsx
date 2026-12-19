// @vitest-environment jsdom
// ADR-0196 (D2): an agent's pane says, in one line, that a real browser runs in its process tree on its machine, with Close.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { PreviewActions, PreviewState } from '../layout/panels';
import { applyBrowserSeen, type OpenBrowser } from '../net/browsers';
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
