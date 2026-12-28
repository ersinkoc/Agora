import type { TranscriptItem, WorkThought } from './transcript';
import type { CallStatus, ChatLine } from './chat';
import { toolView, type ToolAction } from './tool';

// How a conversation is laid out on screen, as data: which items form one agent turn, how a tool step is toned, how far a plan is.
// Pure, so it is tested without a page.

/** An agent's turn: what it said and did between two things a person said (or a day change). */
export type TurnItem = Exclude<TranscriptItem, { kind: 'date' } | { kind: 'user' }>;
export type Row = Exclude<TranscriptItem, TurnItem> | { kind: 'turn'; id: string; items: TurnItem[]; atMs: number };

/** When an item happened, when it says (0 when it does not). */
export function atOf(item: TranscriptItem): number {
  switch (item.kind) {
    case 'date': case 'reply': case 'thought': return item.atMs;
    case 'steps': {
      const times = [...item.lines, ...(item.thoughts ?? [])].map((x) => x.atMs).filter((ms) => ms > 0);
      return times.length ? Math.min(...times) : 0;
    }
    default: return item.line.atMs;
  }
}

/** Consecutive agent items (replies, steps, plans, diffs, notices) become one turn; a person's message or a date ends it. */
export function groupTurns(items: readonly TranscriptItem[]): Row[] {
  const out: Row[] = [];
  for (const item of items) {
    if (item.kind === 'date' || item.kind === 'user') { out.push(item); continue; }
    const prev = out[out.length - 1];
    if (prev?.kind === 'turn') {
      prev.items.push(item);
      if (prev.atMs === 0) prev.atMs = atOf(item);
    } else out.push({ kind: 'turn', id: `t${item.id}`, items: [item], atMs: atOf(item) });
  }
  return out;
}

/** t-16001: what the agent thought and the calls around it are one work line: thoughts and calls in a row become one item, which keeps the
 *  id it began with, so a fold the reader opened stays theirs while it grows. */
export function workLines(items: readonly TranscriptItem[]): TranscriptItem[] {
  const out: TranscriptItem[] = [];
  for (const item of items) {
    if (item.kind !== 'steps' && item.kind !== 'thought') { out.push(item); continue; }
    const prev = out[out.length - 1];
    const had = prev?.kind === 'steps' ? prev : undefined;
    const before = had?.lines.length ?? 0;
    const thoughts: WorkThought[] = item.kind === 'thought'
      ? [{ id: item.id, text: item.text, atMs: item.atMs, endMs: item.endMs, before }]
      : (item.thoughts ?? []).map((x) => ({ ...x, before: x.before + before }));
    const lines = item.kind === 'steps' ? item.lines : [];
    if (!had) { out.push({ kind: 'steps', id: item.id, lines, ...(thoughts.length ? { thoughts } : {}) }); continue; }
    const all = [...(had.thoughts ?? []), ...thoughts];
    out[out.length - 1] = { kind: 'steps', id: had.id, lines: lines.length ? [...had.lines, ...lines] : had.lines, ...(all.length ? { thoughts: all } : {}) };
  }
  return out;
}

/** t-16001: how long a finished turn took, from the message that began it to the last thing it did, when the entries carry times. */
export function turnMs(startMs: number, items: readonly TurnItem[]): number | undefined {
  let end = 0;
  for (const i of items) {
    if (i.kind === 'reply') end = Math.max(end, i.endMs ?? 0, i.atMs);
    else if (i.kind === 'thought') end = Math.max(end, i.endMs);
    else if (i.kind === 'steps') { for (const l of i.lines) end = Math.max(end, l.atMs); for (const x of i.thoughts ?? []) end = Math.max(end, x.endMs); }
    else end = Math.max(end, i.line.atMs);
  }
  return startMs > 0 && end - startMs >= 1000 ? end - startMs : undefined;
}

/** t-16001: the changes of a work line that stand in sight under it, as cards: the first ones that came, so one
 *  that is shown stays while more arrive. The others stay in their steps' rows. */
