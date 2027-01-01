// t-15686: a flow's end, told to its owner before it comes and when it has come. Worked out from the flows the window holds (their signed
// statements name both times), so nothing is sent for it. Pure, but for the ends put off with Later, which this browser keeps.
import { flowKey, type FlowSource, type ProjectFlow } from '../flows/flowSource';
import { inHand, pausedAt, pauseExplanation, type TaskFlowRun } from '../flows/flow';
import { flowHistoryLine } from '../flows/flowHistory';
import type { agora } from '../gen/agora.js';
import { projectBoard, type BoardModel } from './view';

const HOUR = 3_600_000;
/** How long before its end a flow is told about; one signed for less than twice this, at half its time. */
export const FLOW_END_LEAD_MS = 2 * HOUR;

export interface FlowEnd {
  /** One for each signature and stage, so a flow started again is told about again. A wait's and a pause's name their cards and where each
   *  one's run stands (`waitEnded`). */
  key: string;
  /** The board's key and the flow's version there, and the board itself, for the address of its page. */
  at: string;
  sha: string;
  projectId: string;
  name: string;
  over: boolean;
  /** t-17060: it stands still at a paused task, named here, and takes no other until it is set up again. */
  paused?: { task: string; why?: string };
  unassigned?: string;
  pausedTasks?: { id: string; title: string; why?: string }[];
  endsAtMs: number;
  /** When this stage began: a window opened later shows it without a sound. */
  sinceMs: number;
  /** The tasks it has in hand. */
  tasks: number;
}

/** When a flow is first told about. */
export const flowEndDue = (f: Pick<ProjectFlow, 'issuedAtMs' | 'expiresAtMs'>): number =>
  f.expiresAtMs - Math.min(FLOW_END_LEAD_MS, (f.expiresAtMs - f.issuedAtMs) / 2);

/** The ends to tell now, the soonest first, and when to look again (the next stage of a flow in force). Only the owner's flows, and only
 *  those whose times the window knows. */
export interface GiveRead { key: string; project: string; task: string; writer?: string }
export function flowEnds(source: FlowSource | undefined, boards: readonly BoardModel[], now: number, later: ReadonlySet<string> = new Set(), history: ReadonlyMap<string, number> = new Map()): { ends: FlowEnd[]; nextAt?: number; reads?: GiveRead[] } {
  const ends: FlowEnd[] = [];
  const reads: GiveRead[] = [];
  let nextAt = Infinity;
  const seen = new Set<string>();
  for (const board of source ? boards : []) {
    const at = flowKey(board);
    if (!source || at === undefined || seen.has(at) || !source.offered(at) || source.lastKnown?.(at) || !source.owner(at)) continue;
    seen.add(at);
    const last = source.flow(at);
    const flows = new Map([...(source.flows?.(at) ?? []).filter((f) => f.state !== 'expired'), ...(last ? [last] : [])].map((f) => [f.sha, f]));
    for (const f of flows.values()) {
      // No time of the pause is known, so it is told without a sound; a flow whose time is over says that instead.
      const cards = inHand(board.tasks, f);
      const several = (f.flow?.atOnce ?? 1) > 1;
      // Only a give waiting for an agent, never a wait for a report or a decision.
      if (several && f.state === 'enabled' && now < f.expiresAtMs) for (const card of cards) {
        const run = card.flowRun;
        if (run.state !== 'waiting' || !card.taskId || !f.flow?.steps.some(step => step.id === run.stepId && step.kind === 'give')) continue;
        const key = JSON.stringify(['flow-give', at, f.sha, f.issuedAtMs, [cardOf(card)]]);
        if (!card.flowAtMs) reads.push({ key, project: board.projectId, task: card.taskId, writer: board.writer?.id });
        const since = card.flowAtMs || history.get(key);
        if (!since || later.has(key)) continue;
        const due = since + 600_000;
        if (now < due) nextAt = Math.min(nextAt, due);
        else ends.push({ key, at, sha: f.sha, projectId: board.projectId, name: f.name, over: false, endsAtMs: f.expiresAtMs,
          sinceMs: due, tasks: 1, unassigned: card.title });
      }
      const still = pausedAt(board.tasks, f, now);
      if (several && (still || f.state === 'expired' || f.state === 'budget_spent' || (f.state === 'enabled' && now >= f.expiresAtMs))
          && cards.length && cards.every(x => x.flowRun.state === 'paused') && cards.some(x => x.flowRun.pausedWhy !== 'stopped')) {
        const ids = cards.map(x => [...cardOf(x), x.flowRun.pausedWhy]).sort(([a], [b]) => a! < b! ? -1 : a! > b! ? 1 : 0);
        const key = JSON.stringify(['flow-paused', at, f.sha, f.issuedAtMs, ids]);
        const over = f.state === 'expired' || now >= f.expiresAtMs;
        if (!over) nextAt = Math.min(nextAt, f.expiresAtMs);
        const first = cards[0]!;
        if (!later.has(key)) ends.push({ key, at, sha: f.sha, projectId: board.projectId, name: f.name, over, endsAtMs: f.expiresAtMs, sinceMs: 0,
          tasks: cards.length, paused: { task: first.title, why: first.flowRun.pausedWhy },
          pausedTasks: cards.map(x => ({ id: x.id, title: x.title, why: pauseExplanation(x.flowRun) })) });
        continue;
      }
      if (!several && still && !(f.expiresAtMs && now >= f.expiresAtMs)) {
        const key = JSON.stringify(['flow-paused', at, f.sha, f.issuedAtMs, [cardOf(still)]]);
        if (f.expiresAtMs) nextAt = Math.min(nextAt, f.expiresAtMs);
        if (!later.has(key)) ends.push({ key, at, sha: f.sha, projectId: board.projectId, name: f.name, over: false, endsAtMs: f.expiresAtMs, sinceMs: 0, tasks: 1,
          paused: { task: still.title, ...(still.flowRun.pausedWhy ? { why: still.flowRun.pausedWhy } : {}) } });
        continue;
      }
      if (f.known || !(f.expiresAtMs > f.issuedAtMs)) continue;
      const running = f.state === 'enabled' || f.state === 'budget_spent';
      if (!running && f.state !== 'expired') continue;
      const due = flowEndDue(f);
      // Its writer may be away when the time runs out: the signed end holds all the same.
      const over = !running || now >= f.expiresAtMs;
      if (!over) nextAt = Math.min(nextAt, now < due ? due : f.expiresAtMs);
      if (!over && now < due) continue;
      const key = `flow-end:${at}:${f.sha}:${f.issuedAtMs}:${over ? 'over' : 'soon'}`;
      if (later.has(key)) continue;
      ends.push({ key, at, sha: f.sha, projectId: board.projectId, name: f.name, over, endsAtMs: f.expiresAtMs, sinceMs: over ? f.expiresAtMs : due,
        tasks: cards.length });
    }
  }
  ends.sort((a, b) => a.endsAtMs - b.endsAtMs || a.name.localeCompare(b.name));
  return { ends, ...(Number.isFinite(nextAt) ? { nextAt } : {}), ...(reads.length ? { reads } : {}) };
}

