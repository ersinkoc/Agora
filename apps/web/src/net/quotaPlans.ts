// Plan limits in the owner’s window, with the groups they named (ADR-0156).
import type { AgentTileModel } from '../model';
import { agentKindOf } from './fleet';
import { WARN_PERCENT, machineKeyOf, windowMinutes, type QuotaBar, type QuotaView } from './quota';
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
}

const freshness = (b: QuotaBar) => (b.state === 'fresh' ? 0 : b.state === 'stale' ? 1 : 2);

export function plansOf(view: QuotaView, words: readonly GroupWord[], fleet: readonly AgentTileModel[], machines: readonly MachineModel[]): Plan[] {
  const byKey = new Map<string, { tool: string; group?: string; machines: Map<string, PlanMachine>; bars: QuotaBar[] }>();
  for (const tool of view.tools) {
    for (const m of tool.machines) {
      const groups = groupsOf(words, m.machineId, tool.tool);
      // A machine-wide observation cannot be attributed to one of several named groups.
      const group = groups.length === 1 ? groups[0] : undefined;
      const key = group ? `group:${tool.tool}:${group}` : `machine:${tool.tool}:${m.machineId}`;
      const p = byKey.get(key) ?? { tool: tool.tool, ...(group ? { group } : {}), machines: new Map<string, PlanMachine>(), bars: [] };
      const known = machines.find((x) => x.id === m.machineId);
      p.machines.set(m.machineId, { id: m.machineId, name: known?.name ?? m.machine, online: known?.online, lastSeenMs: known?.lastSeenMs ?? 0 });
      p.bars.push(...m.bars);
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
    plans.push({
      key, tool: p.tool, ...(p.group ? { group: p.group } : {}),
      machines: [...p.machines.values()].sort((a, b) => a.name.localeCompare(b.name)),
      windows: list,
      ...(fresh.length ? { tightest: Math.max(...fresh) } : {}),
      agents: fleet.filter((a) => !a.closed && agentKindOf(a) === p.tool && ids.has(machineKeyOf(a) ?? '')),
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
