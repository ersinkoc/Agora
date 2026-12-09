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
