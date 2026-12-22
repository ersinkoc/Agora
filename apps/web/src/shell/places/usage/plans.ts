import { searchFold } from '../../../searchFold';
import type { UsageAgent, UsageView } from '../../../net/usageView';

export { plansOf, planName, planWarns, planOffline, warningPlans, type Plan } from '../../../net/quotaPlans';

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
  const f = searchFold(filter.trim());
  return !f || texts.some((x) => searchFold(x).includes(f));
};
