// t-6005 (ADR-0169 decision 7): a flow as the window shows it. `Flow` mirrors `agora_core::flow::Flow` (docs/specs/flows.md): steps in
// the file's order, each edge naming its target by index. The window draws a flow's steps as sentences, a card's place in a run as a
// short phrase, and never shows the TOML names of role slots outside Edit as text (agent-224's review): a slot reads as the role or
// agent it is bound to, or as its own name in plain words. Pure: no I/O.
import type { PlanWait } from '../net/flowPlan';
import { resetAtText, resetShortText, untilText, windowLabel } from '../net/quota';
import type { PauseReason } from './flowPause';
import { holdersAt } from './flowPaths';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { TEAM_ROLES, type TeamRoleName } from '../net/team';

export interface FlowEdge {
  /** The target step's index in `Flow.steps`. */
  to: number;
  note?: string;
  /** Adds the failing check's output after the note (an edge leaving a `branch` only). */
  tail?: boolean;
  /** For a back edge: how many times a task may take it in one run (3 when the flow gives none). */
  max?: number;
  /** For a back edge: where to go once `max` is used up; absent: the card to Blocked and the leader told. */
  exhausted?: FlowEdge;
}

export type FlowStep = { id: string } & (
  | { kind: 'take'; column: 'todo' | 'blocked'; label?: string; next: FlowEdge }
  | { kind: 'give'; slot: string; next: FlowEdge }
  | { kind: 'wait'; on: 'reported' | 'given_back' | 'review_decided'; seconds?: number; next: FlowEdge; givenBack?: FlowEdge; timeout?: FlowEdge }
  | { kind: 'check'; argv: string[]; dir: string; timeoutS: number; env: [string, string][]; metric?: { after: string; atLeast?: number; atMost?: number }; next: FlowEdge }
  | { kind: 'branch'; ifTrue: FlowEdge; ifFalse: FlowEdge }
  | { kind: 'move'; column: 'todo' | 'doing' | 'blocked'; next: FlowEdge }
  | { kind: 'message'; to: { leader: true } | { person: true } | { slot: string }; text: string; next: FlowEdge }
  | { kind: 'ask'; on: 'review' | 'go_on'; text?: string; next: FlowEdge; returned?: FlowEdge }
);
export type FlowStepKind = FlowStep['kind'];

export interface Flow { atOnce?: number; name: string; slots: string[]; steps: FlowStep[] }

/** ADR-0169 Amendment D (t-11088), as `agora_core::flow::overlap`: the first take step of `next` that could take a card a take step of one
 *  of `others` could take, the same column and the same label (without case or outer spaces) or either without one, with the other flow's name. The writer and each
 *  node refuse such a flow (`flow.overlap`); the window says it before signing. A flow it replaces is left out of `others`. */
export function flowOverlap(next: Flow, others: readonly { name: string; flow: Flow }[]): { flow: string; step: string } | undefined {
  const takes = (f: Flow) => f.steps.flatMap((s) => (s.kind === 'take' ? [s] : []));
  const plain = (label: string) => label.trim().toLowerCase();
  for (const step of takes(next)) {
    for (const other of others) {
      if (takes(other.flow).some((o) => o.column === step.column && (o.label === undefined || step.label === undefined || plain(o.label) === plain(step.label)))) {
        return { flow: other.name, step: step.id };
      }
    }
  }
  return undefined;
}

/** A role slot bound to a team role or to one agent of the team (`FlowRoleBinding`). */
export type FlowBinding = { slot: string } & ({ role: TeamRoleName } | { agent: { node: string; agent: string; name: string; firstRun?: string } });

export const DEFAULT_LOOP_MAX = 3;
export const loopMax = (edge: FlowEdge): number => edge.max ?? DEFAULT_LOOP_MAX;

