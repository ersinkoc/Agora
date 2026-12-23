// @vitest-environment jsdom
// t-13718: the layer's reminders and a computer clock set back (net/attention.ts setBack, components/useReminders.ts): a clock set back a
// day while a request waits must not silence its reminder, which comes at its real time. The layer's own clock is used, as in the window.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AgentTileModel } from '../model';
import type { AttentionItem } from '../net/fleet';
import { setLanguage, t } from '../i18n';
import { attentionPrefs } from '../net/attention';
import { AttentionLayer } from './AttentionLayer';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const MIN = 60_000;
const DAY = 24 * 60 * MIN;
const T0 = Date.UTC(2026, 11, 23, 9, 0, 0);
const sent: string[] = [];
class FakeNotification {
  static permission: NotificationPermission = 'granted';
  onclick?: () => void;
  constructor(title: string) { sent.push(title); }
  close() { /* nothing to close */ }
}
const agent: AgentTileModel = { id: 'n1/a1', name: 'claude · amber', accent: '', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'login-fix', state: 'needs-you', preview: '' };
const waiting: AttentionItem = { kind: 'agent', key: 'agent:n1/a1', agent, sinceMs: T0 };

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date', 'performance'] });
  vi.setSystemTime(T0);
  attentionPrefs.reset();
  localStorage.clear();
  sent.length = 0;
  vi.spyOn(document, 'hasFocus').mockImplementation(() => false);
  vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => 'hidden');
  (globalThis as { Notification?: unknown }).Notification = FakeNotification;
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
  vi.restoreAllMocks();
  delete (globalThis as { Notification?: unknown }).Notification;
});
const pass = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });

describe("the layer's reminders and the computer clock", () => {
  it('a clock set back a day while a request waits: its reminder still comes at about 10 real minutes, not a day later', async () => {
    setLanguage('en');
    attentionPrefs.setNotify('generic');
    act(() => root.render(<AttentionLayer items={[waiting]} onResolve={async () => undefined} onReview={() => {}} />));
    await pass(1_000);
    const before = sent.length; // the notification that it waits, if any
    await pass(4 * MIN);
    vi.setSystemTime(Date.now() - DAY);
    await pass(6 * MIN + 1_000); // within a minute of its 10th (the layer looks again within REMIND_BATCH_MS)
    expect(sent.length - before).toBe(1);
    expect(sent.at(-1)).toBe(t('notify-title'));
  });
});
