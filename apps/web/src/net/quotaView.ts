// ADR-0156 slice 2 (t-2155): what a project may see of its plan limits (decision 7's three lists), as the hub answers it
// (`ProjectQuotaViewGet`, docs/specs/protocol.md "Plan limits a project sees"). Offered to every window under `usage.quota_view.v1`; the
// hub answers the owner and the people who hold the project. Pure but for the one access the window registers (`useRegisterQuotaView`).

import { useEffect, useSyncExternalStore } from 'react';
import type { CommandBody } from './live';
import { num } from './view';
import type { agora } from '../gen/agora.js';

export const QUOTA_VIEW_CAPABILITY = 'usage.quota_view.v1';

/** One route's state for one kind, named by the reading it came from. No percent and no account is in it. */
export interface RouteState {
  route: string;
  kind: string;
  /** An owner's group; a machine's own entry (`node/kind`) is coupling unknown. */
  grouped: boolean;
  state: 'fresh' | 'exhausted' | 'reset' | 'unknown';
  /** For `fresh`: `ok`, `low` or `critical`. */
  level: string;
  /** For `unknown`: `aged`, `invalid` or `never_observed`. */
  reason: string;
  machine: string;
  window: string;
  observedAt: number;
  resetsAt: number;
  ready: boolean;
}

export interface AllowedRoute { route: string; kind: string; startOn: readonly string[] }
export interface LiveAgent { agentId: string; machine: string; kind: string; route: string; give: string }

export interface ProjectQuotaView {
  share: boolean;
  /** The hub's clock when it answered: ages are judged against it, never against this window's clock. */
  now: number;
  routes: readonly RouteState[];
  notShared: readonly string[];
  allowed: readonly AllowedRoute[];
  agents: readonly LiveAgent[];
}

const STATES = new Set(['fresh', 'exhausted', 'reset', 'unknown']);

export const routeStateOf = (r: agora.v1.IQuotaRouteState): RouteState => ({
  route: r.route ?? '',
  kind: r.kind ?? '',
  grouped: !!r.grouped,
  // A word this window does not know is unknown, never fresh.
  state: (STATES.has(r.state ?? '') ? r.state : 'unknown') as RouteState['state'],
  level: r.level ?? '',
  reason: r.reason ?? '',
  machine: r.nodeId ?? '',
  window: r.window ?? '',
  observedAt: num(r.observedAtMs),
  resetsAt: num(r.resetsAtMs),
  ready: !!r.ready,
});

export const quotaViewOf = (v: agora.v1.IProjectQuotaView | null | undefined): ProjectQuotaView => ({
  share: !!v?.share,
  now: num(v?.nowMs),
  routes: (v?.routes ?? []).map(routeStateOf),
  notShared: [...(v?.notShared ?? [])],
  allowed: (v?.allowed ?? []).map((a) => ({ route: a.route ?? '', kind: a.kind ?? '', startOn: [...(a.wouldStartOn ?? [])] })),
  agents: (v?.agents ?? []).map((a) => ({ agentId: a.agentId ?? '', machine: a.nodeId ?? '', kind: a.kind ?? '', route: a.route ?? '', give: a.give ?? '' })),
});

/** The tone a route's state is shown with, as on the chip, the rings and Usage: a limit that is used up is danger, one from 80 percent
 *  is amber (the second thing amber may say, beside "needs you"); every other state is a plain fact, said by its word. */
export const routeTone = (r: RouteState): 'danger' | 'needs' | 'plain' =>
  r.state === 'exhausted' ? 'danger' : r.state === 'fresh' && (r.level === 'low' || r.level === 'critical') ? 'needs' : 'plain';

/** The locale key of a route's state word. */
export function routeStateKey(r: RouteState): string {
  switch (r.state) {
    case 'fresh': return !r.ready ? 'quota-view-state-uncoupled' : r.level === 'critical' ? 'quota-view-state-critical' : r.level === 'low' ? 'quota-view-state-low' : 'quota-view-state-ok';
    case 'exhausted': return 'quota-view-state-exhausted';
    case 'reset': return 'quota-view-state-reset';
    default: return r.reason === 'aged' ? 'quota-view-state-aged' : r.reason === 'never_observed' ? 'quota-view-state-never' : 'quota-view-state-unknown';
  }
}

/** One place a task could go (decision 7): a running agent, or a route the owner could start a kind on (`agentId` empty). */
export interface RouteCandidate {
  agentId: string;
  machine: string;
  kind: string;
  route: string;
  /** `same_checkout`, `same_machine`, `other_machine`, or empty when nobody holds the task. */
  place: string;
  give: string;
  plan?: RouteState;
  /** Why it is listed apart or left out; empty when ranked. */
  reason: string;
}

export interface TaskRouteAdvice {
  share: boolean;
  now: number;
  ranked: readonly RouteCandidate[];
  listed: readonly RouteCandidate[];
  excluded: readonly RouteCandidate[];
  holder: string;
  holderPlan?: RouteState;
  holderLeases: readonly { path: string; expiresAt: number }[];
}

