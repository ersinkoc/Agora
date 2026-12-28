import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type RefObject } from 'react';
import { t } from '../i18n';
import { useLanguage } from '../useLanguage';
import { chatFinder, currentHit, stepHit, type FindHit } from '../net/chatFind';
import type { TranscriptItem } from '../net/transcript';
import { chatMarks, markRanges, marksSupported } from './chatMarks';
import { Icon } from './Icon';

/** Takes the reader to an entry: draws it first when it is held but not drawn, and brings `within` into sight when the entry is long. */
export type RevealLine = (id: string, within?: (entry: HTMLElement) => Range | undefined) => void;
/** The page before the oldest message held, where there is one: `state` as the log's own "Show older" says it. */
export interface OlderMessages { state: 'more' | 'loading' | 'failed'; load: () => void }

// Typing goes to a match only once it rests: one that is not drawn yet can take a second to draw.
const REST_MS = 200;
const MAX_MARKS = 2000;
// While an answer grows its marks follow at this pace, not with every piece.
const MARK_MS = 150;
/** The id of a drawn message's item, as `transcript` gives it. */
export const itemIdOf = (entry: HTMLElement): string => `${entry.hasAttribute('data-user-message') ? 'u' : 'r'}${entry.dataset.line}`;
const entryOf = (n: Node): HTMLElement | null => (n instanceof Element ? n : n.parentElement)?.closest<HTMLElement>('[data-line]') ?? null;

/** The place in `items` of the last message the reader has in sight; undefined when none is. */
function readerAt(log: HTMLElement | null, items: readonly TranscriptItem[]): number | undefined {
  if (!log) return undefined;
  const bottom = log.getBoundingClientRect().bottom;
  const drawn = log.querySelectorAll<HTMLElement>('[data-line]');
  let lo = 0, hi = drawn.length;
  while (lo < hi) { const mid = (lo + hi) >>> 1; if ((drawn[mid] as HTMLElement).getBoundingClientRect().top < bottom) lo = mid + 1; else hi = mid; }
  const entry = drawn[lo - 1];
  const id = entry && itemIdOf(entry);
  const at = id === undefined ? -1 : items.findIndex((i) => i.id === id);
  return at < 0 ? undefined : at;
}

/** Search in a conversation, in place (t-16198): over the questions and answers this window holds, drawn or not. The log is never drawn
 *  again for it: the matches are marks the browser lays over the text, and what is typed stays in here. Older messages are read only when
 *  "Search older messages" is pressed. Enter goes to the next match, Shift+Enter to the one before, Escape closes. */
