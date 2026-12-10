// @vitest-environment jsdom
// t-5810: the layer reminds again about a request that stays unanswered: the sound, a notification while the window is in the background,
// the card again after Later, the waiting time in the tab title; an answer stops it at once, and one reminder covers every waiting request.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { ATTENTION_DWELL_MS, attentionPrefs } from '../net/attention';
import { soundPrefs } from '../net/sounds';
import { attentionList, type AttentionItem } from '../net/fleet';
import type { ApprovalModel } from '../net/view';
import { AttentionLayer } from './AttentionLayer';
import { AnswerHoldsProvider } from './useAnswerGuard';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
let focused = true;
let visibility: 'visible' | 'hidden' = 'visible';
const sent: { title: string; body: string; tag?: string; n: { onclick?: () => void; close: () => void } }[] = [];

class FakeNotification {
  static permission: NotificationPermission = 'granted';
  onclick?: () => void;
  constructor(title: string, opts?: NotificationOptions) { sent.push({ title, body: opts?.body ?? '', tag: opts?.tag, n: this }); }
  close() { /* nothing to close */ }
}

beforeEach(() => {
  setLanguage('en');
  vi.useFakeTimers();
  vi.setSystemTime(1_000_000);
  localStorage.clear();
  attentionPrefs.reset();
  focused = true;
  visibility = 'visible';
  sent.length = 0;
  FakeNotification.permission = 'granted';
  vi.spyOn(document, 'hasFocus').mockImplementation(() => focused);
  vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => visibility);
  (globalThis as { Notification?: unknown }).Notification = FakeNotification;
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  document.body.replaceChildren();
  vi.useRealTimers();
  vi.restoreAllMocks();
  delete (globalThis as { Notification?: unknown }).Notification;
});

const agent: AgentTileModel = { id: 'n1/a1', name: 'claude · amber', accent: '', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'login-fix', state: 'needs-you', preview: '' };
const ask = (id: string, over: Partial<ApprovalModel> = {}): ApprovalModel =>
  ({ id: `n1/${id}`, node: 'n1', localId: id, agentId: 'n1/a1', agentName: 'amber', machineName: 'laptop', action: 'Edit src/auth.rs', detail: '+12 -3', expiresAtMs: 0, ...over });
const list = (...a: ApprovalModel[]): AttentionItem[] => attentionList(a, [agent]);

const MIN = 60_000;
const card = () => document.querySelector('.attention-card:not([data-review-dialog])') as HTMLElement | null;
const click = (text: string) => { const b = [...document.querySelectorAll('button')].find((x) => x.textContent === text); if (!b) throw new Error(`no button ${text}`); act(() => { b.click(); }); };
const wait = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });
const reminders = () => sent.filter((s) => s.body.includes('waiting'));
const mount = (items: AttentionItem[], quiet = false) => {
  const play = vi.fn();
  const draw = (next: AttentionItem[]) => <AnswerHoldsProvider listed={next.flatMap((i) => i.kind === 'approval' ? [i.approval.id] : [])}>
    <AttentionLayer items={next} onResolve={vi.fn(async () => undefined)} onReview={vi.fn()} quiet={quiet} play={play} /></AnswerHoldsProvider>;
  act(() => root.render(draw(items)));
  return { play, rerender: (next: AttentionItem[]) => act(() => root.render(draw(next))) };
};
const inBackground = () => { focused = false; visibility = 'hidden'; };

describe('reminders about a request that stays unanswered', () => {
  beforeEach(() => { attentionPrefs.setNotify('generic'); soundPrefs.set({ on: true }); });

  it('reminds at 10, 30, 70 and 150 minutes with the sound and a notification, then stays quiet', async () => {
    inBackground();
    const { play } = mount(list(ask('r1')), true);
    await wait(10 * MIN);
    expect(reminders().map((s) => s.body)).toEqual(['A request has been waiting for 10 minutes']);
    expect(reminders()[0]!.tag).toBe('agora-needs-you');
    expect(play).toHaveBeenCalledTimes(1);
    await wait(300 * MIN);
    expect(reminders().map((s) => s.body.replace(/\D+/g, ' ').trim())).toEqual(['10', '30', '70', '2 30']);
    expect(play).toHaveBeenCalledTimes(4);
  });

  it('stops at once when the request is answered', async () => {
    inBackground();
    const { play, rerender } = mount(list(ask('r1')), true);
    await wait(9 * MIN);
    rerender([]);
    await wait(60 * MIN);
    expect(reminders()).toEqual([]);
    expect(play).not.toHaveBeenCalled();
  });

  it('sends one reminder for all, never one per request, and never what the agent asked', async () => {
    inBackground();
    mount(list(ask('r1'), ask('r2'), ask('r3')), true);
    await wait(10 * MIN);
    expect(reminders().map((s) => s.body)).toEqual(['3 requests are waiting, the oldest for 10 minutes']);
    expect(JSON.stringify(sent)).not.toContain('auth.rs');
  });

  it('is off when the person turned it off', async () => {
    attentionPrefs.setRemind(0);
    inBackground();
    const { play } = mount(list(ask('r1')), true);
    await wait(200 * MIN);
    expect(reminders()).toEqual([]);
    expect(play).not.toHaveBeenCalled();
  });

  it('brings the card back after Later at the next reminder, and only when it may interrupt', async () => {
    mount(list(ask('r1')));
    await wait(ATTENTION_DWELL_MS + 100);
    click('Later');
    expect(card()).toBeNull();
    await wait(9 * MIN);
    expect(card()).toBeNull();
    await wait(1 * MIN + 1000);
    expect(card()).not.toBeNull();
  });

  it('says how long the oldest has waited in the tab title; the badge stays a count', async () => {
    document.title = 'Agora';
    mount(list(ask('r1'), ask('r2')), true);
    expect(document.title).toBe('(2) Agora');
    await wait(20 * MIN);
    expect(document.title).toBe('(2 · 20 min) Agora');
  });
});
