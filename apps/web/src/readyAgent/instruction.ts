// ADR-0096: a ready agent's instruction is its first message. The ordinary start (`AgentLaunch`) carries no prompt, so the window sends it
// with the ordinary `AgentPrompt` once the new agent is in the live view and between turns: the same command, permissions and grants as a
// message the person types. An agent with a conversation (ACP or adapter) gets it. A terminal agent gets it only on a machine that holds
// a starting terminal agent's prompt until its screen is ready (ADR-0145: capability `prompt.startup`), and only for a kind with ready
// and typed screen rules: elsewhere the node would type it at once, where it could answer a sign-in or trust dialog while the program
// starts. Such a machine answers `agent.blocked` with `reason = not_ready` while the screen is not ready (sent again a little later)
// and `reason = typed` when the text was typed but not entered (left for the person, never sent again).
// Held in this window's memory only: a window closed before the agent is ready sends nothing. An entry stays until its send has settled:
// one that reached the machine (sent, or refused: a grant the node asks for repeats the command itself) is done; one that never left this
// window (`node.offline`, no connection) waits for the next chance, until the wait is over.
import { answerLost, newRequestKey } from '../net/requestKey';
import { useSyncExternalStore } from 'react';
import type { AgentTileModel } from '../model';
import { rememberReady, type ReadyPreset } from './presets';

/** How long the window waits for a started agent to be ready before it gives the instruction up. */
export const READY_WAIT_MS = 5 * 60_000;

/** ADR-0145 point 2: the terminal kinds whose manifest has `[[ready]]` and `[[typed]]` screen rules (the kind list does not say so yet). */
export const READY_SCREEN_KINDS: ReadonlySet<string> = new Set(['claude-code', 'codex', 'wrongstack']);
/** ADR-0145 point 1: the node holds a starting terminal agent's prompt until its screen is ready. */
export const PROMPT_STARTUP = 'prompt.startup';
/** A started agent's first message goes to its conversation (`chat`), is typed by the node's ready-screen rule (`terminal`), or is not
 *  sent (`undefined`). */
export type FirstMessage = 'chat' | 'terminal' | undefined;
/** How a new agent of `kind`, listed at `level` (3 ACP, 4 adapter), on a machine with `capabilities`, gets its first message. */
export function firstMessageFor(kind: string, level: number | undefined, capabilities: readonly string[] | undefined): FirstMessage {
  if (level === 3 || level === 4) return 'chat';
  return READY_SCREEN_KINDS.has(kind) && !!capabilities?.includes(PROMPT_STARTUP) ? 'terminal' : undefined;
}
/** After a `not_ready` answer, a terminal agent's first message is sent again no sooner than this. */
export const NOT_READY_AGAIN_MS = 3_000;

type Timer = ReturnType<typeof setTimeout>;
interface Pending {
  text: string; untilMs: number; terminal: boolean; sending?: boolean; notBeforeMs?: number;
  timer?: Timer; reveal?: Timer; retry?: Timer; visible?: boolean; seen?: boolean;
  /** F518530: reuse the key while an attempt is unanswered. */
  key?: string; uncertain?: boolean;
}
export type FirstNote = { state: 'waiting' } | { state: 'typed' | 'unknown' | 'unsent'; text: string; terminal: boolean };
const pending = new Map<string, Pending>();
const kept = new Map<string, Exclude<FirstNote, { state: 'waiting' }>>();
const listeners = new Set<() => void>();
let version = 0;
const changed = () => { version++; listeners.forEach((l) => l()); };

// A quiet agent need not produce another event after not_ready. Wake only the sender,
// not the whole window, and never while its previous call is still open.
const due = new Set<() => void>();
export function onInstructionDue(run: () => void): () => void {
  due.add(run);
  return () => { due.delete(run); };
}
const wake = () => due.forEach(run => run());

function remove(id: string) {
  const p = pending.get(id);
  if (p) {
    clearTimeout(p.timer); clearTimeout(p.reveal); clearTimeout(p.retry);
    pending.delete(id);
  }
  kept.delete(id);
}

function finish(id: string, p: Pending, state?: 'typed' | 'unknown' | 'unsent') {
  remove(id);
  if (state) kept.set(id, { state, text: p.text, terminal: p.terminal });
}

export function queueInstruction(agentKey: string, text: string, now = Date.now(), terminal = false): void {
  if (!agentKey || !text) return;
  remove(agentKey);
  const p: Pending = { text, untilMs: now + READY_WAIT_MS, terminal };
  pending.set(agentKey, p);
  p.reveal = setTimeout(() => { p.visible = true; changed(); }, 3000);
  p.timer = setTimeout(() => {
    if (!p.sending && Date.now() >= p.untilMs) {
      finish(agentKey, p, p.key ? 'unknown' : 'unsent');
      changed();
    }
  }, READY_WAIT_MS + 100);
  changed();
  wake();
}

export const instructionWaiting = (id: string): boolean => pending.has(id);
export const firstMessageLeft = (id: string): boolean => kept.get(id)?.state === 'typed';
export const leftTyped = (code: string | undefined, params?: Readonly<Record<string, string>>) => code === 'agent.blocked' && params?.reason === 'typed';
export function firstNote(id: string): FirstNote | undefined {
  return pending.get(id)?.visible ? { state: 'waiting' } : kept.get(id);
}
export function dismissFirst(id: string): void {
  if (kept.delete(id)) changed();
}
export function retryFirst(id: string): void {
  const note = kept.get(id);
  if (note?.state === 'unsent') queueInstruction(id, note.text, Date.now(), note.terminal);
}

