// @vitest-environment jsdom
// ADR-0196 (B, C): an agent's pane says, in one line, the address a program of the agent asked to open, with Open (or Preview for the
// machine's own loopback) and Dismiss; it never shows the address's query.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { PreviewActions, PreviewState } from '../layout/panels';
import { applyOffer, type OpenUrlOffer } from '../net/openUrl';
import { OpenUrlNotice, openUrlNoticeOf } from './OpenUrlNotice';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const offer = (offerId: string, atMs: number, extra: Record<string, unknown> = {}): OpenUrlOffer =>
  applyOffer([], 'laptop', {
    agentId: 'a1', offerId, scheme: 'https', host: 'auth.example.com', port: 443, path: '/authorize', expiresAtMs: 1e15, ...extra,
  }, atMs)[0]!;
const state = (offers: OpenUrlOffer[]): PreviewState => ({ forwards: [], suggestions: [], offers, hostname: 'localhost' });

describe('the offers an agent\'s pane says', () => {
  it('are this agent\'s, newest first', () => {
    const list = [offer('o-1', 10), offer('o-2', 30), offer('o-3', 20, { agentId: 'a2' })];
    expect(openUrlNoticeOf(state(list), 'laptop/a1').map((o) => o.offerId)).toEqual(['o-2', 'o-1']);
    expect(openUrlNoticeOf(undefined, 'laptop/a1')).toEqual([]);
    expect(openUrlNoticeOf({ hostname: 'x' } as unknown as PreviewState, 'laptop/a1')).toEqual([]);
    expect(openUrlNoticeOf(state(list), '')).toEqual([]);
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

  type Take = NonNullable<PreviewActions['take']>;
  const actions = (take: Take = vi.fn<Take>(async () => ({ ok: true as const }))) => ({ take, dismissOffer: vi.fn() });
  const draw = (s: PreviewState, a: ReturnType<typeof actions>, onPreview?: () => void) =>
    act(() => root.render(<OpenUrlNotice agentId="laptop/a1" agentName="Claude" state={s} actions={a as unknown as PreviewActions} onPreview={onPreview} />));
  const button = (name: string) => [...host.querySelectorAll<HTMLButtonElement>('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent) === name);

  it('says the newest address and how many more; Open takes that offer; Dismiss hides them all', async () => {
    const a = actions();
    draw(state([offer('o-1', 10, { path: '/login' }), offer('o-2', 30)]), a);
    const line = host.querySelector('[data-open-url-offer]');
    expect(line?.getAttribute('data-open-url-offer')).toBe('o-2');
    expect(line?.textContent).toContain('Claude wants to open auth.example.com/authorize and one more address');
    await act(async () => { button('Open')?.click(); });
    expect((a.take as ReturnType<typeof vi.fn>).mock.calls.map(([o]) => (o as OpenUrlOffer).offerId)).toEqual(['o-2']);
    act(() => button('Dismiss 2 offers to open an address')?.click());
    expect(a.dismissOffer.mock.calls.map(([o]) => (o as OpenUrlOffer).offerId)).toEqual(['o-2', 'o-1']);
  });

  it('says why a take failed, and a sign-in\'s callback asks for a code instead', async () => {
    const a = actions(vi.fn<Take>(async () => ({ ok: false as const, code: 'open_url.refused', reason: 'expired' })));
    draw(state([offer('o-1', 10, { callbackPort: 8765 })]), a);
    expect(host.textContent).toContain('sign in with a code');
    await act(async () => { button('Open')?.click(); });
    const alert = host.querySelector('[role="alert"]');
    expect(alert?.textContent).toBeTruthy();
    expect(alert?.textContent).not.toContain('open_url');
  });

  it('offers Preview for the machine\'s own loopback, which never takes the address', () => {
    const a = actions();
    const onPreview = vi.fn();
    draw(state([offer('o-1', 10, { scheme: 'http', host: '127.0.0.1', port: 5173, path: '/', loopback: true })]), a, onPreview);
    expect(host.textContent).toContain('Claude wants to open 127.0.0.1:5173');
    act(() => button('Preview')?.click());
    expect(onPreview).toHaveBeenCalledTimes(1);
    expect(a.take).not.toHaveBeenCalled();
    act(() => button('Dismiss the offer to open 127.0.0.1:5173')?.click());
    expect(a.dismissOffer).toHaveBeenCalledTimes(1);
  });

  it('has one Preview per port: none of its own while the server line names that port, and never Open for a loopback address', () => {
    const a = actions();
    const loop = offer('o-1', 10, { scheme: 'http', host: '127.0.0.1', port: 5173, path: '/', loopback: true });
    const server = { node: 'laptop', agentId: 'laptop/a1', port: 5173, note: '', atMs: 5 };
    draw({ ...state([loop]), suggestions: [server] }, a, vi.fn());
    expect(host.textContent).toContain('wants to open 127.0.0.1:5173');
    expect(button('Preview')).toBeUndefined();
    expect(button('Open')).toBeUndefined();
    // Once the Preview pane showed the server (or for another port), the line's own Preview is back.
    draw({ ...state([loop]), suggestions: [server], seenMs: new Map([['laptop', 5]]) }, a, vi.fn());
    expect(button('Preview')).toBeDefined();
    draw({ ...state([loop]), suggestions: [{ ...server, port: 3000 }] }, a, vi.fn());
    expect(button('Preview')).toBeDefined();
    // Without a Preview pane here, a loopback address has no button: Open would open this computer's own port.
    draw(state([loop]), a, undefined);
    expect(button('Preview')).toBeUndefined();
    expect(button('Open')).toBeUndefined();
    expect(a.take).not.toHaveBeenCalled();
  });

  it('says nothing without offers or a way to take them', () => {
    draw(state([]), actions());
    expect(host.textContent).toBe('');
    act(() => root.render(<OpenUrlNotice agentId="laptop/a1" agentName="Claude" state={state([offer('o-1', 1)])} actions={undefined} onPreview={undefined} />));
    expect(host.textContent).toBe('');
  });
});
