// The open composers' drafts outlive the page, in this tab only: over a deliberate Reload from the update notice, and (F518531) over a page
// that goes away by itself. A phone throws the page away once the person is in another app, and the words they had typed with it.
const KEY = 'agora.reloadDrafts.v1';
export const draftBusy = Symbol('draftBusy');
/** `leaving`: the page may be gone the next moment, so nobody waits for a send in flight: what it carries, or `draftBusy` to be left out. */
type Read = (leaving?: boolean) => object | typeof draftBusy | undefined;
const open = new Map<string, Read>();

export function registerReloadDraft(key: string, read: Read): () => void {
  watch();
  open.set(key, read);
  return () => { if (open.get(key) === read) open.delete(key); };
}

function stored(): Record<string, unknown> {
  const value: unknown = JSON.parse(sessionStorage.getItem(KEY) ?? '{}');
  return value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};
}

export function saveReloadDrafts(): 'busy' | 'unavailable' | undefined {
  const entries = [...open].map(([key, read]) => [key, read()] as const);
  if (entries.some(([, value]) => value === draftBusy)) return 'busy';
  if (!entries.some(([, value]) => value !== undefined)) return;
  try {
    const next = Object.assign(Object.create(null), stored());
    for (const [key, value] of entries) next[key] = value;
    sessionStorage.setItem(KEY, JSON.stringify(next));
  } catch { return 'unavailable'; }
}

export function takeReloadDraft(key: string): unknown {
  try {
    const drafts = stored();
    if (!Object.hasOwn(drafts, key)) return;
    const value = drafts[key];
    delete drafts[key];
    if (Object.keys(drafts).length === 0) sessionStorage.removeItem(KEY);
    else sessionStorage.setItem(KEY, JSON.stringify(drafts));
    return value;
  } catch { return; }
}

// What was stored when the window was hidden, while it is: put back once the window is seen again, since the composers still have their
// words and a copy would come back later as an old draft.
let before: { was: string | null } | undefined;
let watching = false;

function leave(): void {
  try {
    before ??= { was: sessionStorage.getItem(KEY) };
    const next = Object.assign(Object.create(null), JSON.parse(before.was ?? '{}')) as Record<string, unknown>;
    for (const [key, read] of open) {
      const value = read(true);
      if (value !== undefined && value !== draftBusy) next[key] = value;
    }
    if (Object.keys(next).length === 0) sessionStorage.removeItem(KEY);
    else sessionStorage.setItem(KEY, JSON.stringify(next));
  } catch { /* Storage is unavailable: the words live as long as the page. */ }
}

function stay(): void {
  if (!before) return;
  const { was } = before;
  before = undefined;
  try { if (was === null) sessionStorage.removeItem(KEY); else sessionStorage.setItem(KEY, was); } catch { /* As above. */ }
}

function watch(): void {
  if (watching) return;
  watching = true;
  document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'hidden') leave(); else stay(); });
  window.addEventListener('pagehide', leave);
  window.addEventListener('pageshow', stay);
}

/** A composer's words or its send changed: said again to the copy when the window is hidden, so a message that was answered meanwhile does
 *  not come back as unsent. */
export function draftMoved(): void {
  if (before) leave();
}

export function clearReloadDrafts(): void {
  if (before) before = { was: null };
  kept.clear();
  cleared++;
  try { sessionStorage.removeItem(KEY); } catch { /* Storage is unavailable. */ }
}

// F518903: drafts of composers that are not drawn now (Team chat's, by place and room), in memory only: a person who only looked at another
// tab finds theirs again. Forgotten with the rest above (sign-out, Lock, a refused sign-in), and by their composer once sent.
const kept = new Map<string, unknown>();
/** How many times the drafts were forgotten. A composer drawn before the last time keeps nothing more (its unmount and a late answer come
 *  after a sign-out, Lock or refused token clears, and the next person must not read them). */
let cleared = 0;
export function draftsCleared(): number { return cleared; }
export function keepDraft(key: string, value: unknown): void { if (value === undefined) kept.delete(key); else kept.set(key, value); }
export function keptDraft(key: string): unknown { return kept.get(key); }
export function takeKeptDraft(key: string): unknown { const value = kept.get(key); kept.delete(key); return value; }
