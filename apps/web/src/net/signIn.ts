import type { agora } from '../gen/agora';
import { toHex, type Device } from './approval';
import { num, type MachineModel } from './view';
import { t } from '../i18n';
import { refusalSentence, UNCERTAIN, type Outcome } from './errorText';

// t-606 (ADR-0092 decision 4, option A): an ACP agent nobody signed in on its machine. The machine keeps the start as a pending sign-in
// and announces how the agent signs in (`AgentSignInRequired`); the owner picks a method and this device signs it
// (`agora-agent-sign-in-v1` over the hash of the method exactly as the machine announced it; vectors in
// schema/fixtures/signing/agent-sign-in-v1.json, shared with the node). The machine checks the hash against its own copy, signs the agent
// in and starts it again under the same id (`AgentSignInEnded`).

/** The machine signs agents in from the window (it offers `agent.sign_in.v1` and the hub publishes it). */
export const canSignIn = (m: Pick<MachineModel, 'online' | 'capabilities'> | undefined): boolean =>
  !!m && m.online && !!m.capabilities?.includes('agent.sign_in.v1');

/** What a start refused as needing a sign-in tells the window that asked for it: the start window (or Give's) closes, so the sign-in
 *  card the machine's announcement brings is in front and can be used (t-621 F4). Never a reason shown in the start window. */
export const SIGN_IN_CARD = 'sign-in-card';

/** Whether a start refused with `code` by `machine` is signed in from the card: the machine keeps such a start (it signs agents in) and
 *  this window shows the card (`showsCards`: the owner's, with this device; App's own condition for `SignInRequest`). A member's window
 *  shows no card, so its start window says the refusal instead. */
export const opensSignInCard = (code: string | undefined, machine: Pick<MachineModel, 'online' | 'capabilities'> | undefined, showsCards: boolean): boolean =>
  showsCards && code === 'agent.sign_in_required' && canSignIn(machine);

/** One method as the machine announced it: kept byte for byte (its hash is what is signed); shown only through `plainText`. */
export interface SignInMethodV {
  id: string;
  name: string;
  description: string;
  /** 1: the agent signs itself in; 2: a terminal command (not run by this build's machines). */
  kind: number;
  args: string[];
  envNames: string[];
}

export interface PendingSignIn {
  node: string;
  agentId: string;
  kind: string;
  projectId: string;
  methods: SignInMethodV[];
  expiresAtMs: number;
  /** t-606 step B: the terminal a running terminal method uses (`t-signin-<agent>`), when the hub's snapshot named one. */
  terminalId?: string;
}

/** t-606 step B: a method that runs the agent's own program in a terminal on its machine. */
export const isTerminalMethod = (m: Pick<SignInMethodV, 'kind'>): boolean => m.kind === 2;

/** How many methods a window takes of one announcement, and how many pending sign-ins it keeps (as the hub: 16 per machine). */
const METHODS_MAX = 8;
export const SIGN_INS_PER_NODE = 16;
const FIELD_MAX = 200;

/** A pending sign-in from `node`'s announcement; undefined when it names no usable id or method. A method whose text is over its bound
 *  is left out whole, never cut (its hash would no longer be the machine's). */
export function pendingOf(node: string, r: agora.v1.IAgentSignInRequired | null | undefined): PendingSignIn | undefined {
  const agentId = r?.agentId ?? '';
  if (!agentId || agentId.includes('/') || agentId.length > 64) return undefined;
  const fits = (s: string) => s.length <= FIELD_MAX;
  const methods: SignInMethodV[] = [];
  for (const m of (r?.methods ?? []).slice(0, METHODS_MAX)) {
    const method = {
      id: m.id ?? '', name: m.name ?? '', description: m.description ?? '', kind: Number(m.kind ?? 0),
      args: [...(m.args ?? [])], envNames: [...(m.envNames ?? [])],
    };
    if (!method.id || !method.name || ![method.id, method.name, method.description, ...method.args, ...method.envNames].every(fits)) continue;
    methods.push(method);
  }
  if (methods.length === 0) return undefined;
  return { node, agentId, kind: r?.kind ?? '', projectId: r?.projectId ?? '', methods, expiresAtMs: num(r?.expiresAtMs) };
}

