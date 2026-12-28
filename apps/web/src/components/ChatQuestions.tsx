import { memo, useEffect, useMemo, useRef, useState, type KeyboardEvent, type RefObject } from 'react';
import { getLanguage, t } from '../i18n';
import { turnMs, type TurnItem } from '../net/chatView';
import { questionAt, questions, type KeptQuestions, type Question } from '../net/chatQuestions';
import type { TranscriptItem } from '../net/transcript';
import { preciseDuration } from '../net/time';
import { useTouch } from '../terminal/KeyBar';
import { useLanguage } from '../useLanguage';
import { itemIdOf, type OlderMessages, type RevealLine } from './ChatSearch';
import { Icon } from './Icon';
import * as Dialog from './kit/Dialog';

// More questions than this share bars, so the bars never grow past the log.
const MAX_BARS = 24;
// The bars stand in the room beside the column, never over text: only in a pane this wide, with this much room at the column's end.
const WIDE_PANE = 900;
const ROOM = 36;

/** The person's own questions in these items; one that did not change is the same object as before. */
export function useQuestions(items: readonly TranscriptItem[]): Question[] {
  const kept = useRef<KeptQuestions>(undefined);
  kept.current ??= new WeakMap();
  const before = useRef<Question[]>([]);
  return useMemo(() => {
    const next = questions(items, kept.current);
    const same = next.length === before.current.length && next.every((q, i) => q === before.current[i]);
    return same ? before.current : (before.current = next);
  }, [items]);
}

/** Whether the log has room for the bars beside its column. Never on a touch screen: they are too thin for a finger, and nothing points. */
export function useRailRoom(log: RefObject<HTMLElement | null>, on: boolean): boolean {
  const touch = useTouch();
  const [room, setRoom] = useState(false);
  useEffect(() => {
    const el = log.current;
    if (!el || !on) return;
    const look = () => {
      const column = el.firstElementChild;
      if (el.clientWidth === 0 || !column) return;
      setRoom(el.clientWidth >= WIDE_PANE && (el.clientWidth - column.getBoundingClientRect().width) / 2 >= ROOM);
    };
    look();
    if (typeof ResizeObserver === 'undefined') return;
    const watch = new ResizeObserver(look);
    watch.observe(el);
    return () => watch.disconnect();
  }, [log, on]);
  return room && !touch;
}

/** What the agent did for a question: how many steps, and how long it took once it is over. */
function answerOf(items: readonly TranscriptItem[], q: Question): { steps: number; tookMs?: number } {
  const at = items.findIndex((i) => i.id === q.id);
  let end = at + 1;
  while (end < items.length && items[end]?.kind !== 'user') end++;
  const turn = items.slice(at + 1, end).filter((i): i is TurnItem => i.kind !== 'user' && i.kind !== 'date');
  const steps = turn.reduce((n, i) => n + (i.kind === 'steps' ? i.lines.length : 0), 0);
  // The newest one may still be running: its time is on the working line.
  return { steps, tookMs: end < items.length ? turnMs(q.atMs, turn) : undefined };
}

const when = (atMs: number): string => {
  const d = new Date(atMs);
  const time = d.toLocaleTimeString(getLanguage(), { hour: '2-digit', minute: '2-digit' });
  return d.toDateString() === new Date().toDateString() ? time : `${d.toLocaleDateString(getLanguage(), { day: 'numeric', month: 'short' })} ${time}`;
};
const words = (q: Question): string => q.text || t('chat-questions-images', { count: q.images });
function Facts({ items, q }: { items: readonly TranscriptItem[]; q: Question }) {
  const { steps, tookMs } = answerOf(items, q);
  return <>{[q.atMs > 0 ? when(q.atMs) : '', steps > 0 ? t('chat-questions-steps', { count: steps }) : '', tookMs !== undefined ? preciseDuration(tookMs) : ''].filter(Boolean).join(' · ')}</>;
}

/** Where the reader is among the questions, read at most once a frame while the log scrolls. The log is never drawn for it. */
function useCurrent(log: RefObject<HTMLElement | null>, list: readonly Question[]): string | undefined {
  const [current, setCurrent] = useState<string>();
  useEffect(() => {
    const el = log.current;
    if (!el) return;
    const ids = new Set(list.map((q) => q.id));
    let frame = 0;
    const look = () => {
      frame = 0;
      const drawn = [...el.querySelectorAll<HTMLElement>('[data-user-message]')].filter((d) => ids.has(itemIdOf(d)));
      const box = el.getBoundingClientRect();
      // At the end of the log the newest question is the one, however short its answer is.
      const line = el.scrollHeight - el.scrollTop - el.clientHeight <= 8 ? Infinity : box.top + box.height / 3;
      const at = drawn[Math.max(0, questionAt(drawn.map((d) => d.getBoundingClientRect().top), line))];
      setCurrent(at && itemIdOf(at));
    };
    const soon = () => { frame ||= requestAnimationFrame(look); };
    soon();
    el.addEventListener('scroll', soon, { passive: true });
    return () => { el.removeEventListener('scroll', soon); cancelAnimationFrame(frame); };
  }, [log, list]);
  return current;
}

/** The person's own questions as thin bars at the end of a wide conversation (t-16198): the one being read stands out, the one pointed at
 *  says itself, a press goes there. One stop for the Tab key; the arrows, Home and End move inside. `items` is read only when a question
 *  says itself, so a growing answer does not draw the bars again. */
