// Where each part of the tree is drawn, as fractions of the workspace. Panes are drawn flat (one list keyed by pane id, not
// nested in their splits), so a resize, a swap or a move changes only positions and never re-creates a terminal.
import { displayRoot, type Workspace } from './engine';
import { MIN_RATIO, bindOf, type LayoutNode, type Pane } from './tree';

export interface Rect { x: number; y: number; w: number; h: number }
// One tab group, or one pane on its own: a bar on top and the pane in front below it.
export interface Frame { key: string; rect: Rect; panes: Pane[]; active: number; tabs: boolean }
// The line between child `index` and `index + 1` of the split at `path`. `start` is where child `index` begins inside the split
// and `ratio` its share, both as fractions of the split.
export interface Divider { path: number[]; index: number; direction: 'row' | 'column'; split: Rect; start: number; ratio: number; next: number }

export function arrange(node: LayoutNode, rect: Rect = { x: 0, y: 0, w: 1, h: 1 }, path: number[] = []): { frames: Frame[]; dividers: Divider[] } {
  if (node.type === 'pane') return { frames: [{ key: node.id, rect, panes: [node], active: 0, tabs: false }], dividers: [] };
  if (node.type === 'tabs') return { frames: [{ key: `tabs:${node.children[0]?.id ?? ''}`, rect, panes: node.children, active: node.active, tabs: true }], dividers: [] };
  const frames: Frame[] = [];
  const dividers: Divider[] = [];
  let start = 0;
  node.children.forEach((child, i) => {
    const ratio = node.ratios[i] as number;
    const r = node.direction === 'row'
      ? { x: rect.x + start * rect.w, y: rect.y, w: ratio * rect.w, h: rect.h }
      : { x: rect.x, y: rect.y + start * rect.h, w: rect.w, h: ratio * rect.h };
    const inner = arrange(child, r, [...path, i]);
    frames.push(...inner.frames);
    dividers.push(...inner.dividers);
    if (i + 1 < node.children.length) dividers.push({ path, index: i, direction: node.direction, split: rect, start, ratio, next: node.ratios[i + 1] as number });
    start += ratio;
  });
  return { frames, dividers };
}

// One move of a divider's drag: the share child `index` should get for a pointer at `pos` (a fraction along the split), clamped as a
// resize clamps it, and the step to ask for from `asked`, the share the drag last asked for (`d.ratio` at the press). Each step is taken
// from what was asked, never from the ratio of the last drawing: a browser can deliver several moves before the window draws again
// (WebKit does), and steps each taken from that one drawing would add up past the pointer (t-3287).
export function dragStep(d: Divider, asked: number, pos: number): { delta: number; asked: number } {
  const min = Math.min(MIN_RATIO, (d.ratio + d.next) / 2);
  const want = Math.min(d.ratio + d.next - min, Math.max(min, pos - d.start));
  return { delta: want - asked, asked: want };
}

// Where a drop lands on a frame: near an edge (a quarter of its size) beside it, in the middle as a tab. `x` and `y` are
// fractions of the frame; `x` already follows the reading direction (0 is the start edge).
export function dropPlace(x: number, y: number): 'center' | 'start' | 'end' | 'top' | 'bottom' {
  const edges = [['start', x], ['end', 1 - x], ['top', y], ['bottom', 1 - y]] as const;
  const [place, dist] = edges.reduce((a, b) => (b[1] < a[1] ? b : a));
  return dist < 0.25 ? place : 'center';
}

// Where every pane is drawn now, as a string: the frames on screen (each one's place, its tabs, the one in front and what it shows: its
// panel and, through `shows`, the agent it is pointed at or follows now) and the columns beside the workspace (`sides`, in px: 0 for a
// column that is hidden). A move, a split, a resize, a maximize, another tab in front, a pane pointed at another agent or a column opened
// or dragged changes it, and so restarts the T44 dwell of every request card under it (#1048). Which pane has the focus is not in it
// (except on a narrow screen, where the pane in focus is the one drawn): a click that focuses a pane must not hold back the Allow it lands on.
export function arrangementKey(ws: Workspace, narrow: boolean, sides: readonly number[] = [], shows: (pane: Pane) => string | undefined = bindOf): string {
  const { frames } = arrange(displayRoot(ws, narrow));
  return JSON.stringify([narrow, sides, frames.map((f) => {
    const front = f.panes[f.active];
    return [front?.id ?? '', front?.panel ?? '', front ? shows(front) ?? '' : '', f.panes.map((p) => p.id), f.rect.x, f.rect.y, f.rect.w, f.rect.h];
  })]);
}
