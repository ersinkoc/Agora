// @vitest-environment jsdom
// t-4156 (docs/ux/shell-chrome.md, Needs you): a request says how long it has waited and how long it has left, "4 min · 2 min left",
// under its card's title and at the end of its Needs you row; in its last minute the rest is in the needs colour, counted in seconds.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { ApprovalModel } from '../net/view';
import { ApprovalCard } from './ApprovalCard';
import { AskTimes, askTimes } from './AskTimes';
import { PLACES } from '../shell/places';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const NOW = Date.UTC(2026, 11, 7, 21, 0, 0);
let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  vi.useFakeTimers();
  vi.setSystemTime(NOW);
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
});

const ask = (over: Partial<ApprovalModel> = {}): ApprovalModel =>
  ({ id: 'n1/p1', node: 'n1', localId: 'p1', agentId: 'n1/a1', agentName: 'wstack · amber', machineName: 'laptop', action: 'run_command', detail: 'git status', expiresAtMs: 0, ...over });
const line = () => host.querySelector('[data-ask-times]');

describe('how long a request waited and has left', () => {
  it('says both, either, or nothing, rounding what is left up and never counting from the future', () => {
    expect(askTimes({ requestedAtMs: NOW - 4 * 60_000, expiresAtMs: NOW + 2 * 60_000 }, NOW)).toEqual({ waited: '4 min', left: '2 min left', lastMinute: false });
    // 1 min 5 s left is "2 min left", not "1 min left".
    expect(askTimes({ expiresAtMs: NOW + 65_000 }, NOW).left).toBe('2 min left');
    expect(askTimes({ requestedAtMs: NOW - 30_000, expiresAtMs: 0 }, NOW)).toEqual({ waited: '30 sec', left: undefined, lastMinute: false });
    expect(askTimes({ expiresAtMs: NOW - 1 }, NOW)).toEqual({ waited: undefined, left: undefined, lastMinute: false });
    // A machine clock ahead of this window's: the wait reads 0, not a negative time.
    expect(askTimes({ requestedAtMs: NOW + 5_000, expiresAtMs: 0 }, NOW).waited).toBe('0 sec');
    expect(askTimes({ requestedAtMs: NOW - 60_000, expiresAtMs: NOW + 45_000 }, NOW)).toEqual({ waited: '1 min', left: '45 sec left', lastMinute: true });
  });

  it('shows the line under the card\'s title, and its last minute in the needs colour, counting down each second', () => {
    act(() => root.render(<ApprovalCard approval={ask({ requestedAtMs: NOW - 4 * 60_000, expiresAtMs: NOW + 2 * 60_000 })} onResolve={() => {}} />));
    // Under a card's title the wait reads as Needs you says it (t-4479); a row's end (below) keeps the short form.
    expect(line()?.textContent).toBe('asked 4 min ago · 2 min left');
    expect(line()?.tagName).toBe('P');
    expect(host.querySelector('.approval-req__title')!.compareDocumentPosition(line()!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(host.querySelector('.text-needs-you')).toBeNull();
    act(() => { vi.advanceTimersByTime(75_000); });
    expect(line()?.textContent).toBe('asked 5 min ago · 45 sec left');
    expect(host.querySelector('[data-ask-left="last"]')?.className).toContain('text-needs-you');
    act(() => { vi.advanceTimersByTime(5_000); });
    expect(line()?.textContent).toContain('40 sec left');
  });

  it.each([
    [60_001, '2 min left', ''],
    [60_000, '60 sec left', 'last'],
    [59_001, '60 sec left', 'last'],
    [59_000, '59 sec left', 'last'],
    [1, '1 sec left', 'last'],
    [0, undefined, undefined],
  ] as const)('shows the remaining time at %i ms', (remaining, text, urgency) => {
    act(() => root.render(<AskTimes approval={{ expiresAtMs: NOW + remaining }} />));
    const left = host.querySelector('[data-ask-left]');
    expect(left?.textContent).toBe(text);
    expect(left?.getAttribute('data-ask-left')).toBe(urgency);
  });

  it('ends each Needs you row on Home with it', () => {
    const home = PLACES.find((p) => p.id === 'home')!;
    const Second = home.Second!;
    const state = { approvals: [ask({ requestedAtMs: NOW - 4 * 60_000, expiresAtMs: NOW + 2 * 60_000 })], attention: [], fleet: [], boards: [], messages: [] };
    act(() => root.render(<Second state={state as never} nav={{ place: 'home', go: () => {} } as never} actions={{} as never} sources={{} as never} host={{} as never} />));
    expect(line()?.textContent).toBe('4 min · 2 min left');
    expect(line()?.classList.contains('shell-meta')).toBe(true);
    expect(line()?.classList.contains('shrink-0')).toBe(true);
  });

  it('draws nothing when neither time is known, and fits a row\'s end as a span', () => {
    act(() => root.render(<ApprovalCard approval={ask()} onResolve={() => {}} />));
    expect(line()).toBeNull();
    act(() => root.render(<AskTimes approval={{ requestedAtMs: NOW - 4 * 60_000, expiresAtMs: NOW + 2 * 60_000 }} className="shell-meta" />));
    expect(line()?.tagName).toBe('SPAN');
    expect(line()?.textContent).toBe('4 min · 2 min left');
  });
});