const enc = new TextEncoder();
/** `F(x)`: the decimal byte length of `x`, `:`, then `x`. */
function field(out: number[], x: string) {
  const bytes = enc.encode(x);
  out.push(...enc.encode(`${bytes.length}:`), ...bytes);
}

/** `agora-agent-sign-in-method-v1`: the method as announced (env names only, never values). */
export function methodBytes(m: SignInMethodV): Uint8Array {
  const out: number[] = [...enc.encode('agora-agent-sign-in-method-v1'), 0];
  for (const x of [m.id, m.name, m.description, String(m.kind), String(m.args.length), ...m.args, String(m.envNames.length), ...m.envNames]) field(out, x);
  return new Uint8Array(out);
}

/** `agora-agent-sign-in-v1`: what this device signs. */
export function signInMessage(node: string, agent: string, method: string, hash: Uint8Array, nonce: string, expires: number): Uint8Array {
  const out: number[] = [...enc.encode('agora-agent-sign-in-v1'), 0];
  for (const x of [node, agent, method, toHex(hash), nonce, String(expires)]) field(out, x);
  return new Uint8Array(out);
}

/** This device's signed choice of `method` for pending sign-in `p` (valid for two minutes; the machine accepts at most ten). The hash is
 *  computed here, from the method as the machine announced it. */
export async function signSignIn(device: Device, p: PendingSignIn, method: SignInMethodV) {
  const methodHash = new Uint8Array(await crypto.subtle.digest('SHA-256', methodBytes(method) as BufferSource));
  const nonce = toHex(crypto.getRandomValues(new Uint8Array(16)));
  const expiresAtMs = Date.now() + 120_000;
  const message = signInMessage(p.node, p.agentId, method.id, methodHash, nonce, expiresAtMs);
  const signature = new Uint8Array(await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message as BufferSource));
  return { agentId: p.agentId, methodId: method.id, methodHash, authorization: { deviceId: device.id, nonce, expiresAtMs, signature } };
}

/** How a sign-in ended (`AgentSignInEnded.outcome`). */
export type SignInOutcome = 'started' | 'failed' | 'expired' | 'still-required' | 'unknown';
export function outcomeOf(n: number | null | undefined): SignInOutcome {
  switch (Number(n ?? 0)) {
    case 1: return 'started';
    case 2: return 'failed';
    case 3: return 'expired';
    case 4: return 'still-required';
    default: return 'unknown';
  }
}

export const SIGN_IN_OUTCOME: Outcome = { general: 'sign-in-err-other', notDone: 'sign-in-not-sent', uncertain: 'sign-in-uncertain' };

/** The words of a refused `AgentSignIn` (t-13602): its own where it has them, else what happened and whether it was sent. */
export function signInErrorWords(code: string | undefined, params?: Readonly<Record<string, string>>, machine?: string): string {
  const key = signInErrorKey(code);
  return code && (key === 'sign-in-err-other' || UNCERTAIN.has(code)) ? refusalSentence({ code, params }, SIGN_IN_OUTCOME, machine) : t(key);
}

/** The locale key of a refused `AgentSignIn`. */
export function signInErrorKey(code: string | undefined): string {
  switch (code) {
    case 'agent.sign_in.not_pending': return 'sign-in-err-not-pending';
    case 'agent.sign_in.busy': return 'sign-in-err-busy';
    case 'agent.sign_in.method_unknown':
    case 'agent.sign_in.approval_mismatch': return 'sign-in-err-mismatch';
    case 'auth.forbidden': return 'sign-in-err-limited';
    case 'approval.signature_invalid': return 'sign-in-err-signature';
    case 'protocol.capability_missing': return 'sign-in-err-capability';
    case 'node.offline': return 'sign-in-err-offline';
    default: return 'sign-in-err-other';
  }
}