/** Only a live, complete view can tell us an agent was removed. Its first event can
 *  arrive after the launch answer, so wait for it to have appeared once. */
export function forgetMissingInstructions(agents: readonly AgentTileModel[]): void {
  if (!pending.size && !kept.size) return;
  const ids = new Set(agents.map(a => a.id));
  let touched = false;
  for (const [id, p] of pending) {
    if (ids.has(id)) p.seen = true;
    else if (p.seen) { remove(id); touched = true; }
  }
  for (const id of kept.keys()) if (!ids.has(id)) { remove(id); touched = true; }
  if (touched) changed();
}

/** The instructions to send now: agents in the view between turns (a terminal agent's once its terminal is known, and not sooner than a
 *  `not_ready` answer allows). Each is marked as being sent (and not offered again) until `settleInstruction` says how it went. An agent
 *  that is not what its entry expects (a terminal where a conversation was expected, or the other way round), closed, was interrupted,
 *  or is not ready in time is never sent automatically after that. */
export function takeDue(agents: readonly AgentTileModel[], now = Date.now()): { agent: AgentTileModel; text: string; key: string }[] {
  if (pending.size === 0) return [];
  const out: { agent: AgentTileModel; text: string; key: string }[] = [];
  let touched = false;
  for (const [key, p] of pending) {
    if (p.sending) continue;
    const agent = agents.find((a) => a.id === key);
    const other = agent && (p.terminal ? agent.terminal === false : agent.terminal !== false);
    if (now > p.untilMs || (agent && (other || agent.closed || agent.interrupted))) {
      finish(key, p, other ? undefined : p.key ? 'unknown' : 'unsent');
      touched = true; continue;
    }
    if (!agent || (p.terminal && agent.terminal !== true) || (p.notBeforeMs !== undefined && now < p.notBeforeMs)) continue;
    if (agent.state === 'idle' || agent.state === 'finished') { clearTimeout(p.retry); p.sending = true; p.key ??= newRequestKey(); out.push({ agent, text: p.text, key: p.key }); }
  }
  if (touched) changed();
  return out;
}

/** Settle only this attempt. A late reply after sign-out or a new launch must not
 *  erase a different message that happens to have the same agent id. */
export function settleInstruction(agentKey: string, reached: boolean, now = Date.now(), typed = false, unanswered = false,
  attempt?: { key: string; offline?: boolean; refused?: boolean }): void {
  const p = pending.get(agentKey);
  if (!p || (attempt && p.key !== attempt.key)) return;
  // A local offline refusal cannot settle an earlier unanswered attempt.
  if (p.uncertain && attempt?.offline) unanswered = true;
  if (reached) {
    finish(agentKey, p, typed ? 'typed' : unanswered ? 'unknown' : attempt?.refused ? 'unsent' : undefined);
  } else if (now >= p.untilMs) {
    finish(agentKey, p, unanswered ? 'unknown' : 'unsent');
  } else {
    p.sending = false;
    p.uncertain = unanswered;
    if (!unanswered) p.key = undefined;
    if (p.terminal || attempt) p.notBeforeMs = now + NOT_READY_AGAIN_MS;
    if (attempt) p.retry = setTimeout(wake, NOT_READY_AGAIN_MS);
  }
  changed();
}

/** Whether the command that failed with `code` never reached the machine (so the first message may be sent again). */
// Codes after which the first message waits for the next chance (within its 5 minutes) instead of being dropped: the machine was not
// reached, or the agent waits for an answer first. A full queue (8 prompts behind a turn) is not retried: more would only queue more.
// `agent.blocked` with `reason = typed` is the exception: the text is in the agent's input box, left for the person, and never sent again.
const RETRY = new Set(['node.offline', 'agent.blocked']);
export const notSent = (code: string | undefined, params?: Readonly<Record<string, string>>) =>
  !code || (RETRY.has(code) && !leftTyped(code, params));

export interface FirstResult {
  reached: boolean; typed?: boolean; unanswered?: boolean; refused?: boolean; offline?: boolean;
}

// Only known refusals offer another send. A grant dialog can repeat the command
// itself, and an adapter that did not confirm the prompt may have acted on it.
const refused = new Set(['agent.queue_full', 'agent.not_found', 'node.policy_denied', 'node.resource_limit',
  'protocol.capability_missing', 'protocol.invalid_message', 'auth.forbidden']);
export function firstFailure(err: { code?: string; params?: Record<string, string>; unanswered?: boolean }): FirstResult {
  const { code, params } = err;
  if (leftTyped(code, params)) return { reached: true, typed: true };
  if (answerLost(err)) return { reached: false, unanswered: true };
  if (code && notSent(code, params)) return { reached: false, offline: code === 'node.offline' };
  return code && refused.has(code) ? { reached: true, refused: true } : { reached: true, unanswered: true };
}

/** Window memory only: clear on a change of signed-in session. */
export function clearInstructions(): void {
  for (const id of pending.keys()) remove(id);
  kept.clear(); changed();
}

const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };
/** Re-renders when an instruction is queued or sent (the task picker waits for it before its confirmation). */
export function useInstructionVersion(): number {
  return useSyncExternalStore(subscribe, () => version, () => version);
}

/** After a ready agent started (`agentKey` is `<node>/<agent>`): it is remembered as a Helper here, and its instruction waits for it when
 *  it gets a first message at all (`firstMessageFor`). */
export function readyStarted(agentKey: string, preset: ReadyPreset, first: FirstMessage, now = Date.now()): void {
  rememberReady(agentKey);
  if (first) queueInstruction(agentKey, preset.instruction, now, first === 'terminal');
}