/** An edge back to the step itself or an earlier one, other than a `take` (an edge to a `take` ends the task's run: not a loop). */
export function isBackEdge(flow: Flow, from: number, edge: FlowEdge): boolean {
  return edge.to <= from && flow.steps[edge.to]?.kind !== 'take';
}

/** A slot in plain words: the role or agent it is bound to, a known team role of the same name, else its own name with spaces for `-`, `_` and `.`. */
export function slotWord(slot: string, bindings: readonly FlowBinding[] = []): string {
  const b = bindings.find((x) => x.slot === slot);
  if (b && 'role' in b) return t(`team-role-${b.role}`);
  if (b && 'agent' in b) return b.agent.name;
  const role = TEAM_ROLES.find((r) => r === slot.replace(/-/g, '_'));
  if (role) return t(`team-role-${role}`);
  const plain = slot.replace(/[-_.]+/g, ' ').trim();
  return plain.charAt(0).toUpperCase() + plain.slice(1);
}

const column = (c: 'todo' | 'doing' | 'blocked'): string => t(`board-col-${c}`);

/** The command of a check as one line: its words, quoted when they hold a space. */
export function commandLine(argv: readonly string[]): string {
  return argv.map((w) => (/[\s"]/.test(w) || w === '' ? JSON.stringify(w) : w)).join(' ');
}

/** What an edge does, as a phrase: "go on to 6", "back to 2 with “…” and the check's output", "the next task". */
export function edgePhrase(flow: Flow, from: number, edge: FlowEdge): string {
  const target = flow.steps[edge.to];
  let s = target?.kind === 'take' ? t('flow-edge-next-task') : t(isBackEdge(flow, from, edge) ? 'flow-edge-back' : 'flow-edge-on', { n: edge.to + 1 });
  if (edge.note !== undefined) s = t(edge.tail ? 'flow-edge-with-note-output' : 'flow-edge-with-note', { then: s, note: visible(edge.note) });
  else if (edge.tail) s = t('flow-edge-with-output', { then: s });
  return s;
}

/** For a back edge: "at most 3 times, then set unreported work aside and notify the leader". */
export function loopPhrase(flow: Flow, from: number, edge: FlowEdge): string | undefined {
  if (!isBackEdge(flow, from, edge)) return undefined;
  const then = edge.exhausted ? edgePhrase(flow, from, edge.exhausted) : t('flow-edge-exhausted-default');
  return t('flow-edge-loop', { max: loopMax(edge), then });
}

export interface StepSentence {
  /** The step as one sentence. */
  text: string;
  /** A second, quieter line, if any. */
  sub?: string;
  /** A check's command, drawn as code after the text. */
  code?: string;
  /** A branch's two arms. */
  arms?: { passed: string; failed: string; passedLoop?: string; failedLoop?: string };
  /** Where the step goes next when that is not simply the following step. */
  then?: string;
}

/** A step of `flow` as the window says it. `bindings` turn slots into plain words. The flow's own words (a command, a folder, a label, a
 *  message, an edge's note) come from a file and are the sentence the owner signs, so a hidden or direction-changing character in them shows
 *  as its escape (`visible`). */
export function stepSentence(flow: Flow, index: number, bindings: readonly FlowBinding[] = []): StepSentence {
  const step = flow.steps[index];
  if (!step) return { text: '' };
  const who = (slot: string) => slotWord(slot, bindings);
  const then = (edge: FlowEdge): string | undefined => (edge.to === index + 1 ? undefined : t('flow-then', { then: edgePhrase(flow, index, edge) }));
  switch (step.kind) {
    case 'take':
      return { text: step.label !== undefined ? t('flow-step-take-label', { column: column(step.column), label: visible(step.label) }) : t('flow-step-take', { column: column(step.column) }), sub: t('flow-step-take-sub'), then: then(step.next) };
    case 'give': {
      const reviewer = bindings.some((b) => b.slot === step.slot && 'role' in b && b.role === 'reviewer');
      return { text: t('flow-step-give', { who: who(step.slot) }), sub: reviewer ? t('flow-step-give-reviewer-sub') : undefined, then: then(step.next) };
    }
    case 'wait': {
      const subs: string[] = [];
      if (step.on === 'reported') subs.push(t(step.givenBack ? 'flow-step-wait-given-back-sub' : 'flow-step-agent-gave-back', { then: step.givenBack ? edgePhrase(flow, index, step.givenBack) : t('flow-edge-exhausted-default') }));
      if (step.seconds !== undefined && step.timeout) {
        const then = edgePhrase(flow, index, step.timeout);
        subs.push(step.seconds % 60 === 0 ? t('flow-step-wait-timeout', { minutes: step.seconds / 60, then })
          : t('flow-step-wait-timeout-seconds', { seconds: step.seconds, then }));
      }
      return { text: t(`flow-step-wait-${step.on.replace('_', '-')}`), sub: subs.join(' · ') || undefined, then: then(step.next) };
    }
    case 'check': {
      const where = step.dir === '.' ? t('flow-step-check-root') : visible(step.dir);
      const parts = [step.timeoutS % 60 === 0 ? t('flow-step-check-sub', { dir: where, minutes: step.timeoutS / 60 })
        : t('flow-step-check-sub-seconds', { dir: where, seconds: step.timeoutS })];
      if (step.metric) parts.push(t(step.metric.atLeast !== undefined ? 'flow-step-check-at-least' : 'flow-step-check-at-most', { after: step.metric.after, bound: step.metric.atLeast ?? step.metric.atMost ?? 0 }));
      return { text: t('flow-step-check'), code: visible(commandLine(step.argv)), sub: parts.join(' · ') };
    }
    case 'branch':
      return { text: t('flow-step-branch'), arms: { passed: edgePhrase(flow, index, step.ifTrue), failed: edgePhrase(flow, index, step.ifFalse), passedLoop: loopPhrase(flow, index, step.ifTrue), failedLoop: loopPhrase(flow, index, step.ifFalse) } };
    case 'move':
      return { text: step.column === 'blocked' ? t('flow-step-set-aside') : t('flow-step-move', { column: column(step.column) }), then: then(step.next) };
    case 'message': {
      const to = 'leader' in step.to ? t('flow-to-leader') : 'person' in step.to ? t('flow-to-you') : who(step.to.slot);
      return { text: t('flow-step-message', { to, text: visible(step.text) }), then: then(step.next) };
    }
    case 'ask':
      return step.on === 'review'
        ? { text: t('flow-step-ask-review'), sub: t('flow-step-ask-review-sub', { then: step.returned ? edgePhrase(flow, index, step.returned) : t('flow-edge-run-ends') }), then: then(step.next) }
        : { text: t('flow-step-ask-go-on', { text: visible(step.text ?? '') }), sub: t('flow-step-ask-go-on-sub', { then: step.returned ? edgePhrase(flow, index, step.returned) : t('flow-edge-run-ends') }), then: then(step.next) };
  }
}

/** A task's place in a flow (`TaskSnapshot.flow_run`). */
export interface TaskFlowRun {
  name: string;
  /** The flow's version, lowercase hex. */
  sha: string;
  stepId: string;
  loopCount: number;
  /** The last edge's note: the flow's text, and a check's output when the edge asks for it. Untrusted. */
  lastNote?: string;
  /** Its two parts as the board's writer says them (t-13522); neither from an older writer, whose `lastNote` holds both. Untrusted. */
  note?: string;
  checkOutput?: string;
  state: 'running' | 'waiting' | 'paused' | 'ended';
  pausedWhy?: PauseReason;
}

export function pauseExplanation(run: TaskFlowRun): string | undefined {
  return run.state === 'paused' && run.pausedWhy ? t(`flow-pause-${run.pausedWhy}`) : undefined;
}

/** The first sentence of a pause's reason, which says what happened; the rest (what to do) stands on the Flow page. */
export const firstSentence = (text: string) => text.split(/(?<=[.!?])\s/u)[0]!;

/** The board already scopes the cards to a project and writer. A review mirrors its work card. */
export interface FlowCard {
  flowRun?: TaskFlowRun;
  flowReview?: boolean;
  fields?: { archived?: boolean | null };
  status?: string;
}
export function inHand<T extends FlowCard>(tasks: readonly T[], flow: { sha: string }) {
  return tasks.filter((x): x is T & { flowRun: TaskFlowRun } =>
    !x.flowReview && !x.fields?.archived && x.flowRun?.sha === flow.sha && x.flowRun.state !== 'ended');
}

type FlowState = { sha: string; state: string; flow?: Flow; limits?: { tasks: number }; used?: { tasks?: number }; expiresAtMs?: number };

/** A pause on a single card need not stop the flow. Only a flow with no room to take another stands still. */
export function pausedAt<T extends FlowCard>(tasks: readonly T[], flow: FlowState, now = 0) {
  if (flow.state !== 'enabled') return undefined;
  const runs = inHand(tasks, flow);
  if (!runs.length || !runs.every(x => x.flowRun.state === 'paused')) return undefined;
  if (runs.length >= (flow.flow?.atOnce ?? 1) || (flow.expiresAtMs && now >= flow.expiresAtMs)) return runs[0];
  const taken = flow.used?.tasks ?? tasks.filter(x => !x.flowReview && x.flowRun?.sha === flow.sha).length;
  return taken >= (flow.limits?.tasks || 10) ? runs[0] : undefined;
}

export function handStatus(tasks: readonly FlowCard[], flow: Flow) {
  const paused = tasks.filter(task => task.flowRun?.state === 'paused').length;
  const waiting = tasks.filter(task => {
    const run = task.flowRun;
    if (run?.state !== 'waiting') return false;
    const step = flow.steps.find(s => s.id === run.stepId);
    return step?.kind === 'ask' || (step?.kind === 'wait' && step.on === 'review_decided' && task.status === 'review');
  }).length;
  return { paused, waiting };
}

/** Which plan limit a part waits for, and when it resets. */
export const planLimitSentence = (slot: string, bindings: readonly FlowBinding[], wait: PlanWait, now: number, zone = false): string =>
  t('flow-plan-limit-line', { who: slotWord(slot, bindings), kind: wait.window, window: windowLabel(wait.window), time: untilText(wait.resetsAtMs - now), when: (zone ? resetAtText : resetShortText)(wait.resetsAtMs, now) });

/** The machines that do not trust the device a flow was signed on, as the words take them. */
export type Distrust = { count: number; machines: string };

export type RunTone = 'plain' | 'working' | 'needs';

/** A card's run line: a short phrase and its tone, and the full sentence for the tooltip. `seen`: what the window knows beside the run, the
 *  plan limit its give waits for, whether the task is in Review, the machines that refuse the give (t-17060), and the machine of a waiting
 *  check that is not connected (t-17233). */
export function runPhrase(flow: Flow | undefined, run: TaskFlowRun, bindings: readonly FlowBinding[] = [], seen: { limit?: { wait: PlanWait; now: number }; inReview?: boolean; distrust?: Distrust; offline?: string } = {}): { text: string; tone: RunTone; icon: FlowStepKind | 'paused' | 'ended'; title: string } {
  const index = flow ? flow.steps.findIndex((s) => s.id === run.stepId) : -1;
  const step = index >= 0 && flow ? flow.steps[index] : undefined;
  const title = step && flow ? t('flow-run-title', { flow: run.name, n: index + 1, step: stepSentence(flow, index, bindings).text }) : t('flow-run-title-unknown', { flow: run.name });
  if (run.state === 'paused') {
    const why = pauseExplanation(run);
    return { text: t(run.pausedWhy === 'stopped' ? 'flow-run-stopped' : (flow?.atOnce ?? 1) > 1 ? 'flow-hand-one' : 'flow-run-paused'), tone: 'plain', icon: 'paused', title: why ? `${title}\n${why}` : title };
  }
  if (run.state === 'ended') return { text: run.loopCount > 0 ? t('flow-run-ended-back', { count: run.loopCount }) : t('flow-run-ended'), tone: 'plain', icon: 'ended', title };
  if (!step || !flow) return { text: t('flow-run-in', { flow: run.name }), tone: 'plain', icon: 'take', title };
  switch (step.kind) {
    case 'take': return { text: t('flow-run-next'), tone: 'plain', icon: 'take', title };
    // Nobody has the task while the give waits (t-15884); with the plan limit it waits for, where the window can tell.
    case 'give': {
      if (run.state === 'running') return { text: t('flow-run-with', { who: slotWord(step.slot, bindings) }), tone: 'plain', icon: 'give', title };
      const { limit, distrust } = seen;
      // Before the plan limit: when that resets, the machine still refuses.
      if (distrust) return { text: t('flow-run-untrusted', distrust), tone: 'plain', icon: 'wait', title: `${title}\n${t('flow-untrusted-machines', distrust)}` };
      if (limit) return { text: t('flow-run-plan-limit', { time: untilText(limit.wait.resetsAtMs - limit.now) }), tone: 'plain', icon: 'wait', title: `${title}\n${planLimitSentence(step.slot, bindings, limit.wait, limit.now, true)}` };
      return { text: t('flow-run-waiting-for', { who: slotWord(step.slot, bindings) }), tone: 'plain', icon: 'wait', title };
    }
    case 'wait': {
      // A report handed in waits for the person's decision here, not for the part that wrote it (t-15886).
      if (step.on === 'review_decided' && seen.inReview) return { text: t('flow-run-your-review'), tone: 'needs', icon: 'ask', title };
      // The run does not carry its executed path: name a part only when every path agrees.
      const holders = holdersAt(flow)[index];
      const holder = holders?.size === 1 ? holders.values().next().value : undefined;
      return holder !== undefined ? { text: t('flow-run-with', { who: slotWord(holder, bindings) }), tone: 'plain', icon: 'wait', title } : { text: t('flow-run-waiting'), tone: 'plain', icon: 'wait', title };
    }
    // F518990: a check out is `running`; a run that stands at its check without one (its machine away after a resume) only waits.
    case 'check': return run.state === 'running'
      ? { text: t('flow-run-checking', { command: visible(commandLine(step.argv)) }), tone: 'working', icon: 'check', title }
      // t-17233: the machine it runs on is away. Said beside the wait as a fact: the run does not carry the reason.
      : seen.offline ? { text: `${t('flow-run-waiting')} · ${t('flow-check-machine-offline', { machine: seen.offline })}`, tone: 'plain', icon: 'check', title: `${title}\n${t('flow-check-machine-offline', { machine: seen.offline })}` }
      : { text: t('flow-run-waiting'), tone: 'plain', icon: 'check', title };
    case 'ask': return { text: t(step.on === 'review' ? 'flow-run-your-review' : 'flow-run-waiting-you'), tone: 'needs', icon: 'ask', title };
    default: return { text: t('flow-run-moving'), tone: 'plain', icon: step.kind, title };
  }
}

/** ADR-0169 (t-6003 Q9): who a card the flow gave back names as its giver (`TaskFields.released_by`, `Mesh::FLOW_RELEASER`). */
export const FLOW_RELEASER = 'flow';

/** A card the flow set aside: open, given back by the flow with a reason. The Blocked column holds only cards that wait on another task
 *  (ADR-0163), so it stays in Backlog or To do and the card says what happened (t-6005, t-17233). */
export function blockedByFlow(task: { status?: string; fields?: { releasedBy?: string | null; releaseReason?: string | null } | null }): boolean {
  return task.status === 'open' && task.fields?.releasedBy === FLOW_RELEASER && !!task.fields.releaseReason;
}
