// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ATTENTION_DWELL_MS } from '../net/attention';
import { PhoneNoticeMoves } from './phoneNoticeContext';
import { useAnswerGuard, type AnswerGuard } from './useAnswerGuard';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLDivElement, root: ReturnType<typeof createRoot>, guard: AnswerGuard;
let listeners: Set<() => void>;
function Requests() { guard = useAnswerGuard(['r1'], () => 'same request'); return <button onClick={() => guard.answer('r1', () => {})}>Allow</button>; }
beforeEach(() => {
  vi.useFakeTimers(); listeners = new Set(); host = document.body.appendChild(document.createElement('div')); root = createRoot(host);
  const moves = { subscribe: (listener: () => void) => { listeners.add(listener); return () => { listeners.delete(listener); }; } };
  act(() => root.render(<PhoneNoticeMoves.Provider value={moves}><Requests /></PhoneNoticeMoves.Provider>));
  act(() => { vi.advanceTimersByTime(ATTENTION_DWELL_MS + 1); });
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); });

it.each(['appears', 'leaves'])('starts a fresh dwell before an immediate answer when a phone notice %s', () => {
  expect(guard.canAnswer('r1')).toBe(true);
  const send = vi.fn();
  act(() => {
    for (const listener of listeners) listener();
    // The handler must refuse the press even before React draws the new disabled state.
    guard.answer('r1', send);
  });
  expect(send).not.toHaveBeenCalled();
  expect(guard.canAnswer('r1')).toBe(false);
  act(() => { vi.advanceTimersByTime(ATTENTION_DWELL_MS - 1); });
  expect(guard.canAnswer('r1')).toBe(false);
  act(() => { vi.advanceTimersByTime(2); });
  expect(guard.canAnswer('r1')).toBe(true);
});

it('keeps an answer held while the notice changes and its fresh dwell ends', async () => {
  let settle = (_value: boolean) => {};
  act(() => guard.answer('r1', () => new Promise<boolean>(resolve => { settle = resolve; })));
  expect(guard.status('r1')).toBe('held');
  act(() => { for (const listener of listeners) listener(); vi.advanceTimersByTime(ATTENTION_DWELL_MS + 1); });
  expect(guard.status('r1')).toBe('held');
  expect(guard.canAnswer('r1')).toBe(false);
  await act(async () => { settle(false); });
  act(() => { vi.advanceTimersByTime(ATTENTION_DWELL_MS + 1); });
  expect(guard.canAnswer('r1')).toBe(true);
});
