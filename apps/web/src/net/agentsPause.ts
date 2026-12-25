// ADR-0210: a person pauses the agents of a machine, or those of one project there, before a restart. This device signs the pause and
// the Resume all (`agora-agents-pause-v1`, `agora-agents-resume-v1`, the same bytes as `agora_protocol::pause`; vectors in
// schema/fixtures/signing); the machine checks them again itself. Waiting longer, stopping now and cancelling are not signed: none of
// them can start a process.
import type { agora } from '../gen/agora';
import { sha256Hex } from './boardRecover';
import { toHex, type Device } from './approval';

const enc = new TextEncoder();

export const AGENTS_PAUSE_CAPABILITY = 'agents.pause.v1';

/** What the dialog proposes, and what one "wait longer" adds; the machine takes at most two hours. */
export const PAUSE_WAIT_MS = 5 * 60_000;
export const PAUSE_WAIT_MAX_MS = 2 * 60 * 60_000;
/** How long the signed request stays valid (the machine takes at most 5 minutes). */
const SIGNED_FOR_MS = 2 * 60_000;
/** At most this many rows and pauses are kept of what a machine says. */
const ROWS_MAX = 512;
const PAUSES_MAX = 8;

/** `AgentsPauseAfterRestart`, `AgentsPauseChangeKind`. */
export const AFTER_WAIT = 1;
export const AFTER_GO_ON = 2;
export const CHANGE_WAIT_LONGER = 1;
export const CHANGE_STOP_NOW = 2;
export const CHANGE_CANCEL = 3;

export type PausePhase = 'waiting' | 'asking' | 'stopping' | 'paused';
export type PauseEnd = 'cancelled' | 'unanswered' | 'done';
export type PauseRowState = 'wrapping-up' | 'ready' | 'needs-you' | 'paused' | 'not-stopped' | 'resumed';

export interface PauseRowV { agentId: string; state: PauseRowState; code: string }
export interface PauseV {
  id: string;
  /** Empty: every agent of the machine. */
  projectId: string;
  phase: PausePhase;
  /** The machine's clock; 0: this phase has no end. */
  endsAtMs: number;
  goOn: boolean;
  /** The display name of who asked, as the hub knows it; empty: not known, not for this person, or asked on the machine itself. */
  askedBy: string;
  rows: readonly PauseRowV[];
}

const PHASES: Record<number, PausePhase | PauseEnd> = { 1: 'waiting', 2: 'asking', 3: 'stopping', 4: 'paused', 5: 'cancelled', 6: 'unanswered', 7: 'done' };
// A word of a newer machine reads as "still working": the window then never says that a machine can be restarted when it cannot.
const ROWS: Record<number, PauseRowState> = { 1: 'wrapping-up', 2: 'ready', 3: 'needs-you', 4: 'paused', 5: 'not-stopped', 6: 'resumed' };
const over = (p: PausePhase | PauseEnd): p is PauseEnd => p === 'cancelled' || p === 'unanswered' || p === 'done';

const whole = (n: unknown): number => {
  const x = Number(n ?? 0);
  return Number.isFinite(x) && x > 0 ? x : 0;
};

/** The pause as a machine said it; `key` makes a hub-wide agent id of the machine's own. A phase this window does not know is one that
 *  still waits. */
export function pauseOf(p: agora.v1.AgentsPauseChanged.$Properties, key: (agentId: string) => string): { pause: PauseV; end?: PauseEnd } {
  const phase = PHASES[p.phase ?? 0] ?? 'waiting';
  const pause: PauseV = {
    id: p.pauseId ?? '', projectId: p.projectId ?? '', phase: over(phase) ? 'paused' : phase, endsAtMs: whole(p.endsAtMs), goOn: p.afterRestart === AFTER_GO_ON, askedBy: (p.personName ?? '').slice(0, 64),
    rows: (p.rows ?? []).slice(0, ROWS_MAX).map((r) => ({ agentId: key(r.agentId ?? ''), state: ROWS[r.state ?? 0] ?? 'wrapping-up', code: (r.code ?? '').slice(0, 64) })),
  };
  return over(phase) ? { pause, end: phase } : { pause };
}

