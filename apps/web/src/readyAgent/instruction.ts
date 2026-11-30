// ADR-0096: a ready agent's instruction is its first message. The ordinary start (`AgentLaunch`) carries no prompt, so the window sends it
// with the ordinary `AgentPrompt` once the new agent is in the live view and between turns: the same command, permissions and grants as a
// message the person types. Only an agent with a conversation (ACP or adapter) gets it: the node types a prompt into a terminal agent at
// once, which could land in a sign-in or trust dialog while the program starts, so a terminal agent is started without it.
// Held in this window's memory only: a window closed before the agent is ready sends nothing. An entry stays until its send has settled:
// one that reached the machine (sent, or refused: a grant the node asks for repeats the command itself) is done; one that never left this
// window (`node.offline`, no connection) waits for the next chance, until the wait is over.
import { useSyncExternalStore } from 'react';
import type { AgentTileModel } from '../model';
import { rememberReady, type ReadyPreset } from './presets';

/** How long the window waits for a started agent to be ready before it gives the instruction up. */
export const READY_WAIT_MS = 5 * 60_000;

interface Pending { text: string; untilMs: number; sending?: boolean }
const pending = new Map<string, Pending>();
const listeners = new Set<() => void>();
let version = 0;
const changed = () => { version++; listeners.forEach((l) => l()); };

/** Waits to send `text` to `agentKey` (`<node>/<agent>`) once it is ready. An empty instruction waits for nothing. */
export function queueInstruction(agentKey: string, text: string, now = Date.now()): void {
  if (!agentKey || !text) return;
  pending.set(agentKey, { text, untilMs: now + READY_WAIT_MS });
  changed();
  // The wait ends even when nothing in the view changes (a quiet fleet), so a picker waiting for it moves on.
  setTimeout(() => {
    const p = pending.get(agentKey);
    if (p && !p.sending && Date.now() >= p.untilMs) { pending.delete(agentKey); changed(); }
  }, READY_WAIT_MS + 100);
}

export const instructionWaiting = (agentKey: string): boolean => pending.has(agentKey);

/** The instructions to send now: agents in the view with a conversation, between turns. Each is marked as being sent (and not offered
 *  again) until `settleInstruction` says how it went. An agent that turned out to have a terminal, closed, was interrupted, or is not
 *  ready in time is dropped without a message. */
export function takeDue(agents: readonly AgentTileModel[], now = Date.now()): { agent: AgentTileModel; text: string }[] {
  if (pending.size === 0) return [];
  const out: { agent: AgentTileModel; text: string }[] = [];
  let touched = false;
  for (const [key, p] of pending) {
    if (p.sending) continue;
    const agent = agents.find((a) => a.id === key);
    if (now > p.untilMs || (agent && (agent.terminal !== false || agent.closed || agent.interrupted))) { pending.delete(key); touched = true; continue; }
    if (agent && (agent.state === 'idle' || agent.state === 'finished')) { p.sending = true; out.push({ agent, text: p.text }); }
  }
  if (touched) changed();
  return out;
}

/** How a send went: `reached` the machine (done, whatever it answered), or not (it waits for the next chance). */
export function settleInstruction(agentKey: string, reached: boolean): void {
  const p = pending.get(agentKey);
  if (!p) return;
  if (reached) pending.delete(agentKey); else p.sending = false;
  changed();
}

/** Whether the command that failed with `code` never reached the machine (so the first message may be sent again). */
// Codes after which the first message waits for the next chance (within its 5 minutes) instead of being dropped: the machine was not
// reached, or the agent waits for an answer first. A full queue (8 prompts behind a turn) is not retried: more would only queue more.
const RETRY = new Set(['node.offline', 'agent.blocked']);
export const notSent = (code: string | undefined) => !code || RETRY.has(code);

/** For tests. */
export function clearInstructions(): void { pending.clear(); changed(); }

const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };
/** Re-renders when an instruction is queued or sent (the task picker waits for it before its confirmation). */
export function useInstructionVersion(): number {
  return useSyncExternalStore(subscribe, () => version, () => version);
}

/** After a ready agent started (`agentKey` is `<node>/<agent>`): it is remembered as a Helper here, and its instruction waits for it when
 *  its kind has a conversation (`level` 3 ACP or 4 adapter, as the machine listed the kind). */
export function readyStarted(agentKey: string, preset: ReadyPreset, level: number | undefined, now = Date.now()): void {
  rememberReady(agentKey);
  if (level === 3 || level === 4) queueInstruction(agentKey, preset.instruction, now);
}
