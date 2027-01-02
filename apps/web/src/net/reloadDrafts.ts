// The open composers' drafts outlive the page, in this tab only: over a deliberate Reload from the update notice, and (F518531) over a page
// that goes away by itself. A phone throws the page away once the person is in another app, and the words they had typed with it.
import { clearReloadDrafts, KEY, OWNER, registerDraftReset } from './clearReloadDrafts';
export { clearReloadDrafts };

// t-13424: this tab can sign in as another person (or to another hub) between two visits: their drafts are forgotten then. Never put a
// session token in a draft.
export function setDraftOwner(hub: string, person: string): void {
  const identity = JSON.stringify([hub, person]);
  try {
    // A previous bundle may have saved words for an update before it knew about owner markers.
    const previous = sessionStorage.getItem(OWNER);
    if (previous === identity) return;
    if (previous !== null) clearReloadDrafts();
    sessionStorage.setItem(OWNER, identity);
  } catch { /* Storage is unavailable. */ }
}

export interface ImageBudget { left: number }
/** t-13424: one allowance for the images of every draft of the page. Base64 for 1.5 MiB takes 2 MiB of a typical 5 MiB tab. The open
 *  composers draw on it first, then the chats left, newest first. */
export const DRAFT_IMAGE_BYTES = 1536 * 1024;
/** What a draft's images come to in storage within `budget`: `{ images }`, `{ missingImages: true }` when they do not fit, or `{}`
 *  when there are none (components/draftImages.ts). */
export type DraftImages = (budget: ImageBudget) => object;

export const draftBusy = Symbol('draftBusy');
/** `leaving`: the page may be gone the next moment, so nobody waits for a send in flight: what it carries, or `draftBusy` to be left out. */
type Read = (leaving: boolean, budget: ImageBudget) => object | typeof draftBusy | undefined;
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

// t-13750: the draft of a chat the person left (they opened another agent), so that a reload of the page brings it back as the open
// chat's comes back. This tab only, at most LEFT_DRAFTS_MAX (the newest), none longer than LEFT_DRAFT_MAX_CHARS (never cut: kept whole or
// not at all), forgotten with the session as the others (`clearReloadDrafts`). An open composer's own draft goes before its left one.
// t-13424: its waiting images too, within what the open composers left of DRAFT_IMAGE_BYTES; the ones that do not fit are marked missing.
export const LEFT_DRAFTS_MAX = 10;
export const LEFT_DRAFT_MAX_CHARS = 100_000;
export interface LeftDraft {
  text: string;
  /** The key a message that was sent and never answered went under (F518530); dropped with its images. */
  key?: string;
  /** Images the draft had and could not keep (an earlier reload, or no room). */
  missingImages?: boolean;
  /** Its images are more than a reload can ever keep (they are not held, and the update notice names the chat). */
  imagesTooLarge?: boolean;
  /** How many bytes its images are, and what they come to in storage. */
  imageBytes?: number;
  images?: DraftImages;
}
const left = new Map<string, LeftDraft>();
/** Keeps (or with no value forgets) the draft of a composer that is not drawn now, under its reload key. In the stored record it is marked
 *  `left`, so the bound holds there too, over reloads: the newest LEFT_DRAFTS_MAX, and none at all when storage refuses them, before the
 *  open chats' drafts are ever given up (`write`). */
export function keepLeftDraft(key: string, value?: LeftDraft): void {
  left.delete(key);
  const something = !!value && (!!value.text || !!value.imageBytes || !!value.missingImages || !!value.imagesTooLarge);
  if (value && something && value.text.length <= LEFT_DRAFT_MAX_CHARS) {
    watch();
    left.set(key, value);
    while (left.size > LEFT_DRAFTS_MAX) left.delete(left.keys().next().value as string);
  }
  draftMoved();
}
/** Read once when choosing a pane. A composer not opened since a reload still owns its saved words. */
export function savedPromptKeys(): Set<string> {
  try { return new Set(Object.keys(stored()).filter(key => key.startsWith('prompt:'))); }
  catch { return new Set(); }
}

