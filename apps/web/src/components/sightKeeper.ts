// Keeps the row a person looks at in its place while a windowed list draws parts and learns how high they really are (t-18060).
// What the observers of one frame ask for is done together at the start of the next one, for all lists in the scrolled view: note where
// the first row in sight stands, change, and put it back there, all before that frame is painted: by scrolling, or, while the view glides,
// by a margin that becomes a scroll once it rests.
import { Component } from 'react';
import { flushSync } from 'react-dom';

type Change = { list: object; run: () => void };
const waiting = new WeakMap<HTMLElement, Change[]>();
const place = (viewport: HTMLElement, row: Element) => row.getBoundingClientRect().top - viewport.getBoundingClientRect().top + viewport.scrollTop;
const endOf = (viewport: HTMLElement) => viewport.scrollHeight - viewport.clientHeight;

function firstInSight(viewport: HTMLElement): { row: Element; at: number } | undefined {
  const top = viewport.scrollTop, end = top + viewport.clientHeight;
  for (const row of viewport.querySelectorAll('li[aria-posinset]')) {
    const at = place(viewport, row);
    if (at >= top) return at < end ? { row, at } : undefined;
  }
  return undefined;
}

/** Milliseconds without a step after which a glide is over, where the browser does not say so (`scrollend`). Two frames more, since a busy
 *  page hears of a step late: it comes before the callbacks of its frame. */
export const RESTS_MS = 150;

/** What a view owes while it glides: its content stands `by` px higher than it should (a margin on its first child), and once the view
 *  rests it scrolls by as much. A place written during a glide ends it early in WebKit, so the wheel went less far than it was turned.
 *  `tail` is held `room` px longer meanwhile: with the end of the list above the view, the browser pulls the view there, and that ends the
 *  glide too. `end` is the press of the End key this glide comes from. */
interface Motion { gliding: boolean; written: number | undefined; by: number; on: HTMLElement | undefined; margin: number; inline: string; tail: HTMLElement | undefined; room: number; end: Event | undefined }
const motions = new WeakMap<HTMLElement, Motion>();

function motionOf(viewport: HTMLElement): Motion {
  const known = motions.get(viewport);
  if (known) return known;
  const motion: Motion = { gliding: false, written: undefined, by: 0, on: undefined, margin: 0, inline: '', tail: undefined, room: 0, end: undefined };
  motions.set(viewport, motion);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let steps = 0;
  const rest = () => {
    clearTimeout(timer); steps++; motion.gliding = false;
    // The browser went to where the end was when the key went down; the parts drawn on the way moved it.
    const toEnd = motion.end !== undefined && !motion.end.defaultPrevented;
    motion.end = undefined;
    if (motion.by !== 0 || motion.room !== 0 || toEnd) still(viewport, () => { pay(viewport, motion); if (toEnd) write(viewport, motion, endOf(viewport)); });
  };
  viewport.addEventListener('scroll', () => {
    if (motion.written !== undefined && Math.abs(viewport.scrollTop - motion.written) < 1) { motion.written = undefined; return; } // our own step
    motion.written = undefined;
    motion.gliding = true;
    clearTimeout(timer);
    const step = ++steps, same = (then: () => void) => () => { if (steps === step) then(); };
    timer = setTimeout(same(() => requestAnimationFrame(same(() => requestAnimationFrame(same(rest))))), RESTS_MS);
  }, { passive: true });
  viewport.addEventListener('scrollend', rest);
  viewport.addEventListener('keydown', (e) => {
    const plain = e.key === 'End' && !e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey && !(e.target as Element).matches('input, textarea, select, [contenteditable]');
    motion.end = plain && viewport.scrollTop < endOf(viewport) - 1 ? e : undefined;
  });
  // Whoever moves the view otherwise meanwhile wants to go elsewhere.
  for (const other of ['wheel', 'pointerdown', 'touchstart']) viewport.addEventListener(other, () => { motion.end = undefined; }, { passive: true });
  return motion;
}

