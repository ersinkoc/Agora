// Where a plugin's actions land in the layout (ADR-0114 Amendment B, B4; docs/ux/plugins.md, "Actions"). Pure: each plan is the layout
// actions the window dispatches, checked here against the reducer first, and the pane the window then focuses (the pane itself, never
// what is inside it). A plan never closes or replaces a pane, never opens a tab over the plugin's own pane, and never breaks the
// layout's limits (`no-room`, nothing changes). On a narrow window, where every pane is a tab of one group, no action moves anything.
import { type Action, type Workspace, reduce, tabsOf } from '../layout/engine';
import { type Bind, bindOf, followOf, panesOf } from '../layout/tree';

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

/** A new pane beside `from`, as **split right** does; `no-room` when the layout's limits leave none (the reducer refuses the step). */
function beside(ws: Workspace, from: string, panel: string, bind: Bind | undefined): Plan {
  const split: Action = { type: 'split', pane: from, direction: 'row', panel, ...(bind ? { bind } : {}) };
  const next = reduce(ws, split);
  if (next === ws || !next.focus || next.focus === from) return { ok: false, error: 'no-room' };
  return { ok: true, actions: [split], pane: next.focus };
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