/** A zero image budget checks presence without copying a picture. */
export function hasPromptDraft(agent: string, saved: ReadonlySet<string>): boolean {
  const key = `prompt:${agent}`;
  return saved.has(key) || left.has(key) || open.get(key)?.(false, { left: 0 }) !== undefined;
}

const leftNotOpen = () => [...left].filter(([key]) => !open.has(key));
const isObject = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object';
const isLeft = (value: unknown) => isObject(value) && value.left === true;

/** A left draft as stored: its images within `budget`, and without its key once they are missing. */
function leftRecord(draft: LeftDraft, budget: ImageBudget): object {
  const pictures = draft.images && draft.imageBytes ? draft.images(budget) : {};
  const missing = !!draft.missingImages || 'missingImages' in pictures;
  return { text: draft.text, ...(!missing && draft.key && { key: draft.key }), ...pictures, ...(missing && { missingImages: true }), left: true };
}

// A task's own words (a new one, an edit, the note of a finish): held in memory while the page lives (`kept` below), in the tab's record while
// it is away. The first question for a kept draft takes them out of the record again, so there is one copy at any time.
export const TASK_DRAFTS_MAX = 10;
const isTask = (key: string) => key.startsWith('["task-editor",') || key.startsWith('["task-note",');
/** A task's draft whose form was closed: given up last of all when storage refuses, before the open chats' words. */
const isClosedTask = (key: string, value: unknown) => isTask(key) && isObject(value) && value.closed === true;
let adopted = false;
function adopt(): void {
  if (adopted) return;
  adopted = true;
  try {
    const record = stored();
    const tasks = Object.keys(record).filter(isTask);
    if (!tasks.length) return;
    // From here on memory alone has them, so the page's going away has to be heard, whoever asked first.
    watch();
    for (const key of tasks) {
      if (isObject(record[key])) kept.set(key, record[key]);
      delete record[key];
    }
    storedWrites++;
    if (Object.keys(record).length === 0) sessionStorage.removeItem(KEY); else sessionStorage.setItem(KEY, JSON.stringify(record));
  } catch { /* Storage is unavailable: nothing was kept. */ }
}

/** What would be stored now: the open composers first draw on the image allowance, then the chats left, newest first. In the record the
 *  left ones come first, newest last. */
function collect(leaving: boolean): { entries: [string, unknown][]; budget: ImageBudget } {
  const budget = { left: DRAFT_IMAGE_BYTES };
  const opened = [...open].map(([key, read]) => {
    // A window that goes away cannot ask: a composer that cannot say what it holds does not take the other drafts with it.
    try { return [key, read(leaving, budget)] as [string, unknown]; } catch (error) { if (!leaving) throw error; return [key, undefined] as [string, unknown]; }
  });
  const lefts = leftNotOpen().reverse().map(([key, draft]) => [key, leftRecord(draft, budget)] as [string, unknown]).reverse();
  const tasks = [...kept].filter(([key, value]) => isTask(key) && !open.has(key) && isObject(value)).slice(-TASK_DRAFTS_MAX)
    .map(([key, value]) => [key, { ...(value as object), closed: true }] as [string, unknown]);
  return { entries: [...tasks, ...lefts, ...opened], budget };
}

/** The decoded bytes of a stored draft's images; anything that is not a list of `{ data }` strings counts as none. */
function storedImageBytes(value: unknown): number {
  if (!isObject(value) || !Array.isArray(value.images)) return 0;
  let bytes = 0;
  for (const item of value.images as unknown[]) {
    const data = isObject(item) && typeof item.data === 'string' ? item.data : '';
    bytes += Math.max(0, Math.floor((data.length * 3) / 4) - (data.endsWith('==') ? 2 : data.endsWith('=') ? 1 : 0));
  }
  return bytes;
}

/** agent-305: drafts stored by an earlier page (chats not opened since) draw on what this page's own drafts left of the allowance, newest
 *  first, so the record never holds more than DRAFT_IMAGE_BYTES of images over reloads. Their keys over it, oldest first; with `apply`
 *  they are kept without their images (and without their key) in `record`. A key this page holds itself counts once, as its own. */