/** Some browsers put a part of these moves right by themselves: the row would then go twice as far. Theirs rests meanwhile. */
function still(viewport: HTMLElement, run: () => void) {
  const own = viewport.style.overflowAnchor;
  viewport.style.overflowAnchor = 'none';
  try { run(); } finally { viewport.style.overflowAnchor = own; }
}

function write(viewport: HTMLElement, motion: Motion, to: number) {
  if (Math.abs(viewport.scrollTop - Math.max(0, Math.min(to, endOf(viewport)))) < 0.5) return;
  viewport.scrollTop = to;
  motion.written = viewport.scrollTop;
}

function owe(viewport: HTMLElement, motion: Motion, more: number) {
  if (Math.abs(more) < 0.5) return;
  if (!motion.on?.isConnected) {
    const on = viewport.firstElementChild;
    if (!(on instanceof HTMLElement)) return;
    Object.assign(motion, { on, by: 0, margin: parseFloat(getComputedStyle(on).marginTop) || 0, inline: on.style.marginTop });
  }
  motion.by += more;
  motion.on!.style.marginTop = `${motion.margin - motion.by}px`;
}

/** Holds the end of the list `room` px further down than it is. */
function hold(viewport: HTMLElement, motion: Motion, room: number) {
  if (room === motion.room) return;
  const tail = motion.tail?.isConnected ? motion.tail : viewport.lastElementChild;
  if (!(tail instanceof HTMLElement)) return;
  motion.tail = tail; motion.room = room;
  tail.style.paddingBottom = room > 0 ? `${room}px` : '';
}

/** Takes the margin away and scrolls by as much, in one step: nothing moves on the screen. */
function pay(viewport: HTMLElement, motion: Motion) {
  const { by, on } = motion, at = viewport.scrollTop;
  hold(viewport, motion, 0);
  motion.by = 0; motion.on = undefined;
  if (!on?.isConnected) return;
  on.style.marginTop = motion.inline;
  write(viewport, motion, at + by);
}

function changeInPlace(viewport: HTMLElement, changes: readonly Change[]) {
  const motion = motionOf(viewport);
  const before = viewport.scrollTop, end = endOf(viewport), mark = firstInSight(viewport);
  // An end that is held for the glide is none to stay at.
  const atEnd = before > 0 && before >= end - 1 && motion.room === 0;
  // Pulled beyond its end or its top by a finger, the view comes back by itself; a place written now would stop it there.
  const pulled = before < 0 || before > end + 1;
  const glides = motion.gliding && !atEnd && !pulled;
  still(viewport, () => {
    if (glides) hold(viewport, motion, motion.room + before + viewport.clientHeight); // as long as it may get lower halfway
    flushSync(() => { for (const change of changes) change.run(); });
    if (pulled) return;
    // Who stands at the end stays there, wherever it turns out to be; else the row in sight stays. Counted from where the view stood
    // before: a browser may have moved it while the parts came and went, also where the list is as high as it was (WebKit).
    const now = endOf(viewport);
    const moved = mark?.row.isConnected ? place(viewport, mark.row) - mark.at : 0;
    if (atEnd) { const owed = motion.by !== 0; pay(viewport, motion); write(viewport, motion, now === end && !owed ? before : endOf(viewport)); }
    else if (glides) {
      owe(viewport, motion, before + moved - viewport.scrollTop);
      hold(viewport, motion, Math.max(0, Math.ceil(before - (endOf(viewport) - motion.room))));
    }
    else write(viewport, motion, before + moved);
  });
}

/** Runs `run` (a state update of `list`) with the others of this view at the next frame, and keeps the rows in sight where they are. */
export function keepSight(viewport: HTMLElement, list: object, run: () => void): void {
  motionOf(viewport); // hears the scrolling from the list's first look on
  const others = waiting.get(viewport);
  if (others) { others.push({ list, run }); return; }
  const changes: Change[] = [{ list, run }];
  waiting.set(viewport, changes);
  requestAnimationFrame(() => { waiting.delete(viewport); if (changes.length > 0) changeInPlace(viewport, changes); });
}

