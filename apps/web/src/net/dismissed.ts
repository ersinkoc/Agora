// Closed agents stay in the list until the owner clears them. Where the hub keeps its record the clearing is the person's own: remembered
// in this browser and, through `readMarks.ts` (t-13484), in their other windows. A failure to store it only means the agents come back next
// visit.
import { readMarks } from './readMarks';

const KEY = 'agora.dismissed';
const listeners = new Set<() => void>();
const stored = (): Set<string> => {
  try { const v = JSON.parse(window.localStorage.getItem(KEY) ?? '[]'); return new Set<string>(Array.isArray(v) ? v.filter((x) => typeof x === 'string') : []); } catch { return new Set<string>(); }
};
let ids: ReadonlySet<string> = stored();
// With what the person cleared elsewhere, held apart: it is theirs, and not of whoever signs in to this browser next.
let all: ReadonlySet<string> = new Set([...ids, ...readMarks.cleared()]);
const changed = () => {
  const next = new Set([...ids, ...readMarks.cleared()]);
  if (next.size === all.size && [...next].every((id) => all.has(id))) return;
  all = next;
  listeners.forEach((l) => l());
};
readMarks.subscribe(changed);
// F519015's shape: another window of this browser clears agents too. This one follows it, and a clearing here adds to what is stored
// now rather than writing back the set it loaded, which would bring the other window's agents back.
if (typeof window !== 'undefined') {
  window.addEventListener('storage', (e) => {
    if (e.key !== KEY && e.key !== null) return;
    ids = new Set([...ids, ...stored()]);
    changed();
  });
}
export const dismissedIds = () => all;
export const subscribeDismissed = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };
export function dismiss(more: readonly string[]) {
  const next = new Set([...stored(), ...ids]);
  more.forEach((id) => next.add(id));
  ids = next;
  try { window.localStorage.setItem(KEY, JSON.stringify([...next].slice(-500))); } catch { /* holds for this visit */ }
  changed();
  readMarks.add('cleared', more);
}
