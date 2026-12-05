// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createPresentation, presentationOrder } from './presentation';
import { STOP_AFTER_RATE } from './protocol';

const ids = ['a', 'b', 'c', 'd', 'e'];
const all = new Set(ids);
const ready = { statuses: all, notices: all, allowed: all, availability: () => undefined };

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(0);
});
afterEach(() => {
  vi.useRealTimers();
  localStorage.clear();
});

describe('host-drawn status and notices', () => {
  it('coalesces per plugin, clears queued updates when the last pane is gone, and exposes the latest value', () => {
    const host = createPresentation();
    const count = vi.fn();
    host.subscribe(count);
    host.configure(ready);
    host.acceptStatus('a', { text: 'first', tone: 'neutral' });
    host.acceptStatus('a', { text: 'middle', tone: 'working' });
    host.acceptStatus('a', { text: 'last', tone: 'done' });
    expect(count).toHaveBeenCalledTimes(1);
    expect(host.state().status.get('a')?.text).toBe('first');
    vi.advanceTimersByTime(1000);
    expect(host.state().status.get('a')?.text).toBe('last');
    host.acceptStatus('a', { text: 'discarded', tone: 'neutral' });
    host.configure({ ...ready, statuses: new Set(['b']) });
    vi.advanceTimersByTime(1000);
    expect(host.state().status.size).toBe(0);
    expect(host.acceptStatus('a', null)).toBe('unavailable');
  });

  it('orders the same IDs in both views and keeps the selected order across reloads', () => {
    const host = createPresentation();
    host.move(ids, 'c', -1);
    expect(presentationOrder(ids, host.state().order, (id) => id)).toEqual(['a', 'c', 'b', 'd', 'e']);
    expect(createPresentation().state().order).toEqual(['a', 'c', 'b', 'd', 'e']);
  });

  it('shows one notice and waits with at most three others, each at most 30 seconds', () => {
    const host = createPresentation();
    host.configure(ready);
    for (const id of ids.slice(0, 4)) expect(host.acceptNotice(id, { text: id })).toEqual({});
    expect(host.acceptNotice('e', { text: 'e' })).toEqual({ error: 'busy' });
    expect(host.state().notice?.id).toBe('a');
    vi.advanceTimersByTime(6000);
    expect(host.state().notice?.id).toBe('b');
    host.dismiss();
    expect(host.state().notice?.id).toBe('c');
    vi.setSystemTime(36_000);
    host.dismiss();
    expect(host.state().notice).toBeUndefined();
  });

  it('drops repeats silently, enforces individual rates, and signals when repeated excess should stop the frame', () => {
    const host = createPresentation();
    host.configure(ready);
    expect(host.acceptNotice('a', { text: 'one' })).toEqual({});
    expect(host.acceptNotice('a', { text: 'one' })).toEqual({});
    for (let i = 1; i < STOP_AFTER_RATE; i++) expect(host.acceptNotice('a', { text: 'different' })).toEqual({ error: 'too-fast', stop: false });
    expect(host.acceptNotice('a', { text: 'different' })).toEqual({ error: 'too-fast', stop: true });
    for (let i = 1; i < 10; i++) {
      vi.advanceTimersByTime(30_000);
      expect(host.acceptNotice('a', { text: String(i) })).toEqual({});
    }
    vi.advanceTimersByTime(30_000);
    expect(host.acceptNotice('a', { text: 'over hourly limit' }).error).toBe('too-fast');
    vi.advanceTimersByTime(3_300_000);
    expect(host.acceptNotice('a', { text: 'one' })).toEqual({});
  });

  it('does not queue through decisions, background windows, or a mute, and persists the mute', () => {
    const host = createPresentation();
    let availability: 'busy' | 'unavailable' | undefined;
    host.configure({ ...ready, availability: () => availability });
    host.acceptNotice('a', { text: 'a' });
    host.acceptNotice('b', { text: 'b' });
    availability = 'busy';
    host.sync();
    expect(host.acceptNotice('c', { text: 'c' })).toEqual({ error: 'busy' });
    expect(host.state().notice).toBeUndefined();
    availability = 'unavailable';
    expect(host.acceptNotice('c', { text: 'c' })).toEqual({ error: 'unavailable' });
    availability = undefined;
    host.dismiss();
    expect(host.state().notice).toBeUndefined();
    host.mute('c', true);
    expect(host.acceptNotice('c', { text: 'c' })).toEqual({ error: 'unavailable' });
    expect(createPresentation().state().muted.has('c')).toBe(true);
    host.mute('c', false);
    expect(host.acceptNotice('c', { text: 'c' })).toEqual({});
  });
});
