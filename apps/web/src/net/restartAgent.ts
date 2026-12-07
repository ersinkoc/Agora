// t-4126: a pane's "Restart…" (docs/ux/shell-chrome.md). It is the stop the close confirm sends, then the ordinary start window, opened
// once the agent is seen closed with what the agent ran with chosen in it. Nothing here is a new command: the stop is `AgentStop` and the
// start is the person's own signed `AgentLaunch`. Pure, so it is tested without a page.
import type { AgentTileModel } from '../model';
import type { SessionRow } from './sessions';

/** What the start window gets for an agent started again: its machine, folder and kind, and the account, settings and conversation it ran
 *  with. Launch options are left out on purpose: the person chooses and confirms them again. */
export interface RestartPlan {
  node: string;
  path: string;
  kind: string;
  account?: string;
  settings: [string, string][];
  session?: string;
}

/** How long the window waits to see the agent closed after its stop was sent, before it says so and offers to keep waiting. */
export const RESTART_WAIT_MS = 15_000;

/** The agent's id on its machine (the hub-wide key is `<machine>/<id>`). */
export const localAgentId = (id: string): string => id.slice(id.indexOf('/') + 1);

/** The plan for an agent, or undefined when it cannot be started again from here: closed, or its machine, folder or kind not known. A Shell
 *  that runs an agent inside it is started again as the Shell (its own kind, `hostKind`), not as the agent it shows. */
export function restartPlan(a: AgentTileModel, session?: string): RestartPlan | undefined {
  const kind = a.hostKind ?? a.kind ?? '';
  const path = a.worktree?.path ?? '';
  if (a.closed || !a.machineId || !kind || !path) return undefined;
  return { node: a.machineId, path, kind, ...(a.account ? { account: a.account } : {}), settings: a.launchSettings ?? [], ...(session ? { session } : {}) };
}

/** The conversation this agent holds, among its folder's conversations as its machine listed them before the stop. */
export const heldSession = (rows: readonly SessionRow[], agentId: string): string | undefined =>
  rows.find((r) => r.agentId === localAgentId(agentId) && (r.state === 'running' || r.state === 'still-running'))?.id;
