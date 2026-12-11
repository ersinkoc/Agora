// t-6005: the template `lead-dev-review` (docs/specs/flows.md "The template") as the window holds it once read, for the demo window and
// the tests until the window reads TOML itself.
import { useMemo, useSyncExternalStore } from 'react';
import type { Flow, FlowBinding, TaskFlowRun } from './flow';
import { DEFAULT_LIMITS, type FlowEnableRequest, type FlowSource, type FlowTeam, type MachineFlowChoice, type ProjectFlow } from './flowSource';
import { readFlow } from './flowRead';

export const LEAD_DEV_REVIEW: Flow = {
  name: 'lead-dev-review',
  slots: ['developer', 'reviewer'],
  steps: [
    { id: 'take', kind: 'take', column: 'todo', next: { to: 1 } },
    { id: 'give-developer', kind: 'give', slot: 'developer', next: { to: 2 } },
    { id: 'wait-developer', kind: 'wait', on: 'reported', next: { to: 3 } },
    { id: 'tests', kind: 'check', argv: ['cargo', 'test'], dir: '.', timeoutS: 600, env: [], next: { to: 4 } },
    { id: 'tests-passed', kind: 'branch', ifTrue: { to: 5 }, ifFalse: { to: 1, note: 'The tests failed. Their output is below.', tail: true, max: 3 } },
    { id: 'give-reviewer', kind: 'give', slot: 'reviewer', next: { to: 6 } },
    { id: 'wait-reviewer', kind: 'wait', on: 'reported', next: { to: 7 } },
    { id: 'review', kind: 'ask', on: 'review', next: { to: 8 } },
    { id: 'tell-leader', kind: 'message', to: { leader: true }, text: 'A task passed its review.', next: { to: 0 } },
  ],
};

export const LEAD_DEV_REVIEW_BINDINGS: FlowBinding[] = [{ slot: 'developer', role: 'developer' }, { slot: 'reviewer', role: 'reviewer' }];

// ---- The demo window's flow (`?demo-flow`): login-fix runs lead-dev-review; Stop and × act on this copy only. ----

export function demoFlowOn(): boolean {
  try { return new URLSearchParams(location.search).has('demo-flow'); } catch { return false; }
}

export const DEMO_FLOW_PROJECT = 'demo-login';
export const DEMO_FLOW_SHA = '9f84c2e1ab09d3c4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c';
const HOUR = 3_600_000;

function demoFlow(now: number, projectId = DEMO_FLOW_PROJECT): ProjectFlow {
  return {
    projectId, name: LEAD_DEV_REVIEW.name, sha: DEMO_FLOW_SHA, state: 'enabled', flow: LEAD_DEV_REVIEW, bindings: LEAD_DEV_REVIEW_BINDINGS,
    limits: DEFAULT_LIMITS, issuedAtMs: now - HOUR, expiresAtMs: now + 3 * HOUR, changedAtMs: now - HOUR,
    setBy: { you: true, device: 'this Mac' }, includeSkipPermissions: false,
  };
}

/** The demo team: a developer running, a reviewer stopped, so Set up a flow shows both a part that runs and one with a way on. */
export const DEMO_TEAM: FlowTeam = {
  roles: [
    { role: 'leader', agent: { name: 'claude-lead', machine: 'Laptop', running: true } },
    { role: 'developer', agent: { name: 'codex-2', machine: 'Windows PC', running: true } },
    { role: 'reviewer', agent: { name: 'claude-review', machine: 'Laptop', running: false } },
  ],
  agents: [
    { node: 'laptop', agent: 'agent-1', name: 'claude-lead', machine: 'Laptop', running: true },
    { node: 'winpc', agent: 'agent-2', name: 'codex-2', machine: 'Windows PC', running: true },
    { node: 'laptop', agent: 'agent-3', name: 'claude-review', machine: 'Laptop', running: false },
    { node: 'laptop', agent: 'agent-4', name: 'claude-4', machine: 'Laptop', running: true },
  ],
};
let demoTeam: FlowTeam = DEMO_TEAM;

