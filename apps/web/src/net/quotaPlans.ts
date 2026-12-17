// Plan limits in the owner’s window, with the groups they named (ADR-0156).
import type { AgentTileModel } from '../model';
import { agentKindOf } from './fleet';
import { WARN_PERCENT, machineKeyOf, windowMinutes, type QuotaBar, type QuotaView } from './quota';
import { foldsOf, pairWord, type AccountWord } from './quotaTwins';
import { groupsOf, type GroupWord } from './quotaView';
import type { MachineModel } from './view';

export interface PlanMachine { readonly id: string; readonly name: string; readonly online: boolean | undefined; readonly lastSeenMs: number }

export interface Plan {
  /** `group:<tool>:<group>` or `machine:<tool>:<machine id>`: stable, for the second area's choice. */
  readonly key: string;
  readonly tool: string;
  /** The owner's group name; absent, the plan is the tool on its one machine. */
  readonly group?: string;
  readonly machines: readonly PlanMachine[];
  /** One per window, shortest first: the freshest reading among the plan's machines. */
  readonly windows: readonly QuotaBar[];
  /** The fullest fresh window's percentage; undefined when no window is fresh. */
  readonly tightest?: number;
  readonly agents: readonly AgentTileModel[];
  /** Machines the owner called one account whose readings still agree (ADR-0156 Amendment A): each one's own reading stays one expansion away. */
  readonly folded?: readonly { readonly machine: PlanMachine; readonly windows: readonly QuotaBar[] }[];
  /** Why the card holds several machines: the owner said so (`owner`) or their readings agree now (`readings`). */
  readonly foldedBy?: 'owner' | 'readings';
  /** The machine ids the owner confirmed as one account; the other machines of the card are there by their readings and leave when those stop agreeing. */
  readonly confirmed?: readonly string[];
  /** This machine shared a card with these machines by their readings earlier in this visit; it no longer matches them. */
  readonly split?: { readonly names: readonly string[] };
  /** The owner told this machine apart from others of the tool (`Not the same account`): their names and the word's machines, so the card can offer to take it back. */
  readonly apart?: { readonly machines: readonly string[]; readonly names: readonly string[] };
  /** The owner called these machines one account but a pair of their readings disagrees now: the card says so. */
  readonly differs?: boolean;
}

/** The owner's statements about accounts (`usage_accounts`) and the clock, for [`plansOf`]; without them no machine is folded. */
export interface AccountFolds {
  readonly words: readonly AccountWord[];
  readonly now: number;
  /** Machines (`tool:machine id` → the machines it was folded with by readings earlier in this visit): a machine alone now says it stopped matching them. */
  readonly was?: ReadonlyMap<string, readonly string[]>;
}

/** What this visit remembers of the folds by readings: each member of a fold keeps the machines it shared a card with until it shares it again. Pure. */
export function rememberFolds(prev: ReadonlyMap<string, readonly string[]>, plans: readonly Plan[]): Map<string, readonly string[]> {
  const next = new Map(prev);
  for (const p of plans) {
    if (!p.folded) {
      continue;
    }
    const ids = p.folded.map((f) => f.machine.id);
    for (const id of ids) next.set(`${p.tool}:${id}`, ids);
  }
  return next;
}

const freshness = (b: QuotaBar) => (b.state === 'fresh' ? 0 : b.state === 'stale' ? 1 : 2);