function fitEarlier(sizes: readonly (readonly [string, number])[], mine: ReadonlySet<string>, budget: ImageBudget): string[] {
  const over: string[] = [];
  for (const [key, bytes] of [...sizes].reverse()) {
    if (mine.has(key) || !bytes) continue;
    if (bytes > budget.left) over.push(key);
    else budget.left -= bytes;
  }
  return over.reverse();
}
const sizesOf = (record: Record<string, unknown>) => Object.keys(record).map((key) => [key, storedImageBytes(record[key])] as const);
/** `fitEarlier` applied to a record about to be written. */
function fitEarlierIn(record: Record<string, unknown>, mine: ReadonlySet<string>, budget: ImageBudget): void {
  for (const key of fitEarlier(sizesOf(record), mine, budget)) record[key] = withoutImages(record[key]);
}

// agent-305: the notice asks `leftImagesNotKept` at every draw and every key; the stored record (up to 2 MiB) is parsed for it only after
// this tab's storage was written (only this page writes it: session storage is the tab's own).
let storedWrites = 0;
let storedSizesSeen: { at: number; sizes: (readonly [string, number])[] } | undefined;
function storedSizes(): (readonly [string, number])[] {
  if (storedSizesSeen?.at === storedWrites) return storedSizesSeen.sizes;
  const sizes = sizesOf(stored()).filter(([, bytes]) => bytes > 0);
  storedSizesSeen = { at: storedWrites, sizes };
  return sizes;
}

/** t-13424, agent-305: the chats left whose images would not be kept by a reload now (with what the open composers take first). The
 *  update notice names them before Reload is pressed. */
export function leftImagesNotKept(): string[] {
  const budget = { left: DRAFT_IMAGE_BYTES };
  for (const [, read] of open) {
    try { read(false, budget); } catch { /* A composer that cannot say counts for nothing here. */ }
  }
  const out: string[] = [];
  for (const [key, draft] of leftNotOpen().reverse()) {
    if (draft.imagesTooLarge) { out.push(key); continue; }
    if (!draft.imageBytes) continue;
    if (draft.imageBytes > budget.left) out.push(key);
    else budget.left -= draft.imageBytes;
  }
  let earlier: string[] = [];
  try {
    earlier = fitEarlier(storedSizes(), new Set([...open.keys(), ...left.keys()]), budget).filter((key) => key.startsWith('prompt:'));
  } catch { /* Storage is unavailable: nothing earlier to name. */ }
  return [...earlier, ...out.reverse()];
}

/** A draft's images given up: it says they are missing, and loses the key of the message they went with. */
function withoutImages(value: unknown): unknown {
  if (!isObject(value) || !('images' in value)) return value;
  const { images: _images, key: _key, ...rest } = value;
  return { ...rest, missingImages: true };
}

/** Writes the record: its left drafts bounded to the newest LEFT_DRAFTS_MAX (the record keeps the order they were kept in). When storage
 *  refuses, it gives up, step by step: the left chats' images, the left chats' drafts, the open chats' images, then the closed task
 *  drafts, so the open chats' words are never the price. Throws when even that is refused. */
