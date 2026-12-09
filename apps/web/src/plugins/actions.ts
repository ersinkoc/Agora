// Where a plugin's actions land in the layout (ADR-0114 Amendment B, B4; docs/ux/plugins.md, "Actions"). Pure: each plan is the layout
// actions the window dispatches, checked here against the reducer first, and the pane the window then focuses (the pane itself, never
// what is inside it). A plan never closes or replaces a pane, never opens a tab over the plugin's own pane, and never breaks the
// layout's limits (`no-room`, nothing changes). On a narrow window, where every pane is a tab of one group, no action moves anything.
import { type Action, type Workspace, reduce, tabsOf } from '../layout/engine';
import { type Bind, type LayoutNode, MIN_RATIO, bindOf, followOf, panesOf } from '../layout/tree';

export type Plan =
  | { ok: true; actions: Action[]; pane: string; select?: string }
  | { ok: false; error: 'no-room' | 'unavailable' };

const sameBind = (a: Bind | undefined, b: Bind | undefined): boolean => {
  if (!a || !b) return !a && !b;
  if ('agent' in a) return 'agent' in b && a.agent === b.agent;
  return 'follow' in b && a.follow === b.follow;
};

/** Brings an existing pane to the front: out of a maximized other pane first, so it is on screen. */
function front(ws: Workspace, pane: string): Action[] {
  return [...(ws.zoom && ws.zoom !== pane ? [{ type: 'restore' } as const] : []), { type: 'activate', pane }];
}

/** Where pane `id` sits: the path of the split that holds it and its index there (undefined when it is the root or a tab). */
function placeOf(node: LayoutNode, id: string, path: number[] = []): { path: number[]; index: number } | undefined {
  if (node.type !== 'split') return undefined;
  for (const [i, c] of node.children.entries()) {
    if (c.type === 'pane' && c.id === id) return { path, index: i };
    const deeper = placeOf(c, id, [...path, i]);
    if (deeper) return deeper;
  }
  return undefined;
}

/** t-5282: the `resize` steps that give the new pane `id` a fair share of its row, 1/n of a row of n, taken from the other panes in
 *  proportion. Split right halves the plugin's own share: beside a plugin pane of 0.35 the new pane got 0.175, at 1440 px a box
 *  about 90 px wide, where a one-line prompt wrapped out of sight and the person had to scroll it (B5). None when its half is a fair
 *  share already (a lone pane, a wide one). The reducer keeps each pane at its smallest share. */
function fairShare(ws: Workspace, id: string): Action[] {
  const at = placeOf(ws.layout.root, id);
  if (!at) return [];
  const split = splitAt(ws, at.path);
  if (!split) return [];
  const n = split.children.length;
  const mine = split.ratios[at.index] as number;
  if (mine >= 1 / n - 1e-9 || at.index === 0) return [];
  // Each pane's share before the split: the plugin's pane, just before the new one (split right), had both halves.
  const before = split.ratios.map((r, i) => (i === at.index - 1 ? r + mine : r));
  const want = before.map((r, i) => (i === at.index ? 1 / n : r * (1 - 1 / n)));
  return resizeToward(ws, at.path, want);
}

/** The split at `path`. */
function splitAt(ws: Workspace, path: readonly number[]): Extract<LayoutNode, { type: 'split' }> | undefined {
  let node: LayoutNode | undefined = ws.layout.root;
  for (const i of path) node = node?.type === 'split' ? node.children[i] : undefined;
  return node?.type === 'split' ? node : undefined;
}

/** The `resize` steps that move the split at `path` to the shares `want`: each divider to where they put it. A move the reducer clamps
 *  (a pane at its smallest share) is tried again once its neighbours have moved, so a few passes reach the shares, or the nearest the
 *  limits allow. Each step records the move the reducer made. */
function resizeToward(ws: Workspace, path: readonly number[], want: readonly number[]): Action[] {
  const n = want.length;
  const steps: Action[] = [];
  let cur = ws;
  for (let pass = 0; pass < n; pass++) {
    let moved = false;
    for (let i = 0; i + 1 < n; i++) {
      const now = splitAt(cur, path)?.ratios ?? [];
      if (now.length !== n) return steps;
      const sum = (r: readonly number[]) => r.slice(0, i + 1).reduce((a, b) => a + b, 0);
      const delta = sum(want) - sum(now);
      if (Math.abs(delta) < 1e-9) continue;
      const step: Action = { type: 'resize', path, index: i, delta };
      const next = reduce(cur, step);
      if (next === cur) continue;
      const after = splitAt(next, path)?.ratios ?? [];
      steps.push({ ...step, delta: (after[i] as number) - (now[i] as number) });
      cur = next;
      moved = true;
    }
    if (!moved) break;
  }
  return steps;
}