export function plansOf(view: QuotaView, words: readonly GroupWord[], fleet: readonly AgentTileModel[], machines: readonly MachineModel[], accounts?: AccountFolds): Plan[] {
  const byKey = new Map<string, { tool: string; group?: string; machines: Map<string, PlanMachine>; bars: QuotaBar[]; folded?: Map<string, QuotaBar[]>; differs?: boolean; source?: 'owner' | 'readings'; confirmed?: readonly string[] }>();
  const folds = accounts ? foldsOf(view, words, accounts.words, accounts.now) : [];
  for (const tool of view.tools) {
    for (const m of tool.machines) {
      const groups = groupsOf(words, m.machineId, tool.tool);
      // A machine-wide observation cannot be attributed to one of several named groups.
      const group = groups.length === 1 ? groups[0] : undefined;
      // A signed group is the owner's own word and wins; otherwise the machine joins the card its statement folds it into, if any.
      const fold = group ? undefined : folds.find((f) => f.tool === tool.tool && f.machines.includes(m.machineId));
      const key = group ? `group:${tool.tool}:${group}` : fold ? `account:${tool.tool}:${fold.machines.join(',')}` : `machine:${tool.tool}:${m.machineId}`;
      const p = byKey.get(key) ?? { tool: tool.tool, ...(group ? { group } : {}), machines: new Map<string, PlanMachine>(), bars: [], ...(fold ? { folded: new Map<string, QuotaBar[]>() } : {}) };
      if (fold?.differs) p.differs = true;
      if (fold) { p.source = fold.source; p.confirmed = fold.confirmed; }
      const known = machines.find((x) => x.id === m.machineId);
      p.machines.set(m.machineId, { id: m.machineId, name: known?.name ?? m.machine, online: known?.online, lastSeenMs: known?.lastSeenMs ?? 0 });
      p.bars.push(...m.bars);
      p.folded?.set(m.machineId, [...m.bars]);
      byKey.set(key, p);
    }
  }
  const plans: Plan[] = [];
  for (const [key, p] of byKey) {
    const windows = new Map<string, QuotaBar>();
    for (const b of p.bars) {
      const had = windows.get(b.window);
      if (!had || freshness(b) < freshness(had) || (freshness(b) === freshness(had) && b.ageMs < had.ageMs)) windows.set(b.window, b);
    }
    // Sort across machines too: some report only one of the windows.
    const length = (b: QuotaBar) => windowMinutes(b.window) ?? Number.MAX_SAFE_INTEGER;
    const list = [...windows.values()].sort((a, b) => length(a) - length(b) || a.window.localeCompare(b.window));
    const fresh = list.filter((b) => b.state === 'fresh' && b.percent !== undefined).map((b) => b.percent as number);
    const ids = new Set(p.machines.keys());
    // A machine the owner told apart from others of its tool: the card names them and can take the word back.
    const only = !p.group && !p.folded && p.machines.size === 1 ? [...p.machines.values()][0] : undefined;
    const others = only && accounts ? (view.tools.find((t) => t.tool === p.tool)?.machines ?? []).filter((o) => o.machineId !== only.id && pairWord(accounts.words, p.tool, only.id, o.machineId) === 'apart') : [];
    const was = only ? (accounts?.was?.get(`${p.tool}:${only.id}`) ?? []) : [];
    const gone = only ? (view.tools.find((t) => t.tool === p.tool)?.machines ?? []).filter((o) => o.machineId !== only.id && was.includes(o.machineId)) : [];
    plans.push({
      key, tool: p.tool, ...(p.group ? { group: p.group } : {}),
      machines: [...p.machines.values()].sort((a, b) => a.name.localeCompare(b.name)),
      windows: list,
      ...(fresh.length ? { tightest: Math.max(...fresh) } : {}),
      agents: fleet.filter((a) => !a.closed && agentKindOf(a) === p.tool && ids.has(machineKeyOf(a) ?? '')),
      ...(p.folded ? { folded: [...p.folded].map(([id, windows]) => ({ machine: p.machines.get(id) as PlanMachine, windows })).sort((a, b) => a.machine.name.localeCompare(b.machine.name)) } : {}),
      ...(p.source ? { foldedBy: p.source, confirmed: p.confirmed ?? [] } : {}),
      ...(p.differs ? { differs: true } : {}),
      ...(only && others.length === 0 && gone.length > 0 ? { split: { names: gone.map((o) => machines.find((m) => m.id === o.machineId)?.name ?? o.machine) } } : {}),
      ...(only && others.length > 0 ? { apart: { machines: [only.id, ...others.map((o) => o.machineId)], names: others.map((o) => machines.find((m) => m.id === o.machineId)?.name ?? o.machine) } } : {}),
    });
  }
  return plans.sort((a, b) => planName(a).localeCompare(planName(b)) || a.key.localeCompare(b.key));
}

/** The plan's name as the person knows it: the group they named, else the machine it is signed in on. */
export const planName = (p: Plan): string => p.group ?? p.machines[0]?.name ?? p.tool;

/** Whether a plan is getting full: from the quota warning's 80 %. */
export const planWarns = (p: Plan): boolean => (p.tightest ?? 0) >= WARN_PERCENT;

/** A plan without a machine known to be online must not trigger a current-limit warning. */
export const planOffline = (p: Plan): boolean => p.machines.length > 0 && p.machines.every((m) => !m.online);

/** The plans near their limit that the window warns of: past the line and with a machine online (an offline plan's reading may be old,
 *  and its row shows when it was last seen instead of a meter). */
export const warningPlans = (plans: readonly Plan[]): Plan[] => plans.filter((p) => planWarns(p) && !planOffline(p));
