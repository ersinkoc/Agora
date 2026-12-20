// @vitest-environment jsdom
// t-11727 (docs/ux/agent-chat.md F14): a request pinned above the composer of a chat that is on screen does not also open the floating
// "Needs you" card over the page, nor count in the corner banner; it opens as before once the chat is gone, hidden or scrolled away, and
// the tab title still counts it. A card already open keeps its place. The pinned card itself says it is on screen only while in view.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { attentionPrefs } from '../net/attention';
import { attentionList, type AttentionItem } from '../net/fleet';
import { pinnedOnScreen } from '../net/pinnedOnScreen';
import type { ApprovalModel } from '../net/view';
import { ApprovalBanner } from './ApprovalBanner';
import { AttentionLayer } from './AttentionLayer';
import { AnswerHoldsProvider } from './useAnswerGuard';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
let releases: (() => void)[] = [];
beforeEach(() => {
  setLanguage('en');
  vi.useFakeTimers();
  vi.setSystemTime(1_000_000);
  localStorage.clear();
  attentionPrefs.reset();
  vi.spyOn(document, 'hasFocus').mockImplementation(() => true);
  vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => 'visible');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  for (const r of releases) r();
  releases = [];
  host.remove();
  document.body.replaceChildren();
  vi.useRealTimers();
  vi.restoreAllMocks();
  delete (globalThis as { IntersectionObserver?: unknown }).IntersectionObserver;
});

const agent: AgentTileModel = { id: 'n1/a1', name: 'claude · amber', accent: '', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'login-fix', state: 'needs-you', preview: '' };
const ask = (id: string, over: Partial<ApprovalModel> = {}): ApprovalModel =>
  ({ id: `n1/${id}`, node: 'n1', localId: id, agentId: 'n1/a1', agentName: 'amber', machineName: 'laptop', action: 'Edit src/auth.rs', detail: '+12 -3', expiresAtMs: 0, ...over });
const list = (...a: ApprovalModel[]): AttentionItem[] => attentionList(a, [agent]);
const card = () => document.querySelector('.attention-card:not([data-review-dialog])') as HTMLElement | null;
const banner = () => document.querySelector('.attention-banner') as HTMLElement | null;
const wait = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });
const mount = (items: AttentionItem[]) =>
  act(() => root.render(<AnswerHoldsProvider listed={items.flatMap((i) => i.kind === 'approval' ? [i.approval.id] : [])}>
    <AttentionLayer items={items} onResolve={vi.fn(async () => undefined)} onReview={vi.fn()} /></AnswerHoldsProvider>));
const pin = (key: string) => { let r: () => void = () => {}; act(() => { r = pinnedOnScreen.show(key); }); releases.push(r); return () => act(() => r()); };

describe('a request pinned in the chat on screen', () => {
  it('opens no card for it, and the card opens as before once the chat is no longer on screen', async () => {
    const unpin = pin('n1/r1');
    mount(list(ask('r1')));
    await wait(1500);
    expect(card()).toBeNull();
    expect(banner()).toBeNull();
    // Still counted where it is not drawn over the page.
    expect(document.title).toContain('1');
    unpin();
    await wait(1500);
    expect(card()).not.toBeNull();
    expect(card()!.textContent).toContain('Edit src/auth.rs');
  });

  it('opens the card for another request that is not pinned, and counts only that one in the banner', async () => {
    pin('n1/r1');
    mount(list(ask('r1'), ask('r2', { action: 'Run tests', detail: '' })));
    await wait(1500);
    expect(card()!.textContent).toContain('Run tests');
    expect(card()!.textContent).not.toContain('Edit src/auth.rs');
    // In banner mode the pinned one is not counted: one waits, not two.
    act(() => attentionPrefs.setMode('banner'));
    await wait(1000);
    expect(banner()!.textContent).toContain('1');
    expect(banner()!.textContent).not.toContain('2');
  });

  it('shows no banner in banner mode when the only request is pinned', async () => {
    act(() => attentionPrefs.setMode('banner'));
    pin('n1/r1');
    mount(list(ask('r1')));
    await wait(1000);
    expect(banner()).toBeNull();
  });

  it('keeps a card already open in its place when its chat comes on screen', async () => {
    mount(list(ask('r1')));
    await wait(1500);
    expect(card()).not.toBeNull();
    pin('n1/r1');
    await wait(1000);
    expect(card()).not.toBeNull();
  });

  it('counts a request pinned twice until both are gone', () => {
    const a = pinnedOnScreen.show('k');
    const b = pinnedOnScreen.show('k');
    a();
    a();
    expect(pinnedOnScreen.has('k')).toBe(true);
    b();
    expect(pinnedOnScreen.has('k')).toBe(false);
  });
});

describe('the pinned card says it is on screen only while in view', () => {
  type Entry = { isIntersecting: boolean; intersectionRatio: number; intersectionRect: { height: number } };
  let observers: { cb: (e: Entry[]) => void; disconnected: boolean }[] = [];
  beforeEach(() => {
    observers = [];
    (globalThis as { IntersectionObserver?: unknown }).IntersectionObserver = class {
      private o: { cb: (e: Entry[]) => void; disconnected: boolean };
      constructor(cb: (e: Entry[]) => void) { this.o = { cb, disconnected: false }; observers.push(this.o); }
      observe() { /* entries are sent by the test */ }
      disconnect() { this.o.disconnected = true; }
    };
  });
  const seen = (isIntersecting: boolean, intersectionRatio: number, height = 0) => act(() => { for (const o of observers) if (!o.disconnected) o.cb([{ isIntersecting, intersectionRatio, intersectionRect: { height } }]); });

  it('in view, scrolled half away, back, then gone with its chat', () => {
    act(() => root.render(<ApprovalBanner approval={ask('r1')} pinned />));
    expect(pinnedOnScreen.has('n1/r1')).toBe(false);
    seen(true, 1);
    expect(pinnedOnScreen.has('n1/r1')).toBe(true);
    seen(true, 0.3);
    expect(pinnedOnScreen.has('n1/r1')).toBe(false);
    seen(true, 0.8);
    expect(pinnedOnScreen.has('n1/r1')).toBe(true);
    // In a hidden tab the element has no box: not intersecting.
    seen(false, 0);
    expect(pinnedOnScreen.has('n1/r1')).toBe(false);
    seen(true, 1);
    act(() => root.render(<></>));
    expect(pinnedOnScreen.has('n1/r1')).toBe(false);
  });

  it('a request taller than its pane counts once enough of it shows for its title and buttons', () => {
    act(() => root.render(<ApprovalBanner approval={ask('r1')} pinned />));
    // Full request unfolded in a short split: a third of the card fills the column.
    seen(true, 0.3, 240);
    expect(pinnedOnScreen.has('n1/r1')).toBe(true);
    // Only a sliver left in view.
    seen(true, 0.05, 40);
    expect(pinnedOnScreen.has('n1/r1')).toBe(false);
  });

  it('a banner over a terminal (not pinned in a chat) never counts', () => {
    act(() => root.render(<ApprovalBanner approval={ask('r1')} />));
    seen(true, 1);
    expect(observers).toHaveLength(0);
    expect(pinnedOnScreen.has('n1/r1')).toBe(false);
  });
});
