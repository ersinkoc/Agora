import { useCallback, useRef, useSyncExternalStore } from 'react';
import { t } from '../i18n';

// The activity strip of a rich card: one sample a second for the last 60 seconds. Each card has its own store entry and its own
// listeners, so a tick redraws that strip and never the list. The one timer runs only while a strip is on screen.
// A card scrolled out of a virtualised list keeps its samples for a minute; when it comes back the seconds it was away are unknown
// (null), never idle: the strip does not claim what it did not watch.
export type Sample = 0 | 1 | null;
const seconds = 60;
interface Entry { samples: Sample[]; working: () => boolean; listeners: Set<() => void>; snapshot: readonly Sample[]; left?: number; expiry?: ReturnType<typeof setTimeout> }
const entries = new Map<string, Entry>();
let timer: ReturnType<typeof setInterval> | undefined;

const push = (entry: Entry, ...more: Sample[]) => {
  entry.samples = [...entry.samples, ...more].slice(-seconds);
  entry.snapshot = entry.samples;
};

function tick() {
  for (const entry of entries.values()) {
    if (!entry.listeners.size) continue;
    push(entry, entry.working() ? 1 : 0);
    entry.listeners.forEach(listen => listen());
  }
}

const watched = () => [...entries.values()].some(entry => entry.listeners.size);

function subscribe(id: string, listen: () => void, working: () => boolean) {
  const entry = entries.get(id) ?? { samples: [], working, listeners: new Set(), snapshot: [] };
  entry.working = working;
  clearTimeout(entry.expiry);
  if (entry.left !== undefined && !entry.listeners.size) {
    const away = Math.min(seconds, Math.floor((Date.now() - entry.left) / 1000));
    if (away > 0 && entry.samples.length) { push(entry, ...Array<Sample>(away).fill(null)); }
  }
  entry.left = undefined;
  entries.set(id, entry);
  entry.listeners.add(listen);
  timer ??= setInterval(tick, 1000);
  return () => {
    entry.listeners.delete(listen);
    if (entry.listeners.size) return;
    entry.left = Date.now();
    entry.expiry = setTimeout(() => { if (!entry.listeners.size) entries.delete(id); }, seconds * 1000);
    if (!watched() && timer) { clearInterval(timer); timer = undefined; }
  };
}

/** What the strip has seen so far, oldest first. `working` is what the card knows now; the next tick takes it. */
export function useActivity(id: string, working: boolean): readonly Sample[] {
  const now = useRef(working);
  now.current = working;
  const listen = useCallback((onChange: () => void) => subscribe(id, onChange, () => now.current), [id]);
  return useSyncExternalStore(listen, () => entries.get(id)?.snapshot ?? empty, () => empty);
}
const empty: readonly Sample[] = [];

export function ActivityStrip({ id, working, inline = false }: { id: string; working: boolean; inline?: boolean }) {
  const samples = useActivity(id, working);
  const seen = samples.filter(s => s !== null);
  const busy = seen.reduce<number>((sum, s) => sum + s, 0);
  const label = seen.length ? t('card-activity', { count: busy, total: seen.length }) : t('card-activity-empty');
  const x = (i: number) => i * 2; // a young strip fills from the left, so it reads as a timeline that has only just begun
  return <span className={`${inline ? '' : 'card-line '}card-activity`} data-activity role="img" aria-label={label} title={label}>
    <svg className="strip-bars" viewBox={`0 0 ${seconds * 2} 8`} preserveAspectRatio="none" aria-hidden="true" focusable="false">
      <line data-track x1="0" x2={seconds * 2} y1="7.5" y2="7.5" />
      {samples.map((s, i) => s === null ? null : s ? <rect key={i} data-busy x={x(i)} y="1" width="1.5" height="6" rx="0.5" /> : <rect key={i} x={x(i)} y="6" width="1.5" height="1" />)}
    </svg>
  </span>;
}