export const CARDS_IN_SIGHT = 3;
export function changesInSight(lines: readonly ChatLine[], attached: ReadonlyMap<number, ChatLine>): ChatLine[] {
  const diffs = lines.flatMap((l) => { const d = attached.get(l.id); return d ? [d] : []; });
  return diffs.sort((a, b) => a.id - b.id).slice(0, CARDS_IN_SIGHT);
}

/** ADR-0138: the colour a tool step is drawn in (its round icon and its segment of the group's strip): its kind's, or the red when the
 * call failed. Reading and fetching share blue, every change to files amber, a command green, a search violet; thinking and calls of no
 * known kind stay grey. The colour names the kind; the verb and the icon beside it say the same in words and shape. */
export type StepColour = 'read' | 'search' | 'edit' | 'run' | 'failed' | 'plain';
export function stepColour(action: ToolAction, status?: CallStatus): StepColour {
  if (status === 'failed') return 'failed';
  switch (action) {
    case 'read': case 'fetch': return 'read';
    case 'search': return 'search';
    case 'edit': case 'delete': case 'move': return 'edit';
    case 'run': return 'run';
    default: return 'plain';
  }
}

/** One row of a step group: a call of its own, or consecutive reads folded into one row ("Read 3 files"). */
export type StepRow<T> = { kind: 'one'; item: T } | { kind: 'reads'; items: T[] };
/** ADR-0138: two or more reads in a row that finished (or whose node sends no status) are one row; each stays reachable inside it. A read
 * that failed, still runs, waits, or carries a diff breaks the run and keeps its own row, so a red or waiting step is never hidden. So does
 * one the reader opened (`kept`): it is not taken from under their eyes when the next read ends (t-16001). */
export function foldReads<T extends { action: ToolAction; line: Pick<ChatLine, 'status'>; diff?: unknown }>(items: readonly T[], kept?: (item: T) => boolean): StepRow<T>[] {
  const out: StepRow<T>[] = [];
  let run: T[] = [];
  const flush = () => {
    if (run.length >= 2) out.push({ kind: 'reads', items: run });
    else for (const item of run) out.push({ kind: 'one', item });
    run = [];
  };
  for (const item of items) {
    const folds = item.action === 'read' && (item.line.status === undefined || item.line.status === 'completed') && !item.diff && !kept?.(item);
    if (folds) { run.push(item); continue; }
    flush();
    out.push({ kind: 'one', item });
  }
  flush();
  return out;
}

/** How far a plan is, as at most twelve bars: the done ones, the one in hand, the rest. A longer plan shares the twelve out, and never looks
 * finished, nor begun, before it is. */
export function planBars(done: number, total: number): ('done' | 'now' | 'rest')[] {
  const n = Math.min(total, 12);
  const full = Math.floor((done / Math.max(total, 1)) * n);
  return Array.from({ length: n }, (_, i) => (i < full ? 'done' : i === full ? 'now' : 'rest'));
}

/** A path as a folder and a file name (either slash), so a row can dim the one and keep the other whole. */
export function pathParts(path: string): { dir: string; base: string } {
  const cut = path.replace(/\\/g, '/').lastIndexOf('/');
  return cut < 0 ? { dir: '', base: path } : { dir: path.slice(0, cut + 1), base: path.slice(cut + 1) };
}

/** How long a call took, in ms, once the node has measured both ends (ADR-0090); undefined while it runs or when the node did not say. */
export function callMs(line: Pick<ChatLine, 'startedMs' | 'endedMs'>): number | undefined {
  const a = line.startedMs, b = line.endedMs;
  return a !== undefined && b !== undefined && b >= a ? b - a : undefined;
}

/** The last `max` lines of a call's output, and how many earlier lines are left out (the end of a run is what matters). */
export function outputTail(text: string, max: number): { text: string; hidden: number } {
  const lines = text.replace(/\n+$/, '').split('\n');
  if (lines.length <= max) return { text: lines.join('\n'), hidden: 0 };
  return { text: lines.slice(lines.length - max).join('\n'), hidden: lines.length - max };
}

