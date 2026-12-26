// An agent's number, as agents and people name it on the mesh and in reports ("agent-123" on "mac": "mac/agent-123"), shown after its
// name in the window (t-2346, the maintainer's exception to "no internal terms", docs/ux/main-window.md). Numbers repeat across machines
// (blackview/agent-40 and mac/agent-40), so where two agents shown together share one, each says its machine too ("mac #40").
// Pure over the agents' ids.
import { visible } from './hidden';

/** The number of an agent whose machine calls it `agent-<n>` (its id is `<machine>/agent-<n>`); none for any other id. */
export function agentNumber(id: string): string | undefined {
  const local = id.slice(id.indexOf('/') + 1);
  const m = /^agent-(\d{1,9})$/.exec(local);
  return m?.[1];
}

export interface AgentNumberLabel {
  /** What is shown: "#40", or "mac #40" when another agent shown with it has the same number on another machine. */
  text: string;
  /** The full id, for the tooltip and the accessible name ("mac/agent-40"). */
  full: string;
}

/**
 * The labels of the agents shown together (a list, the tiles of a screen, the panes of a window), by agent id. Agents without a number
 * have none. `machine` is the name the window shows for the agent's machine.
 */
export function agentNumberLabels(agents: readonly { id: string; machine: string; machineId?: string }[]): Map<string, AgentNumberLabel> {
  const machinesOf = new Map<string, Set<string>>();
  for (const a of agents) {
    const n = agentNumber(a.id);
    if (n === undefined) continue;
    const key = a.machineId ?? a.id.slice(0, Math.max(0, a.id.indexOf('/')));
    const set = machinesOf.get(n) ?? new Set<string>();
    set.add(key);
    machinesOf.set(n, set);
  }
  const out = new Map<string, AgentNumberLabel>();
  for (const a of agents) {
    const n = agentNumber(a.id);
    if (n === undefined) continue;
    const clash = (machinesOf.get(n)?.size ?? 0) > 1;
    out.set(a.id, { text: clash ? `${visible(a.machine)} #${n}` : `#${n}`, full: visible(a.id) });
  }
  return out;
}

/** Whether a search (already lower-cased and trimmed) names this agent by its number: "#123", "123" or "agent-123". */
export function matchesAgentNumber(id: string, query: string): boolean {
  const m = /^(?:#|agent-)?(\d{1,9})$/.exec(query);
  return !!m && agentNumber(id) === m[1];
}

/** t-15613: the label without its machine ("#40"), for a row whose group already names the machine. */
export function numberAlone(label: AgentNumberLabel | undefined): AgentNumberLabel | undefined {
  const cut = label?.text.lastIndexOf(' #') ?? -1;
  return label && cut >= 0 ? { ...label, text: label.text.slice(cut + 1) } : label;
}
