// ADR-0019 Amendment D (t-6297 D5): restarting a machine's Agora from the window, without an update. The window signs the person's
// decision (`agora-node-restart-v1`, the same bytes as `agora_protocol::node_restart::signed_message`, vectors in
// schema/fixtures/signing/node-restart-v1.json) and sends `NodeRestart` to that machine, which checks it again itself: the device, the
// expiry, the nonce, its own policy, its supervisor and its own start time.
import type { agora } from '../gen/agora';
import { machineKey, type AgentTileModel } from '../model';
import { toHex, type Device } from './approval';
import type { MachineModel } from './view';
import { t } from '../i18n';
import { refusalSentence, UNCERTAIN, type Outcome, type Refusal } from './errorText';

const enc = new TextEncoder();

/** The capability a machine offers while it takes a restart from the window (under a supervisor that restarts it, `node.restart` on). */
export const NODE_RESTART_CAPABILITY = 'node.restart.v1';

/** The Welcome capability the hub offers when `agora supervise hub` lets the owner restart the hub without an update. */
export const HUB_RESTART_PLAIN_CAPABILITY = 'hub.restart.plain.v1';

/** How long a signed restart stays valid (the machine takes at most 5 minutes). */
export const RESTART_DECISION_MS = 2 * 60_000;

/** How long the window waits for a restarted machine's link before it says it is not back yet. */
export const RESTART_BACK_WITHIN_MS = 2 * 60_000;
/** t-10673: after a restart of the hub's own machine, how long the window waits for that machine's node to connect to the new hub
 *  before it says, calmly, that it has not yet (its agents keep running). */
export const NODE_BACK_WITHIN_MS = 60_000;

/** The signed bytes: `agora-node-restart-v1`, NUL, then F(node_id) F(expires_at_ms) F(nonce), F(x) the decimal byte length, `:`, x. */
export function nodeRestartMessage(nodeId: string, expiresAtMs: number, nonce: string): Uint8Array {
  const out: number[] = [...enc.encode('agora-node-restart-v1'), 0];
  for (const x of [nodeId, String(expiresAtMs), nonce]) {
    const bytes = enc.encode(x);
    out.push(...enc.encode(`${bytes.length}:`), ...bytes);
  }
  return new Uint8Array(out);
}

/** This device's signed decision to restart `nodeId`: the `NodeRestart` to send. */
export async function signRestart(device: Device, nodeId: string, now = Date.now()): Promise<agora.v1.INodeRestart> {
  const expiresAtMs = now + RESTART_DECISION_MS;
  const nonce = toHex(crypto.getRandomValues(new Uint8Array(16)));
  const signature = new Uint8Array(
    await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, nodeRestartMessage(nodeId, expiresAtMs, nonce) as BufferSource),
  );
  return { expiresAtMs, nonce, signerDeviceId: device.id, signature };
}

/** Whether a machine can be offered a restart from the window: the hub's own machine uses `hub.restart.plain.v1`, others `node.restart.v1`. */
export function restartable(m: Pick<MachineModel, 'online' | 'capabilities' | 'hubLocal'>, hubCanPlainRestart = false): boolean {
  if (m.hubLocal) return hubCanPlainRestart;
  return m.online && !!m.capabilities?.includes(NODE_RESTART_CAPABILITY);
}

export const RESTART_OUTCOME: Outcome = { general: 'machine-restart-err-other', notDone: 'machine-restart-not-done', uncertain: 'machine-restart-uncertain' };

/** The words of a refused restart (t-13602): its own where it has them, else what happened and whether it restarts. A refusal that can come
 *  after the restart was sent never invites a second one. */
export function restartWords(refusal: Refusal, machine?: string): string {
  const key = restartErrorKey(refusal.code);
  return key === 'machine-restart-err-other' || UNCERTAIN.has(refusal.code) ? refusalSentence(refusal, RESTART_OUTCOME, machine) : t(key);
}

/** The locale key of a restart refusal. */
export function restartErrorKey(code: string | undefined): string {
  switch (code) {
    case 'node.restart_too_soon': return 'machine-restart-err-too-soon';
    case 'node.policy_denied': return 'machine-restart-err-policy';
    case 'update.busy': return 'machine-restart-err-busy';
    case 'update.supervisor_too_old': return 'machine-restart-err-supervisor';
    case 'update.signature': return 'machine-restart-err-signature';
    case 'auth.forbidden': return 'machine-restart-err-limited';
    case 'protocol.capability_missing': return 'machine-restart-err-capability';
    case 'node.offline': case 'node.timeout': return 'machine-restart-err-offline';
    default: return 'machine-restart-err-other';
  }
}