const DEMO_MACHINES: { id: string; name: string; choice: MachineFlowChoice }[] = [{ id: 'laptop', name: 'Laptop', choice: 'give_and_check' }, { id: 'winpc', name: 'Windows PC', choice: 'give' }, { id: 'build', name: 'Build server', choice: 'off' }];

/** A still source for the gallery: one project's flow at a fixed time, nothing to stop. */
export function fixedFlowSource(projectId: string, now: number, over: Partial<ProjectFlow> = {}): FlowSource {
  const flow = { ...demoFlow(now, projectId), ...over };
  return { version: 0, now, offered: () => true, flow: (p) => (p === projectId ? flow : undefined), machines: (p) => (p === projectId ? DEMO_MACHINES : []), owner: () => true, stop: async () => {}, team: () => DEMO_TEAM, enable: async () => {} };
}

/** The demo board's runs, by task number. */
export function demoFlowRuns(): Map<number, TaskFlowRun> {
  const run = (stepId: string, state: TaskFlowRun['state'], loopCount = 0, lastNote?: string): TaskFlowRun => ({ name: LEAD_DEV_REVIEW.name, sha: DEMO_FLOW_SHA, stepId, loopCount, state, lastNote });
  return new Map([
    [1, run('give-developer', 'waiting', 2, 'The tests failed. Their output is below.\n\ntest auth::cookie_kept_on_restart ... FAILED\nfailures:\n    auth::cookie_kept_on_restart: assertion `left == right` failed\ntest result: FAILED. 41 passed; 1 failed; 0 ignored')],
    [2, run('tests', 'running')],
    [3, run('tests-passed', 'ended', 3, 'The tests failed. Their output is below.')],
    [5, run('review', 'waiting')],
  ]);
}

let current: ProjectFlow | undefined;
let dismissed = false;
let version = 0;
const listeners = new Set<() => void>();
const changed = () => { version++; for (const l of listeners) l(); };

/** The demo window's flow source: login-fix's flow, its machines, and Stop and × on this copy. */
export function useDemoFlowSource(on: boolean): FlowSource | undefined {
  const v = useSyncExternalStore((cb) => { listeners.add(cb); return () => listeners.delete(cb); }, () => version, () => 0);
  return useMemo(() => {
    if (!on) return undefined;
    current ??= demoFlow(Date.now());
    return {
      version: v,
      offered: () => true,
      flow: (projectId) => (projectId === DEMO_FLOW_PROJECT && !dismissed ? current : undefined),
      machines: (projectId) => (projectId === DEMO_FLOW_PROJECT ? DEMO_MACHINES : []),
      owner: () => true,
      stop: async (projectId, _sha, taskId) => {
        if (projectId !== DEMO_FLOW_PROJECT || !current || taskId) return;
        current = { ...current, state: 'stopped', changedAtMs: Date.now() };
        changed();
      },
      dismiss: () => { dismissed = true; changed(); },
      team: () => demoTeam,
      // The demo has no Team page to start from: Start runs the role's agent at once.
      startRole: (_projectId, role) => {
        demoTeam = { roles: demoTeam.roles.map((r) => (r.role === role && r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)),
          agents: demoTeam.agents.map((a) => (demoTeam.roles.some((r) => r.role === role && r.agent?.name === a.name) ? { ...a, running: true } : a)) };
        changed();
      },
      // The demo has no node: the flow read from the text takes the place of the one in force, as the writer's statement would.
      enable: async (projectId: string, r: FlowEnableRequest) => {
        const reading = readFlow(r.text);
        if (projectId !== DEMO_FLOW_PROJECT || !reading.ok) throw 'flow-setup-failed';
        const at = Date.now();
        current = { ...demoFlow(at), name: r.name, flow: reading.flow, bindings: r.bindings, limits: r.limits, includeSkipPermissions: r.includeSkipPermissions,
          expiresAtMs: at + r.hours * 3_600_000, used: undefined };
        dismissed = false;
        changed();
      },
    };
  }, [on, v]);
}
