import { refusalSentence, type Outcome, type Refusal } from '../net/errorText';
import { t } from '../i18n';
import { createContext } from 'react';
import type { AgentTileModel } from '../model';
import { refusalKey, type ActionResult } from '../net/refusal';
import type { WorkspaceFiles } from '../net/files';

// What a chat window can ask of an agent beyond a prompt (ADR-0090). A context, so the app provides it once and the conversation screen
// (in the console, the full-size view and the phone) reads it without each of them passing it down. Absent in the gallery and the demo.
export interface ChatActions {
  // `AgentSetConfig`: set one of the agent's own settings (model, mode, effort, ...). Resolves false when the agent or node refused.
  setConfig?: (agentKey: string, configId: string, value: string) => Promise<ActionResult>;
  // `AgentCancelTurn`: end the agent's current turn (the agent stays); `dropQueue` also drops the prompts waiting behind it.
  cancelTurn?: (agentKey: string, dropQueue: boolean) => Promise<ActionResult | Refusal>;
  // Hub-wide keys of agents whose node answered a prompt in the rich form (`AgentPromptResult`): the node speaks `chat.rich`.
  rich?: ReadonlySet<string>;
  // Hub-wide keys `<node>/<approval id>` of the approvals that wait now: a control that sent a switch needing approval watches for its card to go.
  approvals?: ReadonlySet<string>;
  // t-16001: the agent's folder, for the names "@" offers; the same object for one workspace as long as the connection holds.
  files?: (agent: AgentTileModel) => WorkspaceFiles | undefined;
}
export const ChatActionsContext = createContext<ChatActions>({});

// The outcome of sending a prompt, when the app tells more than yes or no.
// `unanswered` (F518530): it was sent and no answer came, so it may have arrived.
// `params` (t-13602): what the refusal named, so the composer can say what happened.
export interface PromptResult { ok: boolean; queued?: boolean; code?: string; params?: Readonly<Record<string, string>>; unanswered?: boolean }
/** t-13602: a stopped turn's outcome when its refusal has no words of its own here. */
export const TURN_STOP_OUTCOME: Outcome = { general: 'turn-stop-failed', notDone: 'turn-stop-not-stopped', uncertain: 'turn-stop-uncertain' };
/** The words of a turn that was not stopped (t-13602): the window's own words for a refusal it knows, else what happened and whether it
 *  was stopped. A refusal that can come after the stop arrived never says it was not stopped. */
export function turnStopWords(refused: string | Refusal, machine?: string): string {
  const refusal = typeof refused === 'string' ? (refused ? { code: refused } : undefined) : refused;
  const own = refusal ? refusalKey(refusal.code) : undefined;
  return own ? t(own) : refusalSentence(refusal, TURN_STOP_OUTCOME, machine);
}

/** t-13602: a message's outcome when its refusal has no words of its own here. */
export const PROMPT_OUTCOME: Outcome = { general: 'prompt-failed', notDone: 'prompt-not-sent', uncertain: 'prompt-uncertain' };
/** Why a prompt did not go through, as the composer says it: too many waiting, the agent did not take it in time (ADR-0110), the agent
 *  stopped (ADR-0110), its answer was lost on the way (F518530, `PromptResult.unanswered`), or anything else. */
export type PromptFailure = 'full' | 'no_answer' | 'exited' | 'unanswered' | 'failed' | 'too_long';
/** t-13750: the longest message that may wait behind the agent's turn, in UTF-8 bytes, as the machine has it (agora-node supervisor
 *  `MAX_QUEUED_PROMPT_BYTES`, ADR-0090); a longer one is refused as `protocol.invalid_message`. One sent while the agent is idle has no
 *  such bound. */
export const MAX_QUEUED_PROMPT_BYTES = 64 * 1024;
export const utf8Bytes = (text: string): number => new TextEncoder().encode(text).length;
/** The failure a refusal's code says; `too_long` is the composer's own (it knows the text). */
export function promptFailure(code: string | undefined): Exclude<PromptFailure, 'too_long'> {
  switch (code) {
    case 'agent.queue_full': return 'full';
    case 'adapter.no_answer': return 'no_answer';
    case 'adapter.agent_exited': return 'exited';
    default: return 'failed';
  }
}
/** `attachmentIds` (ADR-0199 step 2b): images already uploaded to the agent's machine (`agent.attach`), sent with the text. `key`
 *  (F518530): the message's own; sent again under the same one, the agent gets it once. */
export type PromptSend = (agent: AgentTileModel, text: string, attachmentIds?: readonly Uint8Array[], key?: string) => Promise<boolean | PromptResult>;
