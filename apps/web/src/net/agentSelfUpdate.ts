import type { agora } from '../gen/agora';
import { toHex, type Device } from './approval';
import type { MachineModel } from './view';
import { refusalOf, UNCERTAIN, type Outcome, type Refusal } from './errorText';

// ADR-0166: running an agent's own updater on a machine from the window. The machine plans it from its own manifest and the program
// it finds; the window shows every field of that plan, checks that the hash it is asked to sign is the hash of exactly those fields,
// and this device signs it (`agent-self-update-v1`; vectors in schema/fixtures/signing/agent-self-update-v1.json, shared with the
// node).

export const SELF_UPDATE_CAPABILITY = 'agent.self_update.v1';

/** The machine runs agents' own updaters (it offers `agent.self_update.v1` and the hub publishes it). */
export const canSelfUpdate = (m: Pick<MachineModel, 'online' | 'capabilities'>): boolean =>
  m.online && !!m.capabilities?.includes(SELF_UPDATE_CAPABILITY);

/** The machine's plan, field by field, in the order the signed bytes take them. */
export interface SelfUpdateAction {
  nodeId: string;
  kind: string;
  check: boolean;
  executable: string;
  argv: string[];
  fromVersion: string;
  allowWhileRunning: boolean;
}

/** A plan: the action, its hash, and the agents of the kind running now (shown, never signed). */
export interface SelfUpdatePlan { action: SelfUpdateAction; running: string[]; hash: Uint8Array }

export function planOf(r: agora.v1.IAgentSelfUpdatePlanResult | null | undefined): SelfUpdatePlan | undefined {
  if (!r || !r.kind) return undefined;
  return {
    action: {
      nodeId: r.nodeId ?? '',
      kind: r.kind ?? '',
      check: !!r.check,
      executable: r.executable ?? '',
      argv: [...(r.argv ?? [])],
      fromVersion: r.fromVersion ?? '',
      allowWhileRunning: !!r.allowWhileRunning,
    },
    running: [...(r.runningAgentIds ?? [])],
    hash: r.actionHash ? new Uint8Array(r.actionHash) : new Uint8Array(),
  };
}

const enc = new TextEncoder();
/** `F(x)`: the decimal byte length of `x`, `:`, then `x`. */
function field(out: number[], x: string) {
  const bytes = enc.encode(x);
  out.push(...enc.encode(`${bytes.length}:`), ...bytes);
}
const flag = (b: boolean) => (b ? '1' : '0');

/** `agent-self-update-action-v1`: every field of the action in order (ADR-0166 item 3). */
export function actionBytes(a: SelfUpdateAction): Uint8Array {
  const out: number[] = [...enc.encode('agent-self-update-action-v1'), 0];
  for (const x of [a.nodeId, a.kind, flag(a.check), a.executable, String(a.argv.length)]) field(out, x);
  for (const arg of a.argv) field(out, arg);
  field(out, a.fromVersion);
  field(out, flag(a.allowWhileRunning));
  return new Uint8Array(out);
}

/** `agent-self-update-v1`: what this device signs. */
export function updateMessage(node: string, kind: string, check: boolean, hash: Uint8Array, nonce: string, expires: number): Uint8Array {
  const out: number[] = [...enc.encode('agent-self-update-v1'), 0];
  for (const x of [node, kind, flag(check), toHex(hash), nonce, String(expires)]) field(out, x);
  return new Uint8Array(out);
}

/** Whether `plan.hash` is the SHA-256 of exactly the fields shown, for `node`. A window never signs a hash it did not compute itself. */
export async function planHolds(node: string, plan: SelfUpdatePlan): Promise<boolean> {
  if (plan.action.nodeId !== node || plan.hash.length !== 32) return false;
  const own = new Uint8Array(await crypto.subtle.digest('SHA-256', actionBytes(plan.action) as BufferSource));
  return own.every((b, i) => b === plan.hash[i]);
}

/** ADR-0181. A check for another executable is stale even when both print the same version. */
export async function programHash(path: string) {
  return toHex(new Uint8Array(await crypto.subtle.digest('SHA-256', enc.encode(path))));
}

/** This device's signed word on `plan` (valid for two minutes; the node accepts at most ten). */
export async function signSelfUpdate(device: Device, node: string, plan: SelfUpdatePlan) {
  const nonce = toHex(crypto.getRandomValues(new Uint8Array(16)));
  const expiresAtMs = Date.now() + 120_000;
  const message = updateMessage(node, plan.action.kind, plan.action.check, plan.hash, nonce, expiresAtMs);
  const signature = new Uint8Array(await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message as BufferSource));
  return { deviceId: device.id, nonce, expiresAtMs, signature };
}

/** The most lines of one run the window keeps (the node sends at most 400). */
export const MAX_LOG_LINES = 400;

/** One line of a running update, as the machine sent it (memory only). */
export interface SelfUpdateLine { seq: number; stderr: boolean; text: string; cut: boolean }

