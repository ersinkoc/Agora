import { agora } from '../gen/agora.js';

// Every word the writer can emit is also covered by the shared agora-mesh/flow-words.txt fixture. True means the literal step id
// helps explain the sentence; there is no saved graph hash here, so never guess a past step's description from today's flow.
export const FLOW_HISTORY_WORDS = {
  taken: false, given: true, reopened: false, messaged: true, moved: true, set_aside: true, passed: true, failed: true,
  decided_before: true, handed_on: false, agent_not_confirmed: false, not_delivered: true,
  open: true, held: true, reported: true, given_back: true, sent_to_review: true, review_withdrawn: true, left: true, review_accepted: true, review_returned: true, gone: true,
  next: false, returned: false, blocked: true, task_gone: false, stopped: false,
} as const;
type Word = keyof typeof FLOW_HISTORY_WORDS;
type Parsed = { stepId: string; word: string; wentBack: number };
export type FlowHistoryLine = { key: `flow-word-${Word | 'unknown'}`; stepId?: string; wentBack: number };
type Entry = Pick<agora.v1.TaskHistoryEntry.$Properties, 'kind' | 'text' | 'actorAgentId'>;
const K = agora.v1.TaskHistoryKind;

function parse(text: string | null | undefined): Parsed | undefined {
  // The writer's whole format, including flow.rs::name_ok and its u32 back count. Do not recognise a matching substring of a note.
  const found = /^([a-z0-9][a-z0-9._-]{0,63}) · ([a-z][a-z_]{0,63}) · went back (0|[1-9][0-9]{0,9})$/.exec(text ?? '');
  if (!found || found[0] !== text || Number(found[3]) > 0xffff_ffff) return undefined;
  const stepId = found[1], word = found[2];
  if (!stepId || !word) return undefined;
  return { stepId, word, wentBack: Number(found[3]) };
}

export function flowHistoryLine(entry: Entry): FlowHistoryLine | undefined {
  const parsed = parse(entry.text);
  if (entry.kind !== K.TASK_HISTORY_KIND_FLOW_STEP
    && !(entry.kind === K.TASK_HISTORY_KIND_REOPENED && entry.actorAgentId?.startsWith('flow:') && parsed)) return undefined;
  if (!parsed) return { key: 'flow-word-unknown', wentBack: 0 };
  const word = parsed.word;
  if (!Object.hasOwn(FLOW_HISTORY_WORDS, word)) return { key: 'flow-word-unknown', wentBack: parsed.wentBack };
  const known = word as Word;
  return { key: `flow-word-${known}`, stepId: FLOW_HISTORY_WORDS[known] ? parsed.stepId : undefined, wentBack: parsed.wentBack };
}

/** A blocked step and its immediately following end record describe the same stop. Keep other neighbouring/unknown rows. */
export function duplicateFlowStop(previous: Entry | undefined, current: Entry): boolean {
  if (!previous || previous.kind !== K.TASK_HISTORY_KIND_FLOW_STEP || current.kind !== K.TASK_HISTORY_KIND_FLOW_STEP
    || !current.actorAgentId?.startsWith('flow:') || current.actorAgentId !== previous.actorAgentId) return false;
  const a = parse(previous.text), b = parse(current.text);
  return !!a && !!b && a.word === 'blocked' && b.word === 'blocked' && a.stepId === b.stepId && a.wentBack === b.wentBack;
}