/** `list` watches no more (it went, or it looks at its parts anew): what it still waited for is not done. */
export function forgetSight(viewport: HTMLElement, list: object): void {
  const changes = waiting.get(viewport) ?? [];
  for (let i = changes.length - 1; i >= 0; i--) if (changes[i]!.list === list) changes.splice(i, 1);
}

/** Before rows are drawn anew for another reason, such as an agent above that begins to ask and takes more lines (t-18714): notes where the
 *  rows in sight stand. Call what it returns once they are drawn, before the frame is painted. It measures no row below the view, and none
 *  at all while the view stands at its top, where nothing is above it. */
export function holdSight(viewport: HTMLElement): (() => void) | undefined {
  const before = viewport.scrollTop, end = endOf(viewport), bottom = before + viewport.clientHeight;
  if (before <= 0 || before > end + 1) return undefined; // at its top, or pulled beyond its end by a finger
  const number = (row: Element) => Number(row.getAttribute('aria-posinset'));
  // A helper in a list of its own goes where its agent goes: the numbers of both, its own first.
  const numbers = (row: Element | null | undefined): number[] => (row && row !== viewport ? [number(row), ...numbers(row.parentElement?.closest('li[aria-posinset]'))] : []);
  const rows: { row: Element; list: Element | null; at: number; n: number[] }[] = [];
  for (const row of viewport.querySelectorAll('li[aria-posinset]')) {
    const at = place(viewport, row);
    if (at >= bottom) break;
    if (at >= before) rows.push({ row, list: row.parentElement, at, n: numbers(row) });
  }
  if (rows.length === 0) return undefined;
  const motion = motionOf(viewport), glides = motion.gliding && before < end - 1;
  const own = viewport.style.overflowAnchor;
  viewport.style.overflowAnchor = 'none';
  if (glides) hold(viewport, motion, motion.room + before + viewport.clientHeight);
  return () => {
    // Of the rows that kept their number or still have their neighbour, the one whose numbers changed least, the first of them: who goes up
    // to the others that ask, alone, with its helpers or with the next one, is not followed there, and an agent whose helpers the person
    // folds away stays under the pointer.
    let mark: typeof rows[number] | undefined, least = Infinity;
    for (const [i, one] of rows.entries()) {
      if (!one.row.isConnected) continue;
      const now = numbers(one.row), far = one.n.reduce((sum, n, k) => sum + Math.abs((now[k] ?? 0) - n), 0);
      const next = rows.slice(i + 1).find(other => other.list === one.list);
      const stays = far === 0 || !!next && next.row.isConnected && number(next.row) - now[0]! === next.n[0]! - one.n[0]!;
      if (stays && far < least) { mark = one; least = far; }
    }
    const moved = mark ? place(viewport, mark.row) - mark.at : 0;
    if (glides) {
      owe(viewport, motion, before + moved - viewport.scrollTop);
      hold(viewport, motion, Math.max(0, Math.ceil(before - (endOf(viewport) - motion.room))));
    } else write(viewport, motion, before + moved);
    viewport.style.overflowAnchor = own;
  };
}

/** Drawn by a list beside its rows: holds the sight through each drawing of the list, except the one in which the person folds or opens a
 *  part of it (`folded` is another): what they pressed stays where it is then. React tells only a class before it changes the page. */
export class HoldSight extends Component<{ viewport: HTMLElement | null; folded?: unknown }> {
  override getSnapshotBeforeUpdate(before: { folded?: unknown }) { return before.folded !== this.props.folded ? null : (this.props.viewport && holdSight(this.props.viewport)) ?? null; }
  override componentDidUpdate(_props: unknown, _state: unknown, drawn: (() => void) | null) { drawn?.(); }
  override render() { return null; }
}
