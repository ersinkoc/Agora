// The tabs closed in this visit, newest last, for Reopen closed tab (t-3729). Kept in memory only: a closed pane is a view, its agent kept
// running, so nothing about the agent is lost when the page reloads.
import type { Action, Workspace } from './engine';
import { type Pane, bindOf, panesOf } from './tree';

export const MAX_CLOSED = 20;
let closed: Pane[] = [];
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());
export const subscribeClosed = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };

/** Notes the panes `action` closes in `ws` (a close or a close-many), skipping empty ones. Called before the action is applied. */
export function rememberClosed(ws: Workspace, action: Action): void {
  const ids = action.type === 'close' ? [action.pane] : action.type === 'close-many' ? action.panes : [];
  if (ids.length === 0) return;
  const want = new Set(ids);
  const panes = panesOf(ws.layout.root).filter((p) => want.has(p.id) && p.panel !== 'empty');
  if (panes.length === 0) return;
  closed = [...closed, ...panes].slice(-MAX_CLOSED);
  emit();
}

/** The newest closed pane that can still be shown: one about an agent that is gone is skipped and forgotten. */
export function takeClosed(alive: (agent: string) => boolean): Pane | undefined {
  while (closed.length > 0) {
    const p = closed[closed.length - 1] as Pane;
    closed = closed.slice(0, -1);
    const agent = bindOf(p);
    if (!agent || alive(agent)) { emit(); return p; }
  }
  emit();
  return undefined;
}

/** A full window offered to make room, then the person cancelled. Keep Reopen available. */
export function returnClosed(pane: Pane) {
  closed = [...closed, pane].slice(-MAX_CLOSED);
  emit();
}

/** Whether a closed pane is waiting (an agent's may turn out gone when taken). */
export const hasClosed = () => closed.length > 0;

/** Only for tests: forget, as a fresh page would. */
export function forgetClosed() { closed = []; emit(); }
