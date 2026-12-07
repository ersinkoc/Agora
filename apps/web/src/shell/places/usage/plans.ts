// Usage's plans and projects (t-3703, agent-197's frames `usage`, `usageProject`): pure, so the second area, the main area and the tests
// read the same lists. A plan is what one tool reports windows for: the owner's group where they named one (ADR-0156, "team-max"),
// else that tool on one machine. A plan's figure is its tightest fresh window. Tokens are since each agent started; no money.
import type { AgentTileModel } from '../../../model';
import { agentKindOf } from '../../../net/fleet';
import { WARN_PERCENT, machineKeyOf, type QuotaBar, type QuotaView } from '../../../net/quota';
import { groupsOf, type GroupWord } from '../../../net/quotaView';
import type { UsageAgent, UsageView } from '../../../net/usageView';
import type { MachineModel } from '../../../net/view';

export interface PlanMachine { readonly id: string; readonly name: string; readonly online: boolean; readonly lastSeenMs: number }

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
      const group = groupsOf(words, m.machineId, tool.tool)[0];
      const key = group ? `group:${tool.tool}:${group}` : `machine:${tool.tool}:${m.machineId}`;
      const p = byKey.get(key) ?? { tool: tool.tool, ...(group ? { group } : {}), machines: new Map<string, PlanMachine>(), bars: [] };
      const known = machines.find((x) => x.id === m.machineId);
      p.machines.set(m.machineId, { id: m.machineId, name: known?.name ?? m.machine, online: known?.online ?? false, lastSeenMs: known?.lastSeenMs ?? 0 });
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
    // The bars came shortest window first per machine; keep that order across machines.
    const order = [...new Set(p.bars.map((b) => b.window))];
    const list = order.map((w) => windows.get(w)).filter((b): b is QuotaBar => !!b);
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

/** A plan whose machines are all offline: its last reading may be old, so it shows when it was last seen instead of a meter. */
export const planOffline = (p: Plan): boolean => p.machines.length > 0 && p.machines.every((m) => !m.online);

/** The plans near their limit that the window warns of: past the line and with a machine online (an offline plan's reading may be old,
 *  and its row shows when it was last seen instead of a meter). */
export const warningPlans = (plans: readonly Plan[]): Plan[] => plans.filter((p) => planWarns(p) && !planOffline(p));

export interface UsageProject { readonly key: string; readonly name: string; readonly tokens: number; readonly activeMs: number; readonly agents: readonly UsageAgent[] }

/** The projects with their tokens since each agent started, one entry per project across machines, most tokens first. */
export function projectsOf(v: UsageView): UsageProject[] {
  const m = new Map<string, { key: string; name: string; tokens: number; activeMs: number; agents: UsageAgent[] }>();
  for (const g of v.byProject) {
    const p = m.get(g.project) ?? { key: g.project, name: g.project, tokens: 0, activeMs: 0, agents: [] };
    p.tokens += g.tokens; p.activeMs += g.activeMs; p.agents.push(...g.agents);
    m.set(g.project, p);
  }
  return [...m.values()].map((p) => ({ ...p, agents: [...p.agents].sort((a, b) => b.tokens - a.tokens) }))
    .sort((a, b) => b.tokens - a.tokens || a.name.localeCompare(b.name));
}

/** The agents whose context is fullest, for the small card beside the tokens: those that report one, fullest first. */
export function fullestContext(v: UsageView, n = 4): UsageAgent[] {
  return v.byProject.flatMap((g) => g.agents).filter((a) => a.running && a.contextPct !== undefined)
    .sort((a, b) => (b.contextPct ?? 0) - (a.contextPct ?? 0)).slice(0, n);
}

/** A filter typed in the second area: case-insensitive, on what the row shows. */
export const matches = (filter: string, ...texts: readonly string[]): boolean => {
  const f = filter.trim().toLocaleLowerCase();
  return !f || texts.some((x) => x.toLocaleLowerCase().includes(f));
};