function write(next: Record<string, unknown>, pressed = false): 'images' | undefined {
  const lefts = Object.keys(next).filter((key) => isLeft(next[key]));
  for (const key of lefts.slice(0, Math.max(0, lefts.length - LEFT_DRAFTS_MAX))) delete next[key];
  const put = (record: Record<string, unknown>) => {
    storedWrites++;
    if (Object.keys(record).length === 0) sessionStorage.removeItem(KEY);
    else sessionStorage.setItem(KEY, JSON.stringify(record));
  };
  const map = (record: Record<string, unknown>, change: (value: unknown, key: string) => unknown) =>
    Object.fromEntries(Object.entries(record).flatMap(([key, value]) => {
      const changed = change(value, key);
      return changed === undefined ? [] : [[key, changed]];
    }));
  const steps = [
    next,
    map(next, (value) => isLeft(value) ? withoutImages(value) : value),
    map(next, (value) => isLeft(value) ? undefined : value),
    map(next, (value) => isLeft(value) ? undefined : withoutImages(value)),
    map(next, (value, key) => isLeft(value) || isClosedTask(key, value) ? undefined : withoutImages(value)),
  ];
  let refused: unknown;
  for (const step of steps.slice(0, pressed ? 3 : 5)) {
    try { put(step); return; } catch (e) { refused = e; }
  }
  if (pressed) {
    // agent-305: a pressed Reload does not give up an open chat's images; it says so ('images') when that alone would let the drafts be
    // stored, and leaves the storage as it was before the press either way, so a cancelled Reload leaves no copy to come back later.
    const was = sessionStorage.getItem(KEY);
    put(steps[3] ?? next);
    if (was === null) sessionStorage.removeItem(KEY); else sessionStorage.setItem(KEY, was);
    storedWrites++;
    return 'images';
  }
  throw refused;
}
/** Puts `value` last in `next`, so the newest come last. */
const putLast = (next: Record<string, unknown>, key: string, value: unknown) => { delete next[key]; next[key] = value; };

/** Before the update notice's Reload: `busy` while a message is on its way, `images` while an open composer's waiting images would not be
 *  kept (its reader says `imagesNotKept`; images lost in an earlier reload do not hold it, nor do a left chat's: the notice names those
 *  before, see `leftImagesNotKept`), and also when storage would take the drafts only without an open chat's images; `unavailable` when it
 *  refuses even that. Either way the storage is left as it was. A left chat's images given up by a refusal here are said on its return. */
export function saveReloadDrafts(): 'busy' | 'images' | 'unavailable' | undefined {
  const { entries, budget } = collect(false);
  if (entries.some(([, value]) => value === draftBusy)) return 'busy';
  if (entries.some(([key, value]) => open.has(key) && isObject(value) && value.imagesNotKept === true)) return 'images';
  if (!entries.some(([, value]) => value !== undefined)) return;
  try {
    const next = Object.assign(Object.create(null), stored()) as Record<string, unknown>;
    for (const [key, value] of entries) putLast(next, key, value);
    fitEarlierIn(next, new Set(entries.map(([key]) => key)), budget);
    return write(next, true);
  } catch { return 'unavailable'; }
}

/** What the tab's record held before the window was first drawn, and how often drafts had been forgotten by then. */
export interface DraftsAtStart { record: string | null; cleared: number }
export function draftsAtStart(): DraftsAtStart | undefined {
  try { return { record: sessionStorage.getItem(KEY), cleared }; } catch { return; }
}
/** t-19513: a first draw that failed had already taken drafts from the record: put back, for the next try of React's or for the reload. */
export function putBackDrafts(start: DraftsAtStart): void {
  if (start.cleared !== cleared) return;
  try {
    const next = Object.assign(Object.create(null), JSON.parse(start.record ?? '{}'), stored()) as Record<string, unknown>;
    if (Object.keys(next).length) { sessionStorage.setItem(KEY, JSON.stringify(next)); storedWrites++; }
  } catch { /* Storage is unavailable. */ }
}
/** t-19513: an error is about to take the window away, with its composers. What they hold, read while they are there; it changes nothing,
 *  since React draws the window once more and may keep it. `storeHeldDrafts` stores it once the window is really gone, for the reload. */
export type HeldDrafts = ReturnType<typeof collect>;
export function readHeldDrafts(): HeldDrafts | undefined {
  // Never throws: it is asked for while the net of the window is drawn.
  try { return collect(true); } catch { return; }
}
export function storeHeldDrafts({ entries, budget }: HeldDrafts): void {
  try {
    const next = Object.assign(Object.create(null), stored()) as Record<string, unknown>;
    for (const [key, value] of entries) if (value !== undefined && value !== draftBusy) putLast(next, key, value);
    fitEarlierIn(next, new Set(entries.map(([key]) => key)), budget);
    write(next);
    // Put back when a hidden window is seen again: what is stored now.
    if (before) before = { was: sessionStorage.getItem(KEY) };
  } catch { /* Storage is unavailable. */ }
}

