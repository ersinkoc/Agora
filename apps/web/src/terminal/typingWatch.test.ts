import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { isMouseReport, LATE_MS, LOST_SHOWN_MS, nobodyKnows, TypingLostWatch } from './typingWatch';

beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => { vi.useRealTimers(); });

const seen = (w: TypingLostWatch) => { const s: string[] = []; w.subscribe(() => s.push(w.state())); return s; };

it('says nothing when the link is back with every key answered', () => {
  const w = new TypingLostWatch(true);
  const s = seen(w);
  w.answered(w.sent());
  w.link(false); w.link(true);
  w.answered(w.sent());
  expect(s).toEqual([]);
});

it('says there is no link once a key is typed, and that it may not have arrived once the link is back', () => {
  const w = new TypingLostWatch(true);
  const s = seen(w);
  w.link(false);
  expect(w.state()).toBe('none');
  w.sent(); w.unanswered(); w.sent(); w.unanswered();
  w.link(true);
  expect(s).toEqual(['away', 'maybe']);
});

it('stays long enough to be seen, then goes once a later key was answered', () => {
  const w = new TypingLostWatch(true);
  const before = w.sent();
  w.sent(); w.unanswered();
  w.answered(before);
  vi.advanceTimersByTime(LOST_SHOWN_MS * 10);
  expect(w.state()).toBe('maybe'); // a key sent before the loss proves nothing, and time alone takes nothing away
  w.answered(w.sent());
  expect(w.state()).toBe('none');

  w.sent(); w.unanswered();
  w.answered(w.sent());
  vi.advanceTimersByTime(LOST_SHOWN_MS - 1);
  expect(w.state()).toBe('maybe');
  vi.advanceTimersByTime(1);
  expect(w.state()).toBe('none');
});

it('a new loss while the last one is about to go starts over, and closing it is the end of it', () => {
  const w = new TypingLostWatch(true);
  w.sent(); w.unanswered(); w.answered(w.sent());
  vi.advanceTimersByTime(LOST_SHOWN_MS - 1);
  w.sent(); w.unanswered();
  vi.advanceTimersByTime(LOST_SHOWN_MS * 10);
  expect(w.state()).toBe('maybe');
  w.dismiss();
  w.link(false); w.link(true);
  expect(w.state()).toBe('none');
  expect(vi.getTimerCount()).toBe(0);
});

it('says so while a key waits long for its answer, and takes it back when the answer comes', () => {
  let looks = 0;
  const w = new TypingLostWatch(true, () => { looks += 1; });
  const s = seen(w);
  const first = w.sent();
  vi.advanceTimersByTime(LATE_MS / 2);
  const second = w.sent();
  vi.advanceTimersByTime(LATE_MS / 2);
  expect([w.state(), looks]).toEqual(['maybe', 1]);
  w.answered(first); // late, but it arrived; the second is not late yet
  expect(w.state()).toBe('none');
  vi.advanceTimersByTime(LATE_MS / 2);
  expect([w.state(), looks]).toEqual(['maybe', 2]);
  w.settled(second); // a refusal is an answer
  expect(s).toEqual(['maybe', 'none', 'maybe', 'none']);
  expect(vi.getTimerCount()).toBe(0);
});

it('asks for one look at the link, not one for each key typed on into a dead one', () => {
  let looks = 0;
  const w = new TypingLostWatch(true, () => { looks += 1; });
  for (let i = 0; i < 10; i++) { w.sent(); vi.advanceTimersByTime(LATE_MS / 5); }
  vi.advanceTimersByTime(LATE_MS * 2);
  expect([w.state(), looks]).toEqual(['maybe', 1]);
});

it('a closed line stays away for the keys it spoke of, not for later ones', () => {
  const w = new TypingLostWatch(true);
  w.sent();
  vi.advanceTimersByTime(LATE_MS);
  w.closed();
  vi.advanceTimersByTime(LATE_MS * 5);
  expect(w.state()).toBe('none');
  w.sent();
  vi.advanceTimersByTime(LATE_MS);
  expect(w.state()).toBe('maybe');
  w.close();
  expect(vi.getTimerCount()).toBe(0);
});

it('a key answered in time is never spoken of', () => {
  const w = new TypingLostWatch(true);
  const s = seen(w);
  for (let i = 0; i < 20; i++) { const k = w.sent(); vi.advanceTimersByTime(LATE_MS - 1); w.answered(k); }
  vi.advanceTimersByTime(LATE_MS * 2);
  expect(s).toEqual([]);
});

it('leaves out the pointer, and counts only the errors nobody can vouch for', () => {
  const b = (s: string) => Uint8Array.from(s, (c) => c.charCodeAt(0));
  for (const s of ['\x1b[<0;10;5M', '\x1b[<65;10;5M', '\x1b[<0;10;5m', '\x1b[32;10;5M', '\x1b[M !!']) expect(isMouseReport(b(s)), JSON.stringify(s)).toBe(true);
  for (const s of ['a', '\r', '\x1b', '\x1b[A', '\x1b[1;2R', '\x1b[Mls', 'text \x1b[<0;10;5M', '\x1b[<0;10;5Mls']) expect(isMouseReport(b(s)), JSON.stringify(s)).toBe(false);
  expect(['node.offline', 'node.timeout'].every(nobodyKnows)).toBe(true);
  expect(['approval.grant_required', 'policy.denied', 'terminal.not_found', 'error', undefined].some(nobodyKnows)).toBe(false);
});
