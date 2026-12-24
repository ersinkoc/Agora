// ADR-0161: what a running agent is doing now, in one line, as its machine last said it: the `AGENT_ACTIVITY` frame on the events
// stream (kind 7) and `AgentSnapshot.activity`. Kept beside the agents, never in them: the hub clears a line with its own frame (a
// new run, an end, its link's end) and keeps it across the same run said again, so a window follows the frames, not the events.
// `path`, `tool` and `step` are the agent's own words: untrusted, shown through `visible`, and nothing decides on them.
import { agora } from '../gen/agora.js';
import { callKindOf, type CallKind } from './chat';
import { visible } from './hidden';
import type { UiState } from '../model';

export interface ActivityV {
  kind?: CallKind;
  path: string; // the end kept when the node cut it (`cut`)
  tool: string; // an adapter's tool name, when its call has no kind
  step: string; // the plan step in progress, the start kept when cut
  cut: boolean;
  sinceMs: number;
  plan?: PlanCount; // the plan it reported this turn; absent when it reported none
}

/** Steps done of all in an agent's plan (ADR-0161 Amendment A), `total` at least 1. */
export interface PlanCount { done: number; total: number }

/** At most this many lines are kept (the hub's own bound per link is 4096 agents). */
export const MAX_ACTIVITY = 4096;
// The protocol's bounds, held again here: 256 bytes of path, 64 of tool, 120 characters of step (a few more chars than bytes is fine).
const MAX_PATH = 256, MAX_TOOL = 64, MAX_STEP = 120, MAX_ID = 300;
// The most plan steps counted, as the hub holds it.
const MAX_PLAN = 999;

/** The line in a frame or a snapshot, or none for a clear (the agent named, nothing else). A plan's count alone is a line. */
export function activityOf(line: agora.v1.AgentActivity.$Properties | null | undefined, now: number): ActivityV | undefined {
  if (!line) return undefined;
  const kind = callKindOf(line.toolKind);
  const path = visible((line.path ?? '').slice(-MAX_PATH));
  const tool = visible((line.tool ?? '').slice(0, MAX_TOOL));
  const step = visible((line.step ?? '').slice(0, MAX_STEP));
  const total = Math.min(line.planTotal ?? 0, MAX_PLAN);
  if (!kind && !path && !tool && !step && !total) return undefined;
  const since = Number(line.sinceMs?.toString() ?? 0) || 0;
  return { ...(kind ? { kind } : {}), path, tool, step, cut: !!line.cut, sinceMs: Math.min(since, now),
    ...(total ? { plan: { done: Math.min(line.planDone ?? 0, total), total } } : {}) };
}

const same = (a: ActivityV, b: ActivityV) =>
  a.kind === b.kind && a.path === b.path && a.tool === b.tool && a.step === b.step && a.cut === b.cut && a.sinceMs === b.sinceMs
  && a.plan?.done === b.plan?.done && a.plan?.total === b.plan?.total;

/** Sets, replaces or clears an agent's line (by its hub-wide id) in `lines`; whether anything changed. A line for an agent the window
 *  does not know yet is kept too (the frame can come before the agent's start reaches the window): the surfaces show a line only for
 *  a running, working agent. */
export function applyActivity(lines: Map<string, ActivityV>, line: agora.v1.AgentActivity.$Properties, now: number): boolean {
  const id = line.agentId ?? '';
  if (!id || id.length > MAX_ID) return false;
  const next = activityOf(line, now);
  if (!next) return lines.delete(id);
  const before = lines.get(id);
  if (before && same(before, next)) return false;
  if (!before && lines.size >= MAX_ACTIVITY) return false;
  lines.set(id, next);
  return true;
}

/** The line a surface shows for an agent: only while it runs and works. One that needs you is asked something (its request says
 *  what), and an idle or finished one does nothing now. */
export function shownActivity(
  lines: ReadonlyMap<string, ActivityV> | undefined, id: string, running: boolean, state: UiState,
): ActivityV | undefined {
  return running && state === 'working' ? lines?.get(id) : undefined;
}

/** Whether a line has words to say; a plan's count alone has none, so the surfaces that word a line show what they show without one. */
export const saysWhat = (a: ActivityV): boolean => !!(a.kind || a.path || a.tool || a.step);

/** A path shown in at most `max` characters: its end kept (the file name), "…" before it when cut here or by the node. */
export function shortPath(path: string, cut: boolean, max: number): string {
  if (max <= 0) return '';
  const chars = [...path];
  if (!cut && chars.length <= max) return path;
  if (cut && chars.length < max) return `…${path}`;
  const tail = max > 1 ? chars.slice(-(max - 1)).join('') : '';
  return `…${tail.replace(/^[^/\\]*[/\\]/, '')}`;
}

/** The Fluent message and its arguments that word a line (`activity-*` in web.ftl): a call by its kind and path, an adapter's tool by
 *  its name, else the plan step as the agent wrote it. `max` bounds the path or step shown. */
export function activityWords(a: ActivityV, max: number): { id: string; args: Record<string, string> } {
  if (a.kind) {
    const path = a.path ? shortPath(a.path, a.cut, max) : '';
    return path ? { id: `activity-${a.kind}`, args: { path } } : { id: `activity-${a.kind}-none`, args: {} };
  }
  if (a.tool) return { id: 'activity-tool', args: { tool: a.cut && !a.step ? `${a.tool}…` : a.tool } };
  const stepChars = [...a.step];
  const step = max <= 0 ? '' : stepChars.length > max ? `${stepChars.slice(0, max - 1).join('').trimEnd()}…`
    : a.cut ? `${a.step}…` : a.step;
  return { id: 'activity-step', args: { step } };
}