export function ChatSearch({ items, log, reveal, older, onClose }: { items: readonly TranscriptItem[]; log: RefObject<HTMLElement | null>; reveal: RevealLine; older?: OlderMessages; onClose: () => void }) {
  useLanguage();
  const [query, setQuery] = useState('');
  const [current, setCurrent] = useState<string>();
  const field = useRef<HTMLInputElement>(null);
  const from = useRef<number>(undefined);
  const [find] = useState(chatFinder);
  const hits = useMemo(() => find(items, query), [find, items, query]);
  const at = currentHit(hits, current, from.current);
  const now = hits[at]?.id;
  // The match the reader is on stays theirs when messages arrive.
  useEffect(() => { if (now !== current) setCurrent(now); }, [now, current]);
  useEffect(() => { field.current?.focus({ preventScroll: true }); }, []);

  const term = query.trim();
  const latest = useRef<{ hits: readonly FindHit[]; term: string; now?: string }>({ hits, term, now });
  latest.current = { hits, term, now };
  const [marks] = useState(chatMarks);
  const found = useRef(new Map<HTMLElement, { term: string; ranges: Range[] }>());
  const framed = useRef<HTMLElement>(undefined);
  const rangesIn = useCallback((el: HTMLElement): Range[] => {
    const had = found.current.get(el);
    if (had?.term === latest.current.term) return had.ranges;
    const ranges = markRanges(el, latest.current.term);
    found.current.set(el, { term: latest.current.term, ranges });
    return ranges;
  }, []);
  const mark = useCallback(() => {
    const { hits: all, now: on } = latest.current;
    const ids = new Set(all.map((h) => h.id));
    const ranges: Range[] = [];
    let mine: Range[] = [];
    let frame: HTMLElement | undefined;
    // The newest first: with more matches than can be marked, the ones the reader most likely sees are.
    for (const el of all.length ? [...(log.current?.querySelectorAll<HTMLElement>('[data-line]') ?? [])].reverse() : []) {
      const id = itemIdOf(el);
      if (!ids.has(id) || (ranges.length >= MAX_MARKS && id !== on)) continue;
      const here = rangesIn(el);
      ranges.push(...here);
      // A match that is not in what is drawn (a link's address), or a browser that marks nothing: the message has a frame instead.
      if (id === on) { mine = here; if (here.length === 0 || !marksSupported()) frame = el; }
    }
    marks.set(ranges, mine);
    if (framed.current !== frame) { framed.current?.removeAttribute('data-found'); frame?.setAttribute('data-found', ''); framed.current = frame; }
  }, [log, marks, rangesIn]);
  useLayoutEffect(mark, [mark, now, term]);
  // What is drawn changes on its own too: an answer grows, older messages are drawn, a code block gets its colours.
  useEffect(() => {
    const root = log.current;
    if (!root || typeof MutationObserver === 'undefined') return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const watch = new MutationObserver((all) => {
      if (!latest.current.term) return;
      for (const m of all) { const el = entryOf(m.target); if (el) found.current.delete(el); }
      timer ??= setTimeout(() => { timer = undefined; for (const el of found.current.keys()) if (!el.isConnected) found.current.delete(el); mark(); }, MARK_MS);
    });
    watch.observe(root, { childList: true, subtree: true, characterData: true });
    return () => { watch.disconnect(); clearTimeout(timer); };
  }, [log, mark]);
  useEffect(() => () => { marks.clear(); framed.current?.removeAttribute('data-found'); }, [marks]);

  const go = useCallback((id: string | undefined) => { if (id !== undefined) reveal(id, (el) => rangesIn(el)[0]); }, [reveal, rangesIn]);
  const goNow = useRef(go); goNow.current = go;
  const typed = (value: string) => { from.current = readerAt(log.current, items); setQuery(value); };
  useEffect(() => {
    if (!term) return;
    const timer = setTimeout(() => goNow.current(latest.current.now), REST_MS);
    return () => clearTimeout(timer);
  }, [term]);
  const step = (by: 1 | -1) => { const id = hits[stepHit(at, by, hits.length)]?.id; setCurrent(id); go(id); };

  const button = 'ide-iconbtn pointer-coarse:size-11';
  return (
    <div role="search" className="flex flex-none flex-wrap items-center gap-x-1 gap-y-1.5 border-b border-line bg-surface-1 px-3 py-1.5" data-chat-search
      onKeyDown={(e) => { if (e.key === 'Escape' && !e.nativeEvent.isComposing) { e.preventDefault(); e.stopPropagation(); onClose(); } }}>
      <label className="flex min-w-40 flex-1 items-center gap-2 rounded-m border border-line bg-surface-0 px-2.5 text-muted focus-within:border-accent">
        <Icon name="search" className="size-3.5 flex-none" />
        <input ref={field} type="search" value={query} aria-label={t('chat-find')} placeholder={t('chat-find')} className="min-w-0 flex-1 border-0! bg-transparent! p-0! py-1! text-sm text-ink outline-none! [&::-webkit-search-cancel-button]:hidden"
          onChange={(e) => typed(e.target.value)}
          onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing && e.keyCode !== 229) { e.preventDefault(); step(e.shiftKey ? -1 : 1); } }} />
        <span role="status" className="flex-none text-xs tabular-nums" data-chat-search-count>{term && (hits.length ? t('chat-find-at', { used: at + 1, total: hits.length }) : t('chat-no-match'))}</span>
      </label>
      <button type="button" className={button} disabled={hits.length === 0} onClick={() => step(-1)} aria-label={t('chat-find-previous')} title={t('chat-find-previous')}><Icon name="chevron" className="size-4 -rotate-90" /></button>
      <button type="button" className={button} disabled={hits.length === 0} onClick={() => step(1)} aria-label={t('chat-find-next')} title={t('chat-find-next')}><Icon name="chevron" className="size-4 rotate-90" /></button>
      <button type="button" className={button} onClick={onClose} aria-label={t('chat-find-close')} title={t('chat-find-close')}><Icon name="close" className="size-4" /></button>
      {term && older && <button type="button" className="button px-2.5 py-1 text-xs pointer-coarse:min-h-11" onClick={older.load} disabled={older.state === 'loading'} aria-busy={older.state === 'loading'} data-chat-search-older>
        {t(older.state === 'loading' ? 'chat-older-loading' : older.state === 'failed' ? 'chat-older-failed' : 'chat-find-older')}
      </button>}
    </div>
  );
}