/** A run's lines by update id, kept in order, at most [`MAX_LOG_LINES`] each; a line seen before (same seq) is ignored. */
export function addLine(log: Map<string, SelfUpdateLine[]>, l: agora.v1.IAgentSelfUpdateOutput): Map<string, SelfUpdateLine[]> {
  const id = l.updateId ?? '';
  const seq = Number(l.seq ?? 0);
  if (!id || !seq) return log;
  const lines = log.get(id) ?? [];
  if (lines.length >= MAX_LOG_LINES || lines.some((x) => x.seq === seq)) return log;
  const next = [...lines, { seq, stderr: !!l.stderr, text: l.line ?? '', cut: !!l.cut }].sort((a, b) => a.seq - b.seq);
  return new Map(log).set(id, next);
}

/** The most runs whose lines a window keeps at once; an older run's lines go first. */
export const MAX_LOG_RUNS = 8;

/** `log` with at most [`MAX_LOG_RUNS`] runs, the oldest dropped (a `Map` keeps insertion order). The same map when nothing goes. */
export function keepRecentRuns(log: Map<string, SelfUpdateLine[]>): Map<string, SelfUpdateLine[]> {
  if (log.size <= MAX_LOG_RUNS) return log;
  return new Map([...log].slice(-MAX_LOG_RUNS));
}

/** How an update ended, as the machine recorded it (`AgentSelfUpdateFinished`). */
export interface SelfUpdateFinished {
  node: string; updateId: string; kind: string; check: boolean; from: string; to: string; latest?: string; programHash?: string; code: string; detail: string; exitCode: number;
}

/** An npm package name (`name` or `@scope/name`), the only kind of name put in a command a person copies into a shell. */
function npmName(name: string): boolean {
  const part = /^(?!\.)[A-Za-z0-9._~-]{1,214}$/;
  const [first = '', second, ...more] = name.split('/');
  return more.length === 0 && (second === undefined ? part.test(first) : first.startsWith('@') && part.test(first.slice(1)) && part.test(second));
}

/** An `allow-scripts` entry: a package name, or one with `@` and a version of `A-Z a-z 0-9 . _ ~ ^ * + -`. */
function npmEntry(entry: string): boolean {
  const at = entry.indexOf('@', 1);
  return at < 0 ? npmName(entry) : npmName(entry.slice(0, at)) && /^[A-Za-z0-9._~^*+-]{1,64}$/.test(entry.slice(at + 1));
}

/** t-6307: the command that updates an npm package with its install scripts allowed for that one install, for a person to run on
 *  the machine; empty unless `pkg` is a name npm could make (it is copied into a shell). */
export function npmUpdateCommand(pkg: string): string {
  return npmName(pkg) ? `npm install -g --allow-scripts=${pkg} ${pkg}@latest` : '';
}

/** t-6307: the command that allows `pkg`'s install scripts for good in npm's user settings, keeping the entries `allowed` lists now
 *  (npm's list as the machine read it); empty when the machine sent no list or any name is not one a shell gets as it is. */
export function npmAllowCommand(pkg: string, allowed: string | undefined): string {
  if (allowed === undefined || !npmName(pkg)) return '';
  const entries = allowed.split(',').map((e) => e.trim()).filter(Boolean);
  if (!entries.every(npmEntry)) return '';
  return `npm config set allow-scripts=${[...entries.filter((e) => e !== pkg), pkg].join(',')} --location=user`;
}

export const SELF_UPDATE_OUTCOME: Outcome = { general: 'self-update-err-other', notDone: 'self-update-not-done', uncertain: 'self-update-uncertain' };
/** A refused self-update as the window keeps it (t-13602): its own key, or the refusal when the window has only its general words for it or
 *  the update may have started after all. */
export type SelfUpdateProblem = string | Refusal;
export function selfUpdateProblem(e: unknown): SelfUpdateProblem {
  const refusal = refusalOf(e);
  const key = selfUpdateErrorKey(refusal?.code, refusal?.params?.detail);
  return refusal && (key === SELF_UPDATE_OUTCOME.general || UNCERTAIN.has(refusal.code)) ? refusal : key;
}

/** The locale key of a self-update refusal or failure (`agent.update.*` and the few others it can meet). */
export function selfUpdateErrorKey(code: string | undefined, detail?: string): string {
  const known = ['no_updater', 'policy_off', 'not_approved', 'approval_mismatch', 'running', 'in_progress', 'failed', 'timeout', 'probe_failed'];
  const tail = code?.startsWith('agent.update.') ? code.slice('agent.update.'.length) : '';
  if (tail === 'failed' && detail === 'interrupted') return 'self-update-err-interrupted';
  // t-6307: the program read its version before the run and does not start after it; npm would install it without its scripts.
  if (detail === 'no_longer_starts' && ['failed', 'probe_failed', 'timeout'].includes(tail)) return 'self-update-err-no-longer-starts';
  if (tail === 'no_updater' && detail === 'npm_scripts') return 'self-update-err-npm-scripts';
  if (known.includes(tail)) return `self-update-err-${tail.replaceAll('_', '-')}`;
  if (code === 'auth.forbidden') return 'self-update-err-limited';
  if (code === 'protocol.capability_missing') return 'self-update-err-capability';
  return 'self-update-err-other';
}
