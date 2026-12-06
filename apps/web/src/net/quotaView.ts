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

/** The tone a route's state is shown with (one meaning per colour, ADR-0102): used up or little left is danger; every other state is a
 *  plain fact, said by its word, never amber (amber is only "needs you"). */
export const routeTone = (r: RouteState): 'danger' | 'plain' =>
  r.state === 'exhausted' || (r.state === 'fresh' && r.level === 'critical') ? 'danger' : 'plain';

/** The locale key of a route's state word. */
export function routeStateKey(r: RouteState): string {
  switch (r.state) {
    case 'fresh': return !r.ready ? 'quota-view-state-uncoupled' : r.level === 'critical' ? 'quota-view-state-critical' : r.level === 'low' ? 'quota-view-state-low' : 'quota-view-state-ok';
    case 'exhausted': return 'quota-view-state-exhausted';
    case 'reset': return 'quota-view-state-reset';
    default: return r.reason === 'aged' ? 'quota-view-state-aged' : r.reason === 'never_observed' ? 'quota-view-state-never' : 'quota-view-state-unknown';
  }
}

export interface QuotaViewAccess { view(projectId: string): Promise<ProjectQuotaView> }

type Command = (node: string, body: CommandBody) => Promise<agora.v1.CommandOk.$Properties>;

export function quotaViewAccess(command: Command): QuotaViewAccess {
  return {
    async view(projectId) {
      const ok = await command('', { projectQuotaViewGet: { projectId } });
      if (!ok.projectQuotaView) throw { code: 'protocol.invalid_message' };
      return quotaViewOf(ok.projectQuotaView);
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

/** The app's one line: registers the access while the hub offers the view to this window. */
export function useRegisterQuotaView(command: Command | undefined, offered: boolean): void {
  useEffect(() => {
    if (!command || !offered) return undefined;
    setQuotaViewAccess(quotaViewAccess(command));
    return () => setQuotaViewAccess(undefined);
  }, [command, offered]);
}