export const QuestionBars = memo(function QuestionBars({ items, list, log, reveal }: { items: RefObject<readonly TranscriptItem[]>; list: readonly Question[]; log: RefObject<HTMLElement | null>; reveal: RevealLine }) {
  useLanguage();
  const current = useCurrent(log, list);
  const each = Math.ceil(list.length / MAX_BARS);
  const bars = useMemo(() => Array.from({ length: Math.ceil(list.length / each) }, (_, i) => list.slice(i * each, (i + 1) * each)), [list, each]);
  const here = bars.findIndex((b) => b.some((q) => q.id === current));
  const [at, setAt] = useState<number>();
  const [shown, setShown] = useState<number>();
  const stop = Math.min(at ?? Math.max(0, here), bars.length - 1);
  const box = useRef<HTMLElement>(null);
  const keys = (e: KeyboardEvent) => {
    const to = e.key === 'ArrowDown' ? stop + 1 : e.key === 'ArrowUp' ? stop - 1 : e.key === 'Home' ? 0 : e.key === 'End' ? bars.length - 1 : undefined;
    if (e.key === 'Escape' && shown !== undefined) { e.stopPropagation(); setShown(undefined); return; }
    if (to === undefined) return;
    e.preventDefault();
    box.current?.querySelectorAll<HTMLElement>('button')[Math.max(0, Math.min(bars.length - 1, to))]?.focus();
  };
  return (
    <nav ref={box} aria-label={t('chat-questions')} className="absolute end-4 top-1/2 z-10 flex max-h-full -translate-y-1/2 flex-col" data-question-bars onKeyDown={keys}
      onMouseLeave={() => setShown(undefined)} onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) { setShown(undefined); setAt(undefined); } }}>
      {bars.map((bar, i) => {
        const first = bar[0] as Question;
        return <div key={first.id} className="relative flex justify-end">
          <button type="button" tabIndex={i === stop ? 0 : -1} aria-current={i === here ? 'true' : undefined}
            aria-label={bar.length > 1 ? `${words(first)}, ${t('chat-questions-more', { count: bar.length - 1 })}` : words(first)}
            className="group/bar flex h-3.5 w-6 items-center justify-end rounded-xs" onMouseEnter={() => setShown(i)} onFocus={() => { setAt(i); setShown(i); }} onClick={() => reveal(first.id)}>
            <span aria-hidden className={`h-0.5 rounded-full transition-[width] group-hover/bar:w-5 group-hover/bar:bg-ink motion-reduce:transition-none ${i === here ? 'w-5 bg-accent' : 'w-3 bg-muted'}`} />
          </button>
          {shown === i && <div role="presentation" className="pointer-events-none absolute end-8 top-1/2 z-10 grid w-72 -translate-y-1/2 gap-1 rounded-m border border-line bg-surface-1 px-3 py-2 text-xs shadow-(--shadow)" data-question-card>
            <span className="line-clamp-2 break-words text-sm text-ink">{words(first)}</span>
            <span className="text-muted"><Facts items={items.current} q={first} />{bar.length > 1 && <> · {t('chat-questions-more', { count: bar.length - 1 })}</>}</span>
          </div>}
        </div>;
      })}
    </nav>
  );
});

/** The same questions as a list, where there is no room for the bars: a narrow pane and the phone. Newest at the bottom, as in the log. */
export function QuestionList({ items, list, reveal, older, onClose }: { items: readonly TranscriptItem[]; list: readonly Question[]; reveal: RevealLine; older?: OlderMessages; onClose: () => void }) {
  useLanguage();
  return <Dialog.Root open onOpenChange={(to) => { if (!to) onClose(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="kit-overlay" />
      <Dialog.Content className="kit-dialog w-[min(32rem,calc(100vw-1rem))] grid-cols-1 gap-3" data-question-list>
        <div className="flex items-center gap-2">
          <Dialog.Title className="kit-dialog__title flex-1">{t('chat-questions')}</Dialog.Title>
          <Dialog.Close className="ide-iconbtn pointer-coarse:size-11" aria-label={t('quota-details-close')}><Icon name="close" /></Dialog.Close>
        </div>
        {older && <button type="button" className="button justify-self-start px-3 py-1 text-xs pointer-coarse:min-h-11" onClick={older.load} disabled={older.state === 'loading'} aria-busy={older.state === 'loading'}>
          {t(older.state === 'loading' ? 'chat-older-loading' : older.state === 'failed' ? 'chat-older-failed' : 'chat-older')}
        </button>}
        {list.length === 0 ? <p className="muted m-0 text-sm">{t('chat-questions-none')}</p>
          : <ol className="m-0 grid max-h-[55dvh] list-none gap-1 overflow-y-auto p-0">
            {list.map((q) => <li key={q.id}>
              <button type="button" className="grid min-h-11 w-full gap-0.5 rounded-m px-3 py-2 text-start hover:bg-surface-2" onClick={() => { onClose(); reveal(q.id); }}>
                <span className="line-clamp-2 break-words text-sm text-ink">{words(q)}</span>
                <span className="text-xs text-muted"><Facts items={items} q={q} /></span>
              </button>
            </li>)}
          </ol>}
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