/** The machine's pauses with one more word of it: a pause that ended goes, a known one changes in place. */
export function withPause(before: readonly PauseV[] | undefined, said: { pause: PauseV; end?: PauseEnd }): PauseV[] | undefined {
  if (!said.pause.id) return before ? [...before] : undefined;
  const at = (before ?? []).findIndex((p) => p.id === said.pause.id);
  const list = [...(before ?? [])];
  if (said.end) { if (at >= 0) list.splice(at, 1); } else if (at >= 0) list[at] = said.pause; else list.push(said.pause);
  return list.length > 0 ? list.slice(-PAUSES_MAX) : undefined;
}

/** A pause that waits or stops, or one whose agents are paused. */
export const pauseOpen = (p: PauseV): boolean => p.phase !== 'paused';

/** Whether every agent of a finished pause is stopped, so that the machine can be restarted: only for a pause of the whole machine. */
export const canRestart = (p: PauseV): boolean => p.phase === 'paused' && p.projectId === '' && p.rows.every((r) => r.state === 'paused');

/** How many of a finished pause's agents still wait. */
export const pausedCount = (p: PauseV): number => p.rows.filter((r) => r.state === 'paused').length;

function fields(domain: string, values: readonly (string | Uint8Array)[]): Uint8Array {
  const out: number[] = [...enc.encode(domain), 0];
  for (const v of values) {
    const bytes = typeof v === 'string' ? enc.encode(v) : v;
    out.push(...enc.encode(`${bytes.length}:`), ...bytes);
  }
  return new Uint8Array(out);
}

export interface PauseAsk {
  pauseId: string;
  projectId: string;
  message: string;
  offMessage: string;
  waitMs: number;
  /** 0: the machine's setting. */
  afterRestart: number;
  saveSetting: boolean;
}

const hash = async (text: string): Promise<Uint8Array> => {
  const hex = await sha256Hex(enc.encode(text));
  return Uint8Array.from(hex.match(/../g) ?? [], (b) => parseInt(b, 16));
};

export async function pauseMessage(node: string, a: PauseAsk, nonce: string, expiresAtMs: number): Promise<Uint8Array> {
  return fields('agora-agents-pause-v1', [
    node, a.pauseId, a.projectId, await hash(a.message), await hash(a.offMessage), String(a.waitMs), String(a.afterRestart), a.saveSetting ? '1' : '0', nonce, String(expiresAtMs),
  ]);
}

export function resumeMessage(node: string, pauseId: string, projectId: string, nonce: string, expiresAtMs: number): Uint8Array {
  return fields('agora-agents-resume-v1', [node, pauseId, projectId, nonce, String(expiresAtMs)]);
}

async function signed(device: Device, message: (nonce: string, expiresAtMs: number) => Uint8Array | Promise<Uint8Array>, now: number) {
  const nonce = toHex(crypto.getRandomValues(new Uint8Array(16)));
  const expiresAtMs = now + SIGNED_FOR_MS;
  const bytes = await message(nonce, expiresAtMs);
  const signature = new Uint8Array(await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, bytes as BufferSource));
  return { deviceId: device.id, nonce, expiresAtMs, signature };
}

export const newPauseId = (): string => toHex(crypto.getRandomValues(new Uint8Array(16)));

/** The signed `AgentsPause` for the machine `node`. */
export async function signPause(device: Device, node: string, ask: PauseAsk, now = Date.now()): Promise<agora.v1.IAgentsPause> {
  return { ...ask, authorization: await signed(device, (nonce, end) => pauseMessage(node, ask, nonce, end), now) };
}

/** The signed "Resume all" of one pause on the machine `node`. */
export async function signPauseResume(device: Device, node: string, pauseId: string, projectId: string, now = Date.now()): Promise<agora.v1.IAgentsResume> {
  return { pauseId, projectId, authorization: await signed(device, (nonce, end) => resumeMessage(node, pauseId, projectId, nonce, end), now) };
}