const candidateOf = (c: agora.v1.IRouteCandidate): RouteCandidate => ({
  agentId: c.agentId ?? '', machine: c.nodeId ?? '', kind: c.kind ?? '', route: c.route ?? '', place: c.place ?? '', give: c.give ?? '',
  plan: c.plan ? routeStateOf(c.plan) : undefined, reason: c.reason ?? '',
});

export const adviceOf = (a: agora.v1.ITaskRouteAdvice | null | undefined): TaskRouteAdvice => ({
  share: !!a?.share,
  now: num(a?.nowMs),
  ranked: (a?.ranked ?? []).map(candidateOf),
  listed: (a?.listed ?? []).map(candidateOf),
  excluded: (a?.excluded ?? []).map(candidateOf),
  holder: a?.holderAgentId ?? '',
  holderPlan: a?.holderPlan ? routeStateOf(a.holderPlan) : undefined,
  holderLeases: (a?.holderLeases ?? []).map((l) => ({ path: l.path ?? '', expiresAt: num(l.expiresAtMs) })),
});

/** The locale key of why a candidate is listed apart or left out (a word this window does not know is said as unknown). */
export function adviceReasonKey(reason: string): string {
  switch (reason) {
    case 'exhausted': return 'route-advice-why-exhausted';
    case 'same_group_exhausted': return 'route-advice-why-same-group';
    case 'reset': return 'route-advice-why-reset';
    case 'not_shared': return 'route-advice-why-not-shared';
    case 'route_not_allowed': return 'route-advice-why-not-allowed';
    case 'no_access': return 'route-advice-why-no-access';
    case 'no_machine': return 'route-advice-why-no-machine';
    default: return 'route-advice-why-unknown';
  }
}

/** The locale key of where a candidate is from the task's holder, or `undefined` when nobody holds it. */
export function advicePlaceKey(place: string): string | undefined {
  switch (place) {
    case 'same_checkout': return 'route-advice-place-checkout';
    case 'same_machine': return 'route-advice-place-machine';
    case 'other_machine': return 'route-advice-place-other';
    default: return undefined;
  }
}

/** One of the owner's group words as a machine took it (the hub's record); `group` empty is a clear. The owner's alone. */
export interface GroupWord { machine: string; kind: string; account: string; group: string }

/** The groups the owner's words name for `kind` on `machine` (every account's), each once, in order. */
export const groupsOf = (words: readonly GroupWord[], machine: string, kind: string): string[] =>
  [...new Set(words.filter((w) => w.machine === machine && w.kind === kind && w.group).map((w) => w.group))].sort();

export interface QuotaViewAccess {
  view(projectId: string): Promise<ProjectQuotaView>;
  /** The owner's group words (`QuotaGroupsGet`); only for the owner of the whole hub. */
  groups?(): Promise<GroupWord[]>;
  /** Where a task could go; `boardNode` is the writer of a machine's own board, empty for the shared board. */
  advice?(projectId: string, boardNode: string, taskId: string): Promise<TaskRouteAdvice>;
}

type Command = (node: string, body: CommandBody) => Promise<agora.v1.CommandOk.$Properties>;

export function quotaViewAccess(command: Command, owner = false): QuotaViewAccess {
  const groups = async (): Promise<GroupWord[]> => {
    const ok = await command('', { quotaGroupsGet: {} });
    if (!ok.quotaGroups) throw { code: 'protocol.invalid_message' };
    return (ok.quotaGroups.words ?? []).map((w) => ({ machine: w.nodeId ?? '', kind: w.kind ?? '', account: w.account ?? '', group: w.group ?? '' }));
  };
  return {
    ...(owner ? { groups } : {}),
    async view(projectId) {
      const ok = await command('', { projectQuotaViewGet: { projectId } });
      if (!ok.projectQuotaView) throw { code: 'protocol.invalid_message' };
      return quotaViewOf(ok.projectQuotaView);
    },
    async advice(projectId, boardNode, taskId) {
      const ok = await command('', { taskRouteAdviceGet: { projectId, boardNodeId: boardNode, taskId } });
      if (!ok.taskRouteAdvice) throw { code: 'protocol.invalid_message' };
      return adviceOf(ok.taskRouteAdvice);
    },
  };
}

let current: QuotaViewAccess | undefined;
const listeners = new Set<() => void>();
export function setQuotaViewAccess(a: QuotaViewAccess | undefined): void {
  current = a;
  for (const l of [...listeners]) l();
}
const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };
export const useQuotaViewAccess = (): QuotaViewAccess | undefined => useSyncExternalStore(subscribe, () => current, () => current);

/** The app's one line: registers the access while the hub offers the view to this window; the owner of the whole hub's also reads the
 *  group words. */
export function useRegisterQuotaView(command: Command | undefined, offered: boolean, owner = false): void {
  useEffect(() => {
    if (!command || !offered) return undefined;
    setQuotaViewAccess(quotaViewAccess(command, owner));
    return () => setQuotaViewAccess(undefined);
  }, [command, offered, owner]);
}
