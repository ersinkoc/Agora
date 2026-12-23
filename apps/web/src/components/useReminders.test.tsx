// @vitest-environment jsdom
// t-13718: the reminders' clock against the computer's clock. Set back, the computer's clock must not silence the reminders of a request
// that keeps waiting (it did: the next look was a day away); the reminders keep their real spacing.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AttentionItem } from '../net/fleet';
import type { Reminder } from './useReminders';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const MIN = 60_000;
const DAY = 24 * 60 * MIN;
const T0 = Date.UTC(2026, 11, 23, 9, 0, 0);
const item = { key: 'laptop/agent-1/req-1', sinceMs: T0 } as unknown as AttentionItem;

let host: HTMLElement;
let root: Root;
let fired: Reminder[];
let useReminders: typeof import('./useReminders').useReminders;
function Probe({ items }: { items: readonly AttentionItem[] }) {
  useReminders(items, 10, (r) => { fired.push(r); });
  return null;
}
beforeEach(async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date', 'performance'] });
  vi.setSystemTime(T0);
  vi.resetModules(); // the tab's reminders clock starts afresh
  ({ useReminders } = await import('./useReminders'));
  fired = [];
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); });

const pass = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });

describe('reminders against the computer clock', () => {
  it('come at 10 and 30 minutes as usual', async () => {
    act(() => root.render(<Probe items={[item]} />));
    await pass(10 * MIN + 1);
    expect(fired).toHaveLength(1);
    await pass(20 * MIN);
    expect(fired).toHaveLength(2);
  });

  it('keep coming when the computer clock is set back a day while a request waits', async () => {
    act(() => root.render(<Probe items={[item]} />));
    await pass(5 * MIN);
    vi.setSystemTime(Date.now() - DAY); // the clock set back; no time passes
    await pass(5 * MIN + 1);
    expect(fired).toHaveLength(1); // the first reminder, at 10 real minutes
    await pass(20 * MIN);
    expect(fired).toHaveLength(2); // the second, at 30
  });

  it('a request that comes after the clock was set back is new: no reminder at once, one at 10 and one at 30 minutes', async () => {
    let titleWait: { hours: number; minutes: number } | undefined;
    const { waitedFor } = await import('../net/attention');
    function Two({ items }: { items: readonly AttentionItem[] }) {
      const r = useReminders(items, 10, (x) => { fired.push(x); });
      titleWait = waitedFor(r.waiting(), Date.now());
      return null;
    }
    act(() => root.render(<Two items={[]} />));
    await pass(MIN);
    vi.setSystemTime(Date.now() - DAY);
    await pass(MIN);
    const fresh = { key: 'laptop/agent-2/req-1', sinceMs: Date.now() } as unknown as AttentionItem;
    act(() => root.render(<Two items={[fresh]} />));
    await pass(1_000);
    expect(fired).toHaveLength(0);
    act(() => root.render(<Two items={[fresh]} />));
    expect(titleWait?.hours ?? 0).toBe(0);
    await pass(10 * MIN);
    expect(fired).toHaveLength(1);
    await pass(20 * MIN);
    expect(fired).toHaveLength(2);
  });

  it('a window opened or reloaded while a request has waited 15 minutes: no reminder at once, the next one at its 30th minute', async () => {
    vi.setSystemTime(T0 + 15 * MIN);
    act(() => root.render(<Probe items={[item]} />));
    await pass(1_000);
    expect(fired).toHaveLength(0); // the window's own first notification tells about it
    await pass(15 * MIN);
    expect(fired).toHaveLength(1);
  });

  it('after a sleep (the clock moves on while the window stood still), one reminder for what was missed, not one per slot', async () => {
    act(() => root.render(<Probe items={[item]} />));
    await pass(5 * MIN);
    vi.setSystemTime(Date.now() + 3 * 60 * MIN); // the computer slept three hours; the window's timers did not run
    await pass(1_000);
    await pass(5 * MIN);
    expect(fired).toHaveLength(1);
  });
});
