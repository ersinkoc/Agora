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
import { newRequestKey } from '../net/requestKey';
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

interface Pending { text: string; untilMs: number; terminal: boolean; timer?: ReturnType<typeof setTimeout>; notBeforeMs?: number; sending?: boolean;
  /** F518530: the key it goes under, kept only while a try of it was never answered, so the machine sends it once. */
  key?: string }
const pending = new Map<string, Pending>();
/** The agents whose first message was typed into their input box but not entered (`reason = typed`): left for the person there. */
const leftInBox = new Set<string>();
const listeners = new Set<() => void>();
let version = 0;
const changed = () => { version++; listeners.forEach((l) => l()); };

/** Waits to send `text` to `agentKey` (`<node>/<agent>`) once it is ready: to its conversation, or (`terminal`) typed by its node's
 *  ready-screen rule. An empty instruction waits for nothing. */
export function queueInstruction(agentKey: string, text: string, now = Date.now(), terminal = false): void {
  if (!agentKey || !text) return;
  const previous = pending.get(agentKey);
  if (previous?.timer !== undefined) clearTimeout(previous.timer);
  const entry: Pending = { text, untilMs: now + READY_WAIT_MS, terminal };
  pending.set(agentKey, entry);
  changed();
  // The wait ends even when nothing in the view changes (a quiet fleet), so a picker waiting for it moves on.
  entry.timer = setTimeout(() => {
    const p = pending.get(agentKey);
    if (p === entry && !p.sending && Date.now() >= p.untilMs) { pending.delete(agentKey); changed(); }
  }, READY_WAIT_MS + 100);
}

export const instructionWaiting = (agentKey: string): boolean => pending.has(agentKey);
/** Whether `agentKey`'s first message was left typed in its input box, not sent (ADR-0145 `reason = typed`). */
export const firstMessageLeft = (agentKey: string): boolean => leftInBox.has(agentKey);
/** Whether a failed first message was typed but not entered: it is in the agent's input box, for the person. */
export const leftTyped = (code: string | undefined, params?: Readonly<Record<string, string>>) => code === 'agent.blocked' && params?.reason === 'typed';

/** The instructions to send now: agents in the view between turns (a terminal agent's once its terminal is known, and not sooner than a
 *  `not_ready` answer allows). Each is marked as being sent (and not offered again) until `settleInstruction` says how it went. An agent
 *  that is not what its entry expects (a terminal where a conversation was expected, or the other way round), closed, was interrupted,
 *  or is not ready in time is dropped without a message. */
export function takeDue(agents: readonly AgentTileModel[], now = Date.now()): { agent: AgentTileModel; text: string; key: string }[] {
  if (pending.size === 0) return [];
  const out: { agent: AgentTileModel; text: string; key: string }[] = [];
  let touched = false;
  for (const [key, p] of pending) {
    if (p.sending) continue;
    const agent = agents.find((a) => a.id === key);
    const other = agent && (p.terminal ? agent.terminal === false : agent.terminal !== false);
    if (now > p.untilMs || (agent && (other || agent.closed || agent.interrupted))) {
      if (p.timer !== undefined) clearTimeout(p.timer);
      pending.delete(key); touched = true; continue;
    }
    if (!agent || (p.terminal && agent.terminal !== true) || (p.notBeforeMs !== undefined && now < p.notBeforeMs)) continue;
    if (agent.state === 'idle' || agent.state === 'finished') { p.sending = true; p.key ??= newRequestKey(); out.push({ agent, text: p.text, key: p.key }); }
  }
  if (touched) changed();
  return out;
}

/** How a send went: `reached` the machine (done, whatever it answered), or not (it waits for the next chance, a terminal agent's at least
 *  `NOT_READY_AGAIN_MS` later). `typed`: it reached the machine and was typed into the agent's input box but not entered; the agent's
 *  pane says so (`firstMessageLeft`). `unanswered`: nobody can say whether it arrived (net/requestKey.ts). */
export function settleInstruction(agentKey: string, reached: boolean, now = Date.now(), typed = false, unanswered = false): void {
  const p = pending.get(agentKey);
  if (!p) return;
  if (reached && typed) leftInBox.add(agentKey);
  if (reached) {
    if (p.timer !== undefined) clearTimeout(p.timer);
    pending.delete(agentKey);
  }
  else {
    p.sending = false;
    if (!unanswered) p.key = undefined;
    if (p.terminal) p.notBeforeMs = now + NOT_READY_AGAIN_MS;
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

/** For tests. */
export function clearInstructions(): void {
  for (const p of pending.values()) if (p.timer !== undefined) clearTimeout(p.timer);
  pending.clear(); leftInBox.clear(); changed();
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