// A post whose answer was interrupted might already be in history. Keep it separate from editable drafts,
// bounded and forgotten like the other left texts. Ignore this page's temporary copy while hidden.
export function interruptedPosts(place: string): { key: string; to: string; body: string }[] {
  try {
    const record = before ? JSON.parse(before.was ?? '{}') as Record<string, unknown> : stored();
    return Object.entries(record).flatMap(([key, v]) =>
      key.startsWith(`team-check:${place}:`) && isObject(v) && typeof v.body === 'string' && typeof v.to === 'string'
        ? [{ key, to: v.to, body: v.body }] : []);
  } catch { return []; }
}

export function takeReloadDraft(key: string): unknown {
  try {
    const drafts = stored();
    if (!Object.hasOwn(drafts, key)) return;
    const value = drafts[key];
    delete drafts[key];
    storedWrites++;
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
  adopt();
  try {
    before ??= { was: sessionStorage.getItem(KEY) };
    const next = Object.assign(Object.create(null), JSON.parse(before.was ?? '{}')) as Record<string, unknown>;
    // This page holds every task's words itself: a copy left by a press of Reload that did not go through never comes back.
    for (const key of Object.keys(next)) if (isTask(key)) delete next[key];
    const { entries, budget } = collect(true);
    for (const [key, value] of entries) {
      if (value !== undefined && value !== draftBusy) putLast(next, key, value);
    }
    fitEarlierIn(next, new Set(entries.map(([key]) => key)), budget);
    write(next);
  } catch { /* Storage is unavailable: the words live as long as the page. */ }
}

function stay(): void {
  if (!before) return;
  const { was } = before;
  before = undefined;
  storedWrites++;
  try { if (was === null) sessionStorage.removeItem(KEY); else sessionStorage.setItem(KEY, was); } catch { /* As above. */ }
}

function watch(): void {
  if (watching) return;
  watching = true;
  document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'hidden') leave(); else stay(); });
  window.addEventListener('pagehide', leave);
  window.addEventListener('pageshow', stay);
}

const movedListeners = new Set<() => void>();
/** Called on every move of a draft (the update notice reads `leftImagesNotKept` again). */
export function onDraftMoved(listener: () => void): () => void { movedListeners.add(listener); return () => { movedListeners.delete(listener); }; }

/** A composer's words or its send changed: said again to the copy when the window is hidden, so a message that was answered meanwhile does
 *  not come back as unsent. */
export function draftMoved(): void {
  if (before) leave();
  for (const listener of [...movedListeners]) listener();
}

registerDraftReset(() => {
  open.clear();
  if (before) before = { was: null };
  kept.clear();
  left.clear();
  adopted = false;
  cleared++;
  storedWrites++;
  return () => { for (const listener of [...movedListeners]) listener(); };
});

// F518903: drafts of composers that are not drawn now (Team chat's, by place and room), in memory only: a person who only looked at another
// tab finds theirs again. Forgotten with the rest above (sign-out, Lock, a refused sign-in, another owner), and by their composer once sent.
const kept = new Map<string, unknown>();
/** How many times the drafts were forgotten. A composer drawn before the last time keeps nothing more (its unmount and a late answer come
 *  after a sign-out, Lock or refused token clears, and the next person must not read them). */
let cleared = 0;
export function draftsCleared(): number { return cleared; }
export function keepDraft(key: string, value: unknown): void {
  adopt();
  // Kept again is the newest.
  kept.delete(key);
  if (value !== undefined) kept.set(key, value);
  if (isTask(key)) { watch(); draftMoved(); }
}
export function keptDraft(key: string): unknown { adopt(); return kept.get(key); }
export function takeKeptDraft(key: string): unknown { adopt(); const value = kept.get(key); kept.delete(key); return value; }

/** Read at the press of Reload. Only window-local forms count, never a chat's or a task's words, which the reload will keep. */
export function hasUnsavedForm(): boolean {
  for (const key of kept.keys()) {
    if (key.startsWith('open-form:') || key === 'project-folder') return true;
  }
  return false;
}