/** Whether a stage has just begun, so it may sound: not on a reload, or in a window opened an hour later. */
export const flowEndFresh = (e: Pick<FlowEnd, 'sinceMs'>, now: number): boolean => now - e.sinceMs < 120_000;

/** Whether the wait or pause a key names has ended on these boards: its card is there and its run is elsewhere. A board or card this window
 *  does not hold says nothing, nor does a key of another kind (the end of a flow). */
function waitEnded(key: string, boards: readonly BoardModel[]): boolean {
  let read: unknown;
  try { read = JSON.parse(key); } catch { return false; }
  if (!Array.isArray(read) || (read[0] !== 'flow-give' && read[0] !== 'flow-paused') || !Array.isArray(read[4]) || !read[4].every(Array.isArray)) return false;
  const [kind, at, sha, , cards] = read as [string, string, string, number, [id: string, step: string, loop: number][]];
  const board = boards.find((b) => flowKey(b) === at);
  return !!board && cards.some(([id, step, loop]) => {
    const card = board.tasks.find((x) => x.id === id);
    const run = card?.flowRun;
    return !!card && !(run?.sha === sha && run.state === (kind === 'flow-give' ? 'waiting' : 'paused') && run.stepId === step && run.loopCount === loop);
  });
}
const cardOf = (x: { id: string; flowRun: TaskFlowRun }) => [x.id, x.flowRun.stepId, x.flowRun.loopCount] as const;

// The ends put off with Later, for this browser's windows.
const STORE = 'agora.flowEndsLater';
const read = (): Set<string> => {
  try { const v: unknown = JSON.parse(window.localStorage.getItem(STORE) ?? '[]'); return new Set(Array.isArray(v) ? v.filter((x) => typeof x === 'string') : []); } catch { return new Set(); }
};
let held: ReadonlySet<string> | undefined;
const listeners = new Set<() => void>();
const tell = () => listeners.forEach((l) => l());
if (typeof window !== 'undefined') window.addEventListener('storage', (e) => { if (e.key === STORE || e.key === null) { held = read(); tell(); } });
export const flowEndsLater = {
  get: (): ReadonlySet<string> => (held ??= read()),
  add: (key: string): void => {
    held = new Set([...read(), ...flowEndsLater.get(), key]);
    try { window.localStorage.setItem(STORE, JSON.stringify([...held].slice(-100))); } catch { /* holds for this visit */ }
    tell();
  },
  /** Lets go of each Later whose wait or pause these boards show to have ended, so the next one is told. */
  settle: (boards: readonly BoardModel[]): void => {
    const now = flowEndsLater.get();
    const left = [...now].filter((key) => !waitEnded(key, boards));
    if (left.length === now.size) return;
    held = new Set(left);
    try { window.localStorage.setItem(STORE, JSON.stringify(left)); } catch { /* holds for this visit */ }
    tell();
  },
  subscribe: (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; },
};
/** When the flow last moved a card, read from its history by a window that found the card waiting: an edit is no step of the flow. With no
 *  such row (cut away, or an older writer), the last row of any kind. */
export function flowSince(rows: readonly agora.v1.TaskHistoryEntry.$Properties[]): number {
  const last = (of: typeof rows) => of.reduce((at, row) => Math.max(at, Number(row.atMs ?? 0)), 0);
  return last(rows.filter(flowHistoryLine)) || last(rows);
}

/** The board an end is about, found by the key of its flow, and whether it is a machine's own board that the project's page does not show
 *  (that page shows the shared one). */
export function flowEndPlace(boards: readonly BoardModel[], e: Pick<FlowEnd, 'at' | 'projectId'>): { board: BoardModel; own: boolean } | undefined {
  const main = projectBoard(boards, e.projectId);
  if (main && flowKey(main) === e.at) return { board: main, own: false };
  const board = boards.find((b) => flowKey(b) === e.at);
  return board && { board, own: true };
}
