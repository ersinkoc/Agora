// A row of tabs that is wider than its space: which edge has more to scroll to (for the fade), and which tabs are cut off or hidden (for
// the "more" menu). Pure, so it is tested without a page; the component feeds it measurements.

export interface Scroll { scrollLeft: number; clientWidth: number; scrollWidth: number }

// `scrollLeft` is negative in a right-to-left row in most browsers: only its size matters. A pixel of slack absorbs rounding.
// `reserve`: room the row would get back without the "more" button that overflowing shows (t-4664). The tabs overflow only when they
// would not fit that room either, so a row that got wider again lets the button go instead of keeping the space it took.
export function scrollEdges(s: Scroll, reserve = 0): { start: boolean; end: boolean; overflowing: boolean } {
  const at = Math.abs(s.scrollLeft);
  const overflowing = s.scrollWidth - s.clientWidth - reserve > 1;
  return { overflowing, start: overflowing && at > 1, end: overflowing && at + s.clientWidth < s.scrollWidth - 1 };
}

export interface Span { id: string; left: number; right: number }

// The tabs that are not wholly inside the strip, in their order. Screen coordinates, so a mirrored row needs no special case.
export function hiddenTabs(view: { left: number; right: number }, tabs: readonly Span[]): string[] {
  return tabs.filter((x) => x.left < view.left - 1 || x.right > view.right + 1).map((x) => x.id);
}

// What the strip draws from one measurement: the tabs out of view (each cut, and listed in the "more" menu with its count) and
// whether the "more" button shows, with the edges to fade. Both are read from the same rectangles, in fractions of a pixel: the
// browser's `scrollWidth` is rounded, so a tab that reached a pixel and a fraction past the strip was cut while the row was said to
// overflow by one pixel only, and the button stayed away (CI run 48301579219, a 784 px strip). `reserve` as in `scrollEdges`.
export function stripOverflow(s: Scroll, view: { left: number; right: number }, tabs: readonly Span[], reserve = 0) {
  const reach = tabs.length === 0 ? 0
    : Math.max(0, view.left - Math.min(...tabs.map((x) => x.left))) + Math.max(0, Math.max(...tabs.map((x) => x.right)) - view.right);
  const overflowing = reach - reserve > 1;
  const at = Math.abs(s.scrollLeft);
  return { hidden: hiddenTabs(view, tabs), overflowing, start: overflowing && at > 1, end: overflowing && at + s.clientWidth < s.scrollWidth - 1 };
}

// The room the "more" button takes from the strip, and gives back when it goes: its width, but no more than the strip would have without
// it. `row`: the row's width; `others`: what else the row holds besides the strip and the button. A row too narrow for the strip at all
// (0 px for a moment while a window turns into the phone layout) gives the strip nothing back when the button goes (t-12201: counted as
// room, the button came and went on every render until React's #185 left the page blank).
export function moreRoom(row: number, others: number, more: number): number {
  return Math.max(0, row - others) - Math.max(0, row - others - more);
}

export type TabSignal = 'needs-you' | 'failed' | 'working';
// The one thing worth showing on the "more" button about the tabs that are out of sight: a tab that needs you first, then one that ended in
// an error, then one that works. Nothing for the rest.
export function tabSignal(tabs: readonly { id: string; needsYou?: boolean; failed?: boolean; working?: boolean }[], hidden: readonly string[]): TabSignal | undefined {
  const out = tabs.filter((x) => hidden.includes(x.id));
  if (out.some((x) => x.needsYou)) return 'needs-you';
  if (out.some((x) => x.failed)) return 'failed';
  if (out.some((x) => x.working)) return 'working';
  return undefined;
}

/**
 * t-5159: how far a tab must give way so nothing in it crosses its frame. `fits(level)` draws the tab at a level (0: everything shown;
 * each level gives up one more thing, app.css `.pane-tab[data-squeeze]`) and says whether it now fits; the first level that fits is
 * the answer, else the last one (the avatar and the × alone, closer together). `whole(level)`, read after `fits(level)`, says whether
 * the words still shown are whole: while the name is shown (below NAME_GOES) the agent's number and the finished check give way
 * before the name is cut, so a tab whose words are cut at every such level shows the name alone, as much of it as fits.
 */
export const NAME_GOES = 3;
export function squeezeLevel(fits: (level: number) => boolean, whole: (level: number) => boolean = () => true, last = 6): number {
  for (let level = 0; level < Math.min(NAME_GOES, last); level++) if (fits(level) && whole(level)) return level;
  for (let level = Math.min(NAME_GOES - 1, last); level < last; level++) if (fits(level)) return level;
  return last;
}
