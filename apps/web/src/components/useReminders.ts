// t-5810: the clock of reminders about requests that stay unanswered (the rules are net/attention.ts: remindStep and its neighbours).
// It keeps when each waiting request started and how many reminders it had, looks again exactly when the next one is due, and calls
// `onRemind` once per reminder with the requests it covers. Nothing is stored: a reload starts the clock again from the machines' `sinceMs`.
import { useCallback, useEffect, useRef } from 'react';
import { remindStep, setBack, shiftBook, snoozeWaiting, trackWaiting, type ClockMark, type RemindBook } from '../net/attention';
import type { AttentionItem } from '../net/fleet';

export interface Reminder {
  /** Every request waiting now, as the list orders them. */
  readonly items: readonly AttentionItem[];
  /** The keys this reminder is for (their slot came), oldest first. */
  readonly due: readonly string[];
  readonly book: RemindBook;
  readonly now: number;
}

const steadyNow = () => performance.now();

export function useReminders(items: readonly AttentionItem[], everyMin: number, onRemind: (r: Reminder) => void, clock: () => number = Date.now, steady: () => number = steadyNow) {
  const book = useRef<RemindBook>(new Map());
  const last = useRef<number | undefined>(undefined);
  // t-13718: the clock read before, so a clock set back since then moves the starts and the last reminder back with it (net/attention.ts).
  const mark = useRef<ClockMark | undefined>(undefined);
  const settle = useCallback((): number => {
    const now = { wall: live.current.clock(), steady: live.current.steady() };
    const back = setBack(mark.current, now);
    mark.current = now;
    if (back > 0) {
      book.current = shiftBook(book.current, back);
      if (last.current !== undefined) last.current -= back;
    }
    return now.wall;
  }, []);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const live = useRef({ items, everyMin, onRemind, clock, steady });
  live.current = { items, everyMin, onRemind, clock, steady };

  // One look: a reminder now if one is due, then a timer for the next look. Decided from the clock alone, so a timer slowed in a hidden
  // tab only makes a reminder late, never an extra one.
  const look = useCallback(() => {
    if (timer.current !== undefined) { clearTimeout(timer.current); timer.current = undefined; }
    const l = live.current;
    const now = settle();
    book.current = trackWaiting(book.current, l.items, now, l.everyMin);
    const before = book.current;
    const step = remindStep(before, l.everyMin, now, last.current);
    book.current = step.book;
    if (step.fire) {
      last.current = now;
      const due = [...step.book].filter(([k, w]) => w.done > (before.get(k)?.done ?? 0)).sort((a, b) => a[1].start - b[1].start).map(([k]) => k);
      l.onRemind({ items: l.items, due, book: step.book, now });
    }
    if (step.nextAt !== undefined) timer.current = setTimeout(look, Math.max(0, step.nextAt - now));
  }, [settle]);

  const keys = items.map((i) => i.key).join('\n');
  useEffect(() => { look(); }, [keys, everyMin, look]);
  useEffect(() => () => { if (timer.current !== undefined) clearTimeout(timer.current); }, []);

  /** Later on a request: it waits for its next slot. */
  const snooze = useCallback((key: string) => {
    book.current = snoozeWaiting(book.current, key, live.current.everyMin, settle());
    look();
  }, [look, settle]);
  /** The book as it is now (the tab title reads the oldest start). */
  const waiting = useCallback((): RemindBook => { const now = settle(); return trackWaiting(book.current, live.current.items, now, live.current.everyMin); }, [settle]);
  return { snooze, waiting };
}