/** The steps of a plan to draw: the node's own, with their status (ADR-0090), else the joined lines of an old node (no status). */
export function planSteps(line: Pick<ChatLine, 'text' | 'steps'>): { text: string; status?: StepStatus }[] {
  if (line.steps?.length) return line.steps.map((s) => ({ text: s.text, status: s.status }));
  return line.text.split('\n').filter((s) => s.trim()).map((text) => ({ text }));
}

/** The one step being worked on: the first `in_progress`, else the first not done once some are; undefined when every step is done, when
 *  nothing has started or when the plan carries no status. */
export function currentStep(status: readonly (StepStatus | undefined)[]): number | undefined {
  if (status.every((s) => s === undefined)) return undefined;
  const at = status.findIndex((s) => s === 'in_progress');
  if (at >= 0) return at;
  // Between steps (some done, none running): the next one. A plan nothing has started has no current step.
  if (!status.includes('completed')) return undefined;
  const open = status.findIndex((s) => s !== 'completed');
  return open >= 0 ? open : undefined;
}

/** A plan step's progress, when the node reports one (ADR-0090); an old node does not, and then no step is drawn done. */
export type StepStatus = 'pending' | 'in_progress' | 'completed';
export interface PlanProgress { done: number; total: number; percent: number }

/** How far a plan is. `undefined` when no step has a status: a plan without status never shows progress. */
export function planProgress(status: readonly (StepStatus | undefined)[]): PlanProgress | undefined {
  if (status.length === 0 || status.every((s) => s === undefined)) return undefined;
  const done = status.filter((s) => s === 'completed').length;
  return { done, total: status.length, percent: Math.round((done / status.length) * 100) };
}

/** Whether a tool's subject (a path the agent gave, often absolute) names the file a diff entry is about. */
const samePath = (subject: string, path: string): boolean => {
  const a = subject.replace(/\\/g, '/');
  const b = path.replace(/\\/g, '/');
  if (!a || !b) return false;
  if (a === b) return true;
  // One may be the other with a folder prefix (an absolute path against the repository path), but only when the shorter one has a folder
  // of its own: a bare name ("x.rs") names only that exact path, never "other/dir/x.rs".
  const [short, long] = a.length <= b.length ? [a, b] : [b, a];
  return short.includes('/') && long.endsWith(`/${short}`);
};

/**
 * An edit step and the diff the agent sent for the same file are one thing to read: the diff opens inside the step's row. Each diff
 * attaches to the earliest earlier edit step of its turn that names the same file and has none yet (two edits of one file get their diffs in order); a diff that matches no step stays
 * its own item. Returns the items still to draw and, per step entry id, the diff entries that belong to it.
 */
export function pairDiffs(items: readonly TurnItem[]): { items: TurnItem[]; attached: Map<number, ChatLine> } {
  const attached = new Map<number, ChatLine>();
  const kept: TurnItem[] = [];
  const edits: { id: number; subject: string }[] = [];
  for (const item of items) {
    if (item.kind === 'steps') {
      for (const l of item.lines) {
        const v = toolView(l.text);
        if (v.action === 'edit' && v.subject) edits.push({ id: l.id, subject: v.subject });
      }
    }
    if (item.kind === 'diff' && item.line.path) {
      const hit = edits.find((e) => !attached.has(e.id) && samePath(e.subject, item.line.path));
      if (hit) { attached.set(hit.id, item.line); continue; }
    }
    kept.push(item);
  }
  return { items: kept, attached };
}

/** Where an agent's pending requests are drawn: pinned above a chat composer, or (a terminal agent, or a closed chat agent that has no
 *  composer) as a bar under the pane's header. A request must always be drawn somewhere. */
export const asksUnderHeader = (agent: { terminal?: boolean; closed?: boolean }): boolean => agent.terminal !== false || !!agent.closed;

/** The first letter of an agent's name, for its avatar tile ("claude · amber" is C). */
export function initial(name: string): string {
  const c = [...name.trim()][0];
  return c ? c.toLocaleUpperCase() : '?';
}