/** A new pane beside `from`, as **split right** does, with a fair share of its row (`fairShare`); `no-room` when the layout's limits
 *  leave none (the reducer refuses the step). A row too crowded to give it the layout's smallest share (`MIN_RATIO`) gets it as a tab
 *  instead, as a reopened pane is added: in the pane next to the plugin's, never over the plugin, the row's shares unchanged (t-5282). */
function beside(ws: Workspace, from: string, panel: string, bind: Bind | undefined): Plan {
  const split: Action = { type: 'split', pane: from, direction: 'row', panel, ...(bind ? { bind } : {}) };
  const next = reduce(ws, split);
  if (next === ws || !next.focus || next.focus === from) return { ok: false, error: 'no-room' };
  const steps = fairShare(next, next.focus);
  if (shareOf(applyPlan(next, steps), next.focus) >= MIN_RATIO - 1e-9) return { ok: true, actions: [split, ...steps], pane: next.focus };
  const target = neighbourOf(ws, from);
  // The plugin's pane is not in a row (a tab of a group): the plain split, as before.
  if (!target) return { ok: true, actions: [split, ...steps], pane: next.focus };
  const tab: Action[] = [{ type: 'focus', pane: target }, { type: 'reopen', pane: { type: 'pane', id: '', panel, ...(bind ? { bind } : {}) } }];
  const added = applyPlan(ws, tab);
  if (!added.focus || added.focus === target || added.focus === from) return { ok: false, error: 'no-room' };
  return { ok: true, actions: tab, pane: added.focus };
}

/** Pane `id`'s share of the split that holds it (1 when it is the root or a tab). */
function shareOf(ws: Workspace, id: string): number {
  const at = placeOf(ws.layout.root, id);
  return (at && splitAt(ws, at.path)?.ratios[at.index]) ?? 1;
}

/** The pane in front next to the plugin's pane `from` in its row: the one after it, else the one before. */
function neighbourOf(ws: Workspace, from: string): string | undefined {
  const at = placeOf(ws.layout.root, from);
  const node = at && splitAt(ws, at.path);
  if (!at || !node) return undefined;
  for (const c of [node.children[at.index + 1], node.children[at.index - 1]]) {
    const pane = c ? (c.type === 'tabs' ? c.children[c.active] : panesOf(c)[0]) : undefined;
    if (pane) return pane.id;
  }
  return undefined;
}

/** `pane.open`: the plugin in pane `from` opens its own panel `panel` (the full id), bound to `bind` (a tool panel's agent, or nothing
 *  for a global one). A pane that shows that panel with that binding already comes to the front instead. */
export function planOpen(ws: Workspace, narrow: boolean, from: string, panel: string, bind: Bind | undefined): Plan {
  if (narrow) return { ok: false, error: 'no-room' };
  const panes = panesOf(ws.layout.root);
  if (!panes.some((p) => p.id === from)) return { ok: false, error: 'unavailable' };
  const shown = panes.find((p) => p.panel === panel && sameBind(p.bind, bind));
  if (shown) return besideOwn(ws, from, shown.id) ? { ok: true, actions: front(ws, shown.id), pane: shown.id } : beside(ws, from, panel, bind);
  return beside(ws, from, panel, bind);
}

/** Whether bringing `pane` to the front leaves the plugin's own pane `from` on screen: not a tab of the same group (that tab would
 *  cover it), unless it is the plugin's own pane. */
function besideOwn(ws: Workspace, from: string, pane: string): boolean {
  if (pane === from) return true;
  return !(tabsOf(ws.layout, from)?.some((p) => p.id === pane) ?? false);
}

/** `agent.focus`: the plugin in pane `from` brings `agent` to the front. A pane that follows the selection shows it (the window selects
 *  the agent: `select`); otherwise the pane that shows it comes to the front; otherwise it opens in a new pane beside the plugin's.
 *  Unlike selecting in the agent list, it never closes a pane. */
export function planFocus(ws: Workspace, narrow: boolean, from: string, agent: string): Plan {
  if (narrow) return { ok: false, error: 'no-room' };
  const panes = panesOf(ws.layout.root);
  if (!panes.some((p) => p.id === from)) return { ok: false, error: 'unavailable' };
  const follows = panes.find((p) => p.id !== from && followOf(p) === 'selection' && besideOwn(ws, from, p.id));
  if (follows) return { ok: true, actions: front(ws, follows.id), pane: follows.id, select: agent };
  const shown = panes.find((p) => p.panel === 'agent' && bindOf(p) === agent && besideOwn(ws, from, p.id));
  if (shown) return { ok: true, actions: front(ws, shown.id), pane: shown.id };
  return beside(ws, from, 'agent', { agent });
}

/** What the window applies: the plan's actions in order, as the reducer would (for checks and tests). */
export const applyPlan = (ws: Workspace, actions: readonly Action[]): Workspace => actions.reduce(reduce, ws);
