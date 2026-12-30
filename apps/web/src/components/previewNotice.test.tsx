// @vitest-environment jsdom
// t-10944: an agent's pane says, in one line, the servers of its the Preview pane has not shown yet, with Preview; never an open.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { PreviewActions, PreviewState } from '../layout/panels';
import type { PreviewSuggestion } from '../net/preview';
import { PreviewNotice, previewNoticeOf } from './PreviewNotice';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const said = (port: number, atMs: number, extra: Partial<PreviewSuggestion> = {}): PreviewSuggestion =>
  ({ node: 'laptop', agentId: 'laptop/a1', port, note: '', atMs, ...extra });
const state = (suggestions: PreviewSuggestion[], extra: Partial<PreviewState> = {}): PreviewState =>
  ({ forwards: [], suggestions, hostname: 'localhost', ...extra });

describe('the servers an agent\'s pane says', () => {
  it('are this agent\'s, newest first, that the Preview pane has not shown, nor open as a preview', () => {
    const list = [said(5173, 10), said(8080, 30), said(3000, 20, { agentId: 'laptop/a2' }), said(9000, 40, { agentId: '' }), said(4000, 5)];
    expect(previewNoticeOf(state(list), 'laptop/a1').map((s) => s.port)).toEqual([8080, 5173, 4000]);
    // The pane showed those up to its time, per machine (each machine's own clock): only newer ones are news.
    expect(previewNoticeOf(state(list, { seenMs: new Map([['laptop', 10]]) }), 'laptop/a1').map((s) => s.port)).toEqual([8080]);
    expect(previewNoticeOf(state([said(5173, 10, { node: 'box' })], { seenMs: new Map([['laptop', 99]]) }), 'laptop/a1').map((s) => s.node)).toEqual(['box']);
    // A port already open as a preview on that machine needs no line; the same port on another machine still does.
    const open = { node: 'laptop', id: 'f1', port: 8080, openedMs: 0, endsMs: 0, creator: 'web' };
    expect(previewNoticeOf(state([said(8080, 30), said(8080, 31, { node: 'box' })], { forwards: [open] }), 'laptop/a1').map((s) => s.node)).toEqual(['box']);
    expect(previewNoticeOf(undefined, 'laptop/a1')).toEqual([]);
    // A stand-in state without its lists says nothing rather than throw in every agent's view.
    expect(previewNoticeOf({ hostname: 'x' } as unknown as PreviewState, 'laptop/a1')).toEqual([]);
    expect(previewNoticeOf(state(list), '')).toEqual([]);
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

  const actions = () => ({ open: vi.fn(), close: vi.fn(), enter: vi.fn(), dismiss: vi.fn() });
  const draw = (s: PreviewState, a: ReturnType<typeof actions>, onPreview?: () => void) =>
    act(() => root.render(<PreviewNotice agentId="laptop/a1" state={s} actions={a as unknown as PreviewActions} onPreview={onPreview}
      machineName={(node) => (node === 'laptop' ? 'Laptop' : node)} />));
  const button = (name: string) => [...host.querySelectorAll<HTMLButtonElement>('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent) === name);

  it('keeps the full announcement on the compact button until the suggestion is seen', () => {
    const onPreview = vi.fn();
    const list = [said(5173, 10, { note: 'vite dev server' }), said(3000, 5)];
    const render = (seen: number) => act(() => root.render(<PreviewNotice compact agentId="laptop/a1"
      state={state(list, { seenMs: new Map([['laptop', seen]]) })} actions={undefined} machineName={String} onPreview={onPreview} />));
    render(0);
    const open = button('Preview · Says its app is on port 5173 and one more port');
    expect(open?.querySelector('.agent-head-preview__port')?.textContent).toBe('5173');
    expect(open?.querySelector('.ide-iconbtn__dot[aria-hidden=true]')).not.toBeNull();
    act(() => open?.click());
    expect(onPreview).toHaveBeenCalledTimes(1);
    render(10);
    expect(host.querySelector('[data-preview-notice]')).toBeNull();
  });

  it('says the newest server, how many more, and Preview brings the pane without opening the port', () => {
    const a = actions();
    const onPreview = vi.fn();
    draw(state([said(5173, 10, { note: 'vite dev server' }), said(8080, 30)]), a, onPreview);
    const line = host.querySelector('[data-preview-notice]');
    expect(line?.getAttribute('data-preview-notice')).toBe('8080');
    expect(line?.textContent).toContain('Started a server on port 8080 and one more port');
    // The agent's note stays on the Preview pane's card.
    expect(line?.textContent).not.toContain('vite');
    act(() => button('Preview')?.click());
    expect(onPreview).toHaveBeenCalledTimes(1);
    expect(a.open).not.toHaveBeenCalled();
    act(() => button('Dismiss the suggestions for 2 ports')?.click());
    expect(a.dismiss.mock.calls.map(([s]) => (s as PreviewSuggestion).port)).toEqual([8080, 5173]);
    expect(a.open).not.toHaveBeenCalled();
  });

  it('after Preview, gives a focus the line took with it to the Preview pane once it is drawn (t-10983)', async () => {
    const a = actions();
    const pane = document.createElement('div');
    pane.id = 'pane-p9';
    pane.tabIndex = -1;
    document.body.append(pane);
    try {
      draw(state([said(5173, 10)]), a, () => {
        const inner = document.createElement('div');
        inner.className = 'preview-pane';
        pane.append(inner);
      });
      const preview = button('Preview');
      preview?.focus();
      act(() => preview?.click());
      // The pane showed the suggestion: the line goes, and with it the focus.
      draw(state([said(5173, 10)], { seenMs: new Map([['laptop', 10]]) }), a, () => undefined);
      expect(document.activeElement).toBe(document.body);
      await act(async () => { await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))); });
      expect(document.activeElement).toBe(pane);
    } finally {
      pane.remove();
    }
  });

  it('hands the focus on to the control after it when its dismiss takes it away (t-10983)', () => {
    const a = actions();
    const after = document.createElement('textarea');
    document.body.append(after);
    try {
      draw(state([said(5173, 10)]), a, () => undefined);
      const dismiss = button('Dismiss the suggestion for port 5173 on Laptop');
      dismiss?.focus();
      act(() => dismiss?.click());
      expect(a.dismiss).toHaveBeenCalledTimes(1);
      expect(document.activeElement).toBe(after);
    } finally {
      after.remove();
    }
  });

  it('says an agent\'s own word as its app, names the port and machine it dismisses, and is nothing without Preview', () => {
    const a = actions();
    draw(state([said(5173, 10, { note: 'vite dev server' })]), a, () => undefined);
    expect(host.textContent).toContain('Says its app is on port 5173');
    expect(button('Dismiss the suggestion for port 5173 on Laptop')).toBeDefined();
    draw(state([said(5173, 10)]), a);
    expect(host.querySelector('[data-preview-notice]')).toBeNull();
  });
});
