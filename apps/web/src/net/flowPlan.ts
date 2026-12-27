import type { AgentTileModel } from '../model';
import { agentKindOf } from './fleet';
import { CRITICAL_PERCENT, clampPercent, machineKeyOf, windowMinutes, type QuotaObs } from './quota';

// t-15884: why a flow's give waits, where the window can tell: every agent of the part is at its plan limit. The writer says only that the
// run waits, so this is the window's own reading of the numbers the writer goes by, with its rule (`agora_mesh::plan_limit::spent`; the
// table both are held to is crates/agora-mesh/tests/fixtures/plan-spent.json).

/** The limit that decides when a part has an agent free again: which window, and when it resets. */
export interface PlanWait { window: string; resetsAtMs: number }

/** Whether the newest reading of a window holds a give: almost used up and not reset, however long ago it was read. */
export const holdsGive = (o: Pick<QuotaObs, 'window' | 'usedPercent' | 'resetsAtMs'>, now: number): boolean =>
  windowMinutes(o.window) !== undefined && clampPercent(o.usedPercent) >= CRITICAL_PERCENT && now < o.resetsAtMs;

type PlanAgent = Pick<AgentTileModel, 'closed' | 'account' | 'machineId' | 'workspaceRef' | 'kind' | 'name'>;

/**
 * When the first of `part` is free again: of each agent the last reset among the windows that hold it, of these the earliest. `undefined`
 * unless every one of them is held, and where a reading cannot be told to be an agent's own: a reading names no account, so none counts
 * on a machine whose agents of that tool run on several.
 */
export function planWait(part: readonly PlanAgent[], all: readonly PlanAgent[], obs: readonly QuotaObs[], now: number): PlanWait | undefined {
  let first: PlanWait | undefined;
  for (const a of part) {
    const machine = machineKeyOf(a);
    const tool = agentKindOf(a);
    const logins = new Set(all.filter((x) => !x.closed && machineKeyOf(x) === machine && agentKindOf(x) === tool).map((x) => x.account ?? ''));
    if (machine === undefined || logins.size > 1) return undefined;
    let last: PlanWait | undefined;
    for (const o of obs) {
      if (o.machineId === machine && o.tool === tool && holdsGive(o, now) && (!last || o.resetsAtMs > last.resetsAtMs)) last = { window: o.window, resetsAtMs: o.resetsAtMs };
    }
    if (!last) return undefined;
    if (!first || last.resetsAtMs < first.resetsAtMs) first = last;
  }
  return first;
}
