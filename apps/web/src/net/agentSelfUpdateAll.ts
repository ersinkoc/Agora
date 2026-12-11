import { planHolds, selfUpdateErrorKey, type SelfUpdateFinished, type SelfUpdatePlan } from './agentSelfUpdate';

// ADR-0166 item 6, t-5518 (1): "Update all agents", on one machine or on every machine that runs agents' own updaters. No new message:
// each agent's own plan is asked, shown and signed (`agent-self-update-v1`) exactly as one Update is. A machine holds one install or
// update at a time, so its plans and runs go one after another; machines go at once, and one machine failing never stops another.

/** A machine and the agents it has (the installed kinds the window knows, not the public list's). */
export interface FleetMachine { id: string; name: string; kinds: readonly { kind: string; name: string }[] }

/** What asks a machine for a plan and starts one (the device signs inside `start`, as for one Update). */
export interface FleetActions {
  plan: (node: string, kind: string, check: boolean, allowWhileRunning: boolean) => Promise<SelfUpdatePlan>;
  start: (node: string, plan: SelfUpdatePlan) => Promise<string>;
}

/** Why a machine will not, or did not, run an agent's updater: a locale key, and the npm package and list when npm is why. */
export interface Refusal { key: string; pkg: string; allowed?: string }

/** One row: the agents of a machine whose plans run the same program with the same words (one run updates them all; the first is
 *  the one run), with that plan, or the machine's refusal. `running` is every running agent of all its kinds: one run replaces the
 *  program under each of them. */
export interface FleetRow {
  key: string;
  node: string;
  kinds: { kind: string; name: string }[];
  plan?: SelfUpdatePlan;
  running: string[];
  refusal?: Refusal;
}

/** Where a row stands once "Update all" runs. */
export type RowState =
  | { state: 'waiting' }
  | { state: 'running'; updateId: string }
  | { state: 'done'; finished: SelfUpdateFinished }
  | { state: 'failed'; refusal: Refusal }
  | { state: 'skipped'; running: number }
  | { state: 'stopped' };

/** A refusal from a machine's error answer (`{ code, params }`) or anything thrown. */
export function refusalOf(e: unknown): Refusal {
  const err = e as { code?: string; params?: Record<string, string> } | undefined;
  return { key: selfUpdateErrorKey(err?.code, err?.params?.detail), pkg: err?.params?.package ?? '', allowed: err?.params?.allowed };
}

/** Two plans run the same thing: the same program with the same words. */
export const sameRun = (a: SelfUpdatePlan, b: SelfUpdatePlan): boolean =>
  a.action.executable === b.action.executable && a.action.argv.length === b.action.argv.length && a.action.argv.every((w, i) => w === b.action.argv[i]);

/** A plan the window may sign for this question: for that kind, an update (not a check), with that choice, its hash the window's own. */
async function holds(node: string, kind: string, allow: boolean, p: SelfUpdatePlan): Promise<boolean> {
  return p.action.kind === kind && !p.action.check && p.action.allowWhileRunning === allow && await planHolds(node, p);
}

/** One machine's rows: each agent's Update plan, asked one after another (the machine plans one at a time), agents whose plans run the
 *  same thing merged into one row. Stops asking once `alive` says the question is gone. */
export async function collectPlans(machine: FleetMachine, actions: FleetActions, allow: boolean, alive: () => boolean): Promise<FleetRow[]> {
  const rows: FleetRow[] = [];
  for (const k of machine.kinds) {
    if (!alive()) break;
    const row: FleetRow = { key: `${machine.id}\n${k.kind}`, node: machine.id, kinds: [{ kind: k.kind, name: k.name }], running: [] };
    try {
      const p = await actions.plan(machine.id, k.kind, false, allow);
      if (!(await holds(machine.id, k.kind, allow, p))) {
        rows.push({ ...row, refusal: { key: 'self-update-err-plan', pkg: '' } });
        continue;
      }
      const same = rows.find((r) => r.plan && sameRun(r.plan, p));
      if (same) {
        same.kinds.push({ kind: k.kind, name: k.name });
        same.running = [...same.running, ...p.running];
      } else rows.push({ ...row, plan: p, running: [...p.running] });
    } catch (e) {
      rows.push({ ...row, refusal: refusalOf(e) });
    }
  }
  return rows;
}

/** A row that "Update all" runs: one with a plan where no agent of any of its kinds is running, or any when running ones are allowed. */
export const runnable = (r: FleetRow, allow: boolean): boolean => !!r.plan && (allow || r.running.length === 0);

/** Runs one machine's rows one after another. Every kind of a row is planned again just before it runs; the row runs only when each
 *  plan is the window's own and runs exactly what was shown (else "changed since you looked"), and, unless running agents are allowed,
 *  no agent of any of its kinds runs now. The first kind's plan is signed then, so no signature waits in a queue. The next
 *  starts once the machine says how this one ended (`waitFor`); a run the machine never answers for stops this machine's queue (it may
 *  still be busy), never another's. `stopped` ends the queue before the next start. */
export async function runMachine(node: string, rows: readonly FleetRow[], actions: FleetActions, allow: boolean,
  waitFor: (node: string, updateId: string) => Promise<SelfUpdateFinished | undefined>,
  set: (key: string, s: RowState) => void, stopped: () => boolean): Promise<void> {
  let halted = false;
  for (const row of rows) {
    if (halted || stopped() || !row.plan) { set(row.key, { state: 'stopped' }); continue; }
    const fresh: SelfUpdatePlan[] = [];
    let refused: Refusal | undefined;
    for (const { kind } of row.kinds) {
      let p: SelfUpdatePlan;
      try {
        p = await actions.plan(node, kind, false, allow);
      } catch (e) {
        refused = refusalOf(e);
        break;
      }
      if (!(await holds(node, kind, allow, p))) { refused = { key: 'self-update-err-plan', pkg: '' }; break; }
      if (!sameRun(p, row.plan)) { refused = { key: 'self-update-all-changed', pkg: '' }; break; }
      fresh.push(p);
    }
    if (refused) { set(row.key, { state: 'failed', refusal: refused }); continue; }
    const running = fresh.reduce((n, p) => n + p.running.length, 0);
    if (!allow && running > 0) { set(row.key, { state: 'skipped', running }); continue; }
    if (stopped()) { set(row.key, { state: 'stopped' }); continue; }
    let updateId: string;
    try {
      updateId = await actions.start(node, fresh[0]!);
    } catch (e) {
      set(row.key, { state: 'failed', refusal: refusalOf(e) });
      continue;
    }
    set(row.key, { state: 'running', updateId });
    const finished = await waitFor(node, updateId);
    if (!finished) {
      set(row.key, { state: 'failed', refusal: { key: 'self-update-all-no-answer', pkg: '' } });
      halted = true;
      continue;
    }
    set(row.key, { state: 'done', finished });
  }
}