/** The capability of a machine whose terminal holder keeps its confined agents through a restart or an update (ADR-0160 Amendment A
 *  decision 7, t-6584 step 8). A machine offers it while its `sandbox.hold` is on (the default; as the machine's Agora started), on
 *  Linux, whose holder runs the confining step, with a live holder session of link version 7 (macOS has the word of
 *  [`HOLDER_CONFINED_TERMINALS_CAPABILITY`] instead: its holder keeps terminal agents only). The count stays per machine: an agent the holder could not take still
 *  stops. */
export const HOLDER_CONFINED_CAPABILITY = 'node.holder.confined.v1';

/** ADR-0160 Amendment B: a machine whose holder keeps its confined terminal agents and not its confined adapters (macOS, on the evidence
 *  of its keeper's session). Never offered with [`HOLDER_CONFINED_CAPABILITY`], which says both and wins if a list holds both. */
export const HOLDER_CONFINED_TERMINALS_CAPABILITY = 'node.holder.confined_terminals.v1';

/** t-15499: agents of the machine run in a holder an earlier version started. Offered only while they do; it goes with the last of them. */
export const KEEPER_OLDER_CAPABILITY = 'node.keeper.older.v1';

export const keeperOlder = (m: Pick<MachineModel, 'online' | 'capabilities'>): boolean =>
  m.online && m.capabilities?.includes(KEEPER_OLDER_CAPABILITY) === true;

/** How many of a machine's running agents stop when its Agora restarts or updates, never more than the machine says run. ADR-0202
 *  decision 3: each agent's machine says whether that one is kept. F2662 (t-6439, t-6589): of an agent whose machine did not say, one confined
 *  to its folder stops, unless the machine says its holder keeps them ([`HOLDER_CONFINED_CAPABILITY`]). */
export const agentsStopping = (m: Pick<MachineModel, 'id' | 'agentsRunning' | 'capabilities'>, agents: readonly AgentTileModel[]): number =>
  stopping(m, agents).count;

/** `said`: the machine said it of at least one agent. */
function stopping(m: Pick<MachineModel, 'id' | 'agentsRunning' | 'capabilities'>, agents: readonly AgentTileModel[]) {
  const all = m.capabilities?.includes(HOLDER_CONFINED_CAPABILITY);
  // The terminals word keeps the confined agents that have a terminal; only the adapters (no terminal) stop with the node.
  const terminals = m.capabilities?.includes(HOLDER_CONFINED_TERMINALS_CAPABILITY);
  const here = agents.filter((a) => !a.closed && machineKey(a) === m.id);
  const count = here.filter((a) => (a.kept !== undefined ? !a.kept
    : !all && (a.confinement === 'worktree' || a.confinement === 'worktree-offline') && !(terminals && a.terminal === true))).length;
  return { count: Math.min(count, m.agentsRunning), said: here.some((a) => a.kept !== undefined) };
}

/** A line of the words that say what happens to a machine's agents: its locale key and the count it takes. */
export type AgentsLine = readonly [key: string, count: number];

/** What happens to a machine's agents when its Agora restarts (D4): on Windows every one ends and comes back as the machine's Resume
 *  setting says, unless the machine says of each what becomes of it. Else the terminal holder keeps them, except the ones that
 *  [`agentsStopping`] counts. */
export function restartAgentsLines(
  m: Pick<MachineModel, 'id' | 'os' | 'agentsRunning' | 'capabilities'>,
  agents: readonly AgentTileModel[],
): AgentsLine[] {
  if (m.os.toLowerCase().startsWith('windows') && !stopping(m, agents).said) return [['machine-restart-agents-windows', m.agentsRunning]];
  return agentsLines(m, agents, 'machine-restart-agents-kept', 'machine-restart-agents-confined-stop', 'machine-restart-agents-others-kept');
}

/** The same for an update (ADR-0075, ADR-0079 decision 7). */
export function updateAgentsLines(
  m: Pick<MachineModel, 'id' | 'agentsRunning' | 'capabilities'>,
  agents: readonly AgentTileModel[],
): AgentsLine[] {
  return agentsLines(m, agents, 'machine-update-agents-keep', 'machine-update-agents-confined-stop', 'machine-update-agents-others-keep');
}

function agentsLines(m: Pick<MachineModel, 'id' | 'agentsRunning' | 'capabilities'>, agents: readonly AgentTileModel[], all: string, confined: string, others: string): AgentsLine[] {
  const { count, said } = stopping(m, agents);
  if (!count) return [[all, m.agentsRunning]];
  const kept = m.agentsRunning - count;
  return [[said ? 'machine-agents-stop' : confined, count], ...(kept > 0 ? [[others, kept] as const] : [])];
}
