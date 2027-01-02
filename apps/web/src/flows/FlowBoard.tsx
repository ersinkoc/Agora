// t-6005 (ADR-0169 decision 7, docs/ux/flows.md): a flow on the board. The board's flow line over the columns, a card's run line under its
// chips, a card's Flow section in its details, and Stop's confirmation. Everything here reads the window's flow source and draws nothing
// without it. Words follow the UI vocabulary: Flow, Step, Went back, Stop.
import { useEffect, useRef, useState } from 'react';
import { Icon, type IconName } from '../components/Icon';
import { Button, ConfirmDialog, Pill, type Tone } from '../components/kit';
import type { DialogFocusTarget, DialogReturnFocus } from '../components/kit/dialogFocus';
import { t } from '../i18n';
import { sharedRefusal } from '../net/errorText';
import { resetAtText, resetShortText, untilText } from '../net/quota';
import { visible } from '../net/hidden';
import { visibleText } from '../net/untrustedText';
import { hubNow } from '../net/hubClock';
import { useMinute } from '../net/minute';
import type { PlanWait } from '../net/flowPlan';
import { blockedByFlow, firstSentence, inHand, handStatus, pausedAt, pauseExplanation, planLimitSentence, runPhrase, slotWord, stepSentence, type Distrust, type FlowCard, type TaskFlowRun } from './flow';
import { latePart } from '../components/UpdatedNotice';
import { SetupFlowButton } from './SetupFlowButton';
import { STEP_ICON } from './FlowSteps';
import { flowOfRun, useProjectFlow, type FlowSource, type FlowState, type ProjectFlow } from './flowSource';
import { holdersAt } from './flowPaths';
import { flowReviewNotice } from './flowReview';
import './flows.css';

const SpecialistNotice = latePart(() => import('./SpecialistFlow').then(m => ({ default: m.SpecialistNotice })), { small: 'rounded-s border border-line bg-surface-1 px-3 py-2' });

const STATE_TONE: Record<FlowState, Tone> = { enabled: 'working', budget_spent: 'needs', stopped: 'plain', expired: 'plain', replaced: 'plain' };

/** `paused`: the flow is in force but stands still at a paused task (`pausedAt`), which is paused for the person, not running. `still`: no
 *  machine of its parts takes its work (`FlowSource.standsStill`), so it does not run either (t-17060). */
export function FlowStatePill({ state: said, paused, still }: { state: FlowState; paused?: boolean; still?: boolean }) {
  if (still && !paused && said === 'enabled') return <Pill>{t('flow-state-still')}</Pill>;
  const state = paused ? 'budget_spent' : said;
  return <Pill tone={STATE_TONE[state]}>{t(`flow-state-${state.replace('_', '-')}`)}</Pill>;
}

/** Older writers omit usage. Count their cards only while in force, before the writer releases them. */
export function tasksTaken(tasks: readonly FlowCard[], flow: ProjectFlow): number | undefined {
  if (!flowInForce(flow)) return undefined;
  return tasks.filter((task) => !task.flowReview && task.flowRun?.sha === flow.sha).length;
}

/** The facts one by one, most needed first: the board's line drops them from the end when it is narrow (until, then the checks). */
export function flowFactParts(flow: ProjectFlow, now: number, taken?: number): string[] {
  // Set up before this window opened: it says so, and nothing of limits or end it does not know (agent-224, S5b).
  if (flow.known) return [t('flow-facts-earlier')];
  const { limits, used } = flow;
  const tasks = used?.tasks ?? taken;
  const checks = used?.checksThisHour;
  const full = flowAtLimit(flow, taken);
  const parts = [
    full.tasks ? t('flow-facts-tasks-full', { limit: limits.tasks })
      : tasks !== undefined ? t('flow-facts-tasks-used', { used: tasks, limit: limits.tasks }) : t('flow-facts-tasks', { limit: limits.tasks }),
    full.checks ? t('flow-facts-checks-full', { limit: limits.checksPerHour })
      : checks !== undefined ? t('flow-facts-checks-used', { used: checks, limit: limits.checksPerHour }) : t('flow-facts-checks', { limit: limits.checksPerHour }),
  ];
  if (flow.state === 'enabled') parts.push(t('flow-facts-until', { time: resetShortText(flow.expiresAtMs, now) }));
  return parts;
}

const listed = (names: readonly string[]): string =>
  new Intl.ListFormat(document.documentElement.lang || undefined, { type: 'conjunction' }).format(names.map(visible));

/** t-17060: the machines that do not trust the device that signed a flow in force; with a `slot`, those that keep that part from starting. */
function distrustOf(source: FlowSource | undefined, flow: ProjectFlow, slot?: string): Distrust | undefined {
  if (source?.lastKnown?.(flow.key)) return;
  const names = source?.untrusted?.(flow, slot) ?? [];
  return names.length > 0 ? { count: names.length, machines: listed(names) } : undefined;
}

/** The same as one sentence. */
export function untrustedLine(source: FlowSource | undefined, flow: ProjectFlow): string | undefined {
  const d = distrustOf(source, flow);
  return d && t('flow-untrusted-machines', d);
}

/** What tells flows of one name apart: the label a flow takes, or its column where it takes any. Nothing for a name that stands alone, or a
 *  flow whose steps this window does not know. */
function flowTold(flow: ProjectFlow, among: readonly ProjectFlow[]): string | undefined {
  if (!among.some((f) => f.sha !== flow.sha && f.name === flow.name)) return undefined;
  const takes = flow.flow?.steps.flatMap((s) => (s.kind === 'take' ? [s.label ? visible(s.label) : t(s.column === 'todo' ? 'board-col-todo' : 'board-col-blocked')] : [])) ?? [];
  return takes.length > 0 ? [...new Set(takes)].join(', ') : undefined;
}

/** The same beside the flow's name; a long one is cut, never the state after it. */
export function FlowTold({ flow, among }: { flow: ProjectFlow; among: readonly ProjectFlow[] }) {
  const told = flowTold(flow, among);
  return told ? <span className="min-w-0 max-w-full truncate text-caption text-muted" title={told} data-flow-told="">· {told}</span> : null;
}

/** For the line of several flows: a sentence for each device and set of machines, with the flows it is true of. */
function untrustedLines(source: FlowSource, flows: readonly ProjectFlow[]): string[] {
  const groups = new Map<string, { flows: ProjectFlow[]; distrust: Distrust }>();
  for (const flow of flows) {
    const distrust = distrustOf(source, flow);
    if (!distrust) continue;
    const key = `${flow.signer ?? ''} ${distrust.machines}`;
    groups.set(key, { distrust, flows: [...groups.get(key)?.flows ?? [], flow] });
  }
  // True of all of them, the names alone will do: the line names each above.
  const named = (f: ProjectFlow, all: boolean) => { const told = all ? undefined : flowTold(f, flows); return told ? `${f.name} · ${told}` : f.name; };
  return [...groups.values()].map(({ flows: of, distrust }) => of.length > 1
    ? t('flow-line-many-untrusted', { count: of.length, name: listed([...new Set(of.map((f) => named(f, of.length === flows.length)))]), machines: distrust.machines })
    : t('flow-line-task-why', { title: visible(named(of[0]!, false)), reason: t('flow-untrusted-machines', distrust) }));
}

/** t-15884: the parts of a running flow with every agent at a plan limit, and the limit each waits for. */
export function planWaits(source: FlowSource, flow: ProjectFlow, now: number): { slot: string; wait: PlanWait }[] {
  if (source.lastKnown?.(flow.key) || flow.state !== 'enabled' || !source.planLimit) return [];
  const slots = new Set(flow.flow?.steps.flatMap((s) => (s.kind === 'give' ? [s.slot] : [])));
  return [...slots].flatMap((slot) => {
    const wait = source.planLimit?.(flow, slot, now);
    return wait ? [{ slot, wait }] : [];
  });
}

/** Each of them as a fact of the flow's line. */
export const planFacts = (flow: ProjectFlow, waits: readonly { slot: string; wait: PlanWait }[], now: number): string[] =>
  waits.map(({ slot, wait }) => t('flow-facts-plan-limit', { who: slotWord(slot, flow.bindings), time: untilText(wait.resetsAtMs - now) }));

/** What a waiting give of `run` waits for: undefined unless it stands at a give, waiting, with every agent of the part at a limit. */
function limitOfRun(source: FlowSource | undefined, flow: ProjectFlow | undefined, run: TaskFlowRun, now: number): { wait: PlanWait; now: number; slot: string } | undefined {
  const step = run.state === 'waiting' ? flow?.flow?.steps.find((s) => s.id === run.stepId) : undefined;
  if (!source || !flow || source.lastKnown?.(flow.key) || step?.kind !== 'give') return undefined;
  const wait = source.planLimit?.(flow, step.slot, now);
  return wait && { wait, now, slot: step.slot };
}

/** The machines that keep a waiting give of `run` from its part (t-17060). */
function distrustOfRun(source: FlowSource | undefined, flow: ProjectFlow | undefined, run: TaskFlowRun): Distrust | undefined {
  const step = run.state === 'waiting' ? flow?.flow?.steps.find((s) => s.id === run.stepId) : undefined;
  return flow && step?.kind === 'give' ? distrustOf(source, flow, step.slot) : undefined;
}

/** The machine a waiting check of `run` runs on, while it is not connected (t-17233). Only where every path of the flow leaves the task with
 *  one part and the card's own agent does that part: a check runs with the agent the flow gave the work to last. */
function offlineOfRun(source: FlowSource | undefined, flow: ProjectFlow | undefined, run: TaskFlowRun, agentId: string | undefined): string | undefined {
  const index = run.state === 'waiting' ? flow?.flow?.steps.findIndex((s) => s.id === run.stepId) ?? -1 : -1;
  if (!agentId || !flow?.flow || flow.flow.steps[index]?.kind !== 'check') return undefined;
  const holders = holdersAt(flow.flow)[index];
  const slot = holders?.size === 1 ? holders.values().next().value : undefined;
  return slot === undefined ? undefined : source?.offlineHolder?.(flow, slot, agentId);
}

/** t-6579: which limits a running flow has reached: all its tasks taken, or all of this hour's checks used. */
export function flowAtLimit(flow: ProjectFlow, taken?: number): { tasks: boolean; checks: boolean } {
  if (flow.state !== 'enabled' || flow.known) return { tasks: false, checks: false };
  const tasks = flow.used?.tasks ?? taken;
  const checks = flow.used?.checksThisHour;
  return { tasks: tasks !== undefined && tasks >= flow.limits.tasks, checks: checks !== undefined && checks >= flow.limits.checksPerHour };
}

/** Why a flow that is not running stopped, in a sentence. */
export function flowEndLine(flow: ProjectFlow, now: number): string {
  const time = resetShortText(flow.changedAtMs, now);
  switch (flow.state) {
    case 'budget_spent': return flow.known ? t('flow-line-budget-spent-all') : t('flow-line-budget-spent', { tasks: flow.limits.tasks });
    case 'expired': return t('flow-line-expired', { time });
    case 'stopped': return t('flow-line-stopped', { time });
    default: return '';
  }
}

/** Stop's one question: the whole flow, or one task's run. */
export function StopFlowDialog({ open, flow, task, onCancel, onStop, returnFocus, fallbackFocus }: {
  open: boolean; flow: ProjectFlow; task?: { title: string; holder?: string }; onCancel: () => void; onStop: () => void;
} & DialogReturnFocus) {
  return <ConfirmDialog open={open} icon="stopCircle" returnFocus={returnFocus} fallbackFocus={fallbackFocus}
    title={task ? t('flow-stop-task-title') : t('flow-stop-title', { name: flow.name })}
    body={task ? (task.holder ? t('flow-stop-task-body-held', { title: visibleText(task.title), agent: visible(task.holder) }) : t('flow-stop-task-body', { title: visibleText(task.title) })) : t('flow-stop-body')}
    cancel={t('give-cancel')} confirm={t(task ? 'flow-stop-task' : 'flow-stop')} onCancel={onCancel} onConfirm={onStop} />;
}

/** Stop as a button with its question, for the owner while the flow runs. */
export function StopFlowButton({ source, flow, task, size = 'sm', wide, fallbackFocus }: {
  source: FlowSource; flow: ProjectFlow; task?: { id: string; title: string; holder?: string }; size?: 'sm' | 'md'; wide?: boolean;
  fallbackFocus: DialogFocusTarget;
}) {
  const opener = useRef<HTMLButtonElement>(null);
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  // A refused stop: its own words where the window has some (a words key other than the general one), the shared error words for the
  // refusal itself (t-11993; FlowStop rejects with it only where flowRefusal has just its general key, 'flow-setup-failed', so that key
  // is passed as both key and general one), else the general failure.
  const [failed, setFailed] = useState<{ refusal: unknown }>();
  const ownWords = typeof failed?.refusal === 'string' && failed.refusal !== 'flow-setup-failed' ? failed.refusal : undefined;
  const spentStopRefused = flow.state === 'budget_spent' && (ownWords === 'flow-refused-not-enabled' || ownWords === 'flow-refused-task-ended'
    || (typeof failed?.refusal === 'object' && failed.refusal !== null && (failed.refusal as { code?: string }).code === 'flow.not_enabled'));
  const busyRef = useRef(false);
  const genRef = useRef(0);
  const canStop = !!(source.stop && source.owner(flow.key) && !source.lastKnown?.(flow.key) && flowInForce(flow));
  const taskId = task?.id ?? '';
  useEffect(() => {
    genRef.current += 1;
    busyRef.current = false;
    setAsking(false);
    setBusy(false);
    setFailed(undefined);
    return () => { genRef.current += 1; busyRef.current = false; };
  }, [flow.key, flow.sha, taskId, canStop]);
  if (!canStop || !source.stop) return null;
  const stop = source.stop;
  const confirm = () => {
    if (busyRef.current || source.lastKnown?.(flow.key)) return;
    busyRef.current = true;
    const gen = genRef.current;
    setAsking(false);
    setBusy(true);
    stop(flow.key, flow.sha, task?.id)
      .catch((refusal: unknown) => { if (genRef.current === gen) setFailed({ refusal }); })
      .finally(() => { if (genRef.current === gen) { busyRef.current = false; setBusy(false); } });
  };
  return <>
    <Button ref={opener} size={size} variant={task ? 'secondary' : wide ? 'danger-ghost' : 'secondary'} className={wide ? 'w-full justify-center' : undefined}
      disabled={busy} data-flow-stop={task ? 'task' : 'flow'} onClick={() => { setFailed(undefined); setAsking(true); }}>
      <Icon name="stopCircle" className="size-3.5" />{t(task ? 'flow-stop-task' : wide ? 'flow-stop' : 'flow-stop-short')}
    </Button>
    {failed && <span role="alert" className="text-caption text-danger">{spentStopRefused ? t('flow-stop-budget-refused') : ownWords ? t(ownWords)
      : sharedRefusal('flow-setup-failed', 'flow-setup-failed', failed.refusal) ?? t('flow-stop-failed')}</span>}
    <StopFlowDialog open={asking} flow={flow} task={task} returnFocus={() => opener.current} fallbackFocus={fallbackFocus} onCancel={() => setAsking(false)} onStop={confirm} />
  </>;
}

/** A flow in force: running, or paused at its limits. */
export const flowInForce = (f: ProjectFlow): boolean => f.state === 'enabled' || f.state === 'budget_spent';

/** The board's flow line: the flow in force, or the one that just ended, over the columns. With several in force (ADR-0169 Amendment D)
 *  it names them, each with its state, and Open: each is stopped on the Flow page. */
export function BoardFlowLine({ flowKey, tasks, onOpen }: { flowKey: string | undefined; tasks: readonly (FlowCard & { title?: string })[]; onOpen: () => void }) {
  const { source, flow, flows } = useProjectFlow(flowKey);
  const lastKnown = flowKey === undefined ? undefined : source?.lastKnown?.(flowKey);
  const flowControl = useRef<HTMLButtonElement>(null);
  const many = flows.filter(flowInForce);
  const now = source?.now ?? hubNow();
  const waits = source ? many.map((f) => planFacts(f, planWaits(source, f, now), now)) : [];
  useMinute(waits.some((w) => w.length > 0));
  if (lastKnown && source && (flow || many.length > 0)) return <div className="flow-line" data-flow-line="last-known" data-flow-last-known={lastKnown}>
    <Icon name="machine" className="size-4 flex-none text-muted" />
    <span className="flow-line__main"><b className="flow-line__name">{(many.length ? many : flow ? [flow] : []).map(f => f.name).join(' · ')}</b>
      <span className="flow-line__fact text-muted">{t('flow-last-known')}</span>
      <span className="flow-line__whole text-caption text-muted">{t(lastKnown === 'offline' ? 'flow-machine-offline' : 'flow-machine-reconnecting')}</span></span>
    <Button ref={flowControl} size="sm" variant="ghost" data-flow-open="" onClick={onOpen}>{t('flow-open')}</Button>
  </div>;
  if (source && many.length > 1) {
    const paused = many.some((f) => f.state === 'budget_spent' || pausedAt(tasks, f, now));
    const distrust = untrustedLines(source, many.filter((f) => !pausedAt(tasks, f, now)));
    return <div className={`flow-line flow-line--many ${paused ? 'flow-line--paused' : ''}`} data-flow-line="many" data-flow-untrusted={distrust.length > 0 ? '' : undefined}>
      <Icon name={paused ? 'warn' : 'flow'} className={`size-4 flex-none ${paused ? 'text-needs-you' : 'text-muted'}`} />
      <span className="flow-line__main flow-line__main--many">
        <b className="flow-line__name">{t('flow-line-many', { count: many.length })}</b>
        {many.map((f, i) => <span key={f.sha} className="flow-line__fact inline-flex min-w-0 flex-wrap items-center gap-x-1" data-flow-line-flow={f.sha} title={waits[i]?.join(' · ') || undefined}>
          <span className="truncate">{f.name}</span><FlowTold flow={f} among={many} />
          <FlowStatePill state={f.state} paused={!!pausedAt(tasks, f, now)} still={source.standsStill?.(f)} />{handLine(tasks, f)}</span>)}
      </span>
      <Button ref={flowControl} size="sm" variant="ghost" data-flow-open="" onClick={onOpen}>{t('flow-open')}</Button>
      {distrust.map((line) => <span key={line} className="flow-line__whole" data-flow-line-untrusted="">{line}</span>)}
    </div>;
  }
  if (!source || !flow || flow.state === 'replaced') return null;
  const running = flow.state === 'enabled';
  const taken = tasksTaken(tasks, flow);
  const still = pausedAt(tasks, flow, now);
  const why = still && pauseExplanation(still.flowRun);
  const distrust = running && !still ? untrustedLine(source, flow) : undefined;
  const hand = handLine(tasks, flow);
  const parts = hand ? [hand, ...(distrust ? [distrust] : running ? [...waits.flat(), ...flowFactParts(flow, now, taken)] : [flowEndLine(flow, now)])] : distrust ? [distrust] : still ? [why ? t('flow-line-task-why', { title: visibleText(still.title ?? ''), reason: firstSentence(why) }) : t('flow-line-task-paused', { title: visibleText(still.title ?? '') })] : running ? [...waits.flat(), ...flowFactParts(flow, now, taken)] : [flowEndLine(flow, now)];
  const facts = parts.join(' · ');
  const full = flowAtLimit(flow, taken);
  const paused = flow.state === 'budget_spent' || !!still;
  return <>
    {running && flow.specialists && source.specialistsOffered?.(flow.key) &&
      <SpecialistNotice source={source} flow={flow} />}
    <div className={`flow-line ${paused ? 'flow-line--paused' : ''} ${still || distrust || hand ? 'flow-line--still' : ''}`} data-flow-line={flow.state} data-flow-paused={still ? '' : undefined} data-flow-untrusted={distrust ? '' : undefined}>
      <Icon name={paused ? 'warn' : 'flow'} className={`size-4 flex-none ${paused ? 'text-needs-you' : 'text-muted'}`} />
      <span className="flow-line__main">
        <b className="flow-line__name">{t('flow-line-name', { name: flow.name })}</b>
        <FlowStatePill state={flow.state} paused={!!still} still={source.standsStill?.(flow)} />
        <span className={`flow-line__facts${full.tasks || full.checks ? ' flow-line__facts--full' : ''}${running && waits.flat().length ? ' flow-line__facts--waits' : ''}`} title={facts}>{parts.map((p, i) => <span key={i} className="flow-line__fact" data-flow-fact={i}>{i > 0 && <span className="flow-line__dot"> · </span>}{p}</span>)}</span>
      </span>
      <Button ref={flowControl} size="sm" variant="ghost" data-flow-open="" onClick={onOpen}>{t('flow-open')}</Button>
      <StopFlowButton source={source} flow={flow} fallbackFocus={() => flowControl.current} />
      {(!running || still) && source.enable && <SetupFlowButton source={source} flowKey={flow.key} current={flow} fallbackFocus={() => flowControl.current} label={t('flow-setup-again')} variant={paused ? 'primary' : 'secondary'} />}
      {!flowInForce(flow) && source.dismiss && <Button size="sm" variant="ghost" className="flow-line__dismiss" aria-label={t('flow-line-dismiss')} onClick={() => source.dismiss?.(flow.key)}><Icon name="close" className="size-3.5" /></Button>}
    </div>
  </>;
}

const RUN_ICON: Record<string, IconName> = { ...STEP_ICON, paused: 'stopCircle', ended: 'wentBack' };

/** A card's run line: where the task is in its flow, and how many times it went back. The phrase wraps to two lines; the whole sentence is
 *  in its title. */
export function FlowRunLine({ flowKey, run, inReview, ownerId }: { flowKey: string | undefined; run: TaskFlowRun; inReview?: boolean; ownerId?: string }) {
  const { source, flow, flows } = useProjectFlow(flowKey);
  const lastKnown = flowKey === undefined ? undefined : source?.lastKnown?.(flowKey);
  const sameFlow = flowOfRun(flows, flow, run);
  const limit = limitOfRun(source, sameFlow, run, source?.now ?? hubNow());
  useMinute(!!limit);
  const p = runPhrase(sameFlow?.flow, run, sameFlow?.bindings, { limit, inReview, distrust: distrustOfRun(source, sameFlow, run), offline: offlineOfRun(source, sameFlow, run, ownerId) });
  return (
    <span className={`flow-run flow-run--${lastKnown ? 'plain' : p.tone}`} title={lastKnown ? `${t('flow-last-known')}: ${p.title}\n${t(lastKnown === 'offline' ? 'flow-machine-offline' : 'flow-machine-reconnecting')}` : p.title} data-flow-run={run.stepId} data-flow-last-known={lastKnown}>
      <Icon name={RUN_ICON[p.icon] ?? 'flow'} className="size-3.5 flex-none" />
      <span className="flow-run__text" dir="auto">{lastKnown ? `${t('flow-last-known')}: ${p.text}` : p.text}</span>
      {run.loopCount > 0 && run.state !== 'ended' && <span className="flow-run__back" title={t('flow-run-went-back', { count: run.loopCount })}
        aria-label={t('flow-run-went-back', { count: run.loopCount })}><Icon name="wentBack" className="size-3" />{run.loopCount}</span>}
    </span>
  );
}

export function GiveBackToFlow({ onClick, disabled }: { onClick: () => void; disabled?: boolean }) {
  return <Button size="sm" variant="secondary" className="justify-self-start" data-flow-return="" onClick={onClick} disabled={disabled}>
    <Icon name="wentBack" className="size-3.5" />{t('flow-return-task')}
  </Button>;
}

/** The step a run is on, as a numbered sentence; nothing where this window does not know the run's own flow version or the step in it. */
function stepLine(flow: ProjectFlow | undefined, run: TaskFlowRun): string | undefined {
  const index = flow?.flow?.steps.findIndex((s) => s.id === run.stepId) ?? -1;
  if (!flow?.flow || index < 0) return undefined;
  const step = stepSentence(flow.flow, index, flow.bindings);
  return t('flow-section-step-line', { n: index + 1, step: step.text + (step.code ? ` ${step.code}` : '') });
}

/** Stop for one task's run, in its details or on a card without them (t-15924): only for the flow version the run is of. An ended run has
 *  nothing left to stop. */
export function StopTaskFlow({ flowKey, task, fallbackFocus }: {
  flowKey: string | undefined; task: { taskId?: string; title: string; owner?: string; flowRun?: TaskFlowRun }; fallbackFocus: DialogFocusTarget;
}) {
  const { source, flow, flows } = useProjectFlow(flowKey);
  const run = task.flowRun;
  const sameFlow = run && flowOfRun(flows, flow, run);
  if (!run || !sameFlow || !source || !task.taskId || run.state === 'ended') return null;
  return <StopFlowButton source={source} flow={sameFlow} fallbackFocus={fallbackFocus} task={{ id: task.taskId, title: task.title, holder: task.owner || undefined }} />;
}

/** A card with no Details says its step in words under its run line, whose own whole sentence is only a tooltip (t-15924). Not
 *  while a check runs: the run line then names its command itself. While the give waits for a plan limit it says until when, too. */
export function FlowCardStep({ flowKey, run }: { flowKey: string | undefined; run: TaskFlowRun }) {
  const { source, flow, flows } = useProjectFlow(flowKey);
  const lastKnown = flowKey === undefined ? undefined : source?.lastKnown?.(flowKey);
  const sameFlow = flowOfRun(flows, flow, run);
  const limit = limitOfRun(source, sameFlow, run, source?.now ?? hubNow());
  useMinute(!!limit);
  const checking = !lastKnown && run.state === 'running' && sameFlow?.flow?.steps.find((s) => s.id === run.stepId)?.kind === 'check';
  const step = run.state === 'ended' || checking ? undefined : stepLine(sameFlow, run);
  const distrust = distrustOfRun(source, sameFlow, run);
  return step ? <>
    <p className="flow-note m-0 wrap-anywhere" data-flow-card-step="" dir="auto">{lastKnown ? t('flow-last-known-step', { step }) : <>{t('flow-section-step')} {step}</>}</p>
    {distrust ? <p className="flow-note m-0 wrap-anywhere" data-flow-run-untrusted="">{t('flow-untrusted-machines', distrust)}</p>
      : limit && <p className="flow-note m-0 wrap-anywhere" data-flow-plan-limit="" title={resetAtText(limit.wait.resetsAtMs, limit.now)}>{planLimitSentence(limit.slot, sameFlow?.bindings ?? [], limit.wait, limit.now)}</p>}
  </> : null;
}

/** A card's Flow section in its details: the flow, the step as a sentence, Went back, the last note and Stop for this task. */
export function TaskFlowSection({ flowKey, task, onGiveBack, pending, todoLabels, column }: {
  column?: string;
  todoLabels?: readonly string[];
  onGiveBack?: () => void;
  pending?: boolean;
  flowKey: string | undefined; task: { id: string; taskId?: string; title: string; owner?: string; ownerId?: string; flowRun?: TaskFlowRun;
  review?: { state?: string; byPerson?: boolean; reviews?: string } | null;
  status?: string; fields?: { releasedBy?: string | null; releaseReason?: string | null } | null } }) {
  const { source, flow, flows } = useProjectFlow(flowKey);
  const heading = useRef<HTMLHeadingElement>(null);
  const lastKnown = flowKey === undefined ? undefined : source?.lastKnown?.(flowKey);
  const run = task.flowRun;
  const limit = run && limitOfRun(source, flowOfRun(flows, flow, run), run, source?.now ?? hubNow());
  useMinute(!!limit);
  const blocked = blockedByFlow(task);
  const giveBack = blocked && onGiveBack && <GiveBackToFlow onClick={() => { if (!lastKnown) onGiveBack(); }} disabled={pending || !!lastKnown} />;
  // Set aside by the flow, with no run this window knows (an ended run is no longer on its card): it says so.
  if (!run) {
    if (!blocked && todoLabels) {
      const hint = missingLabel(flows, todoLabels);
      if (hint) return <p className="m-0 text-caption text-muted wrap-anywhere" data-flow-missing-label="">{hint}</p>;
    }
    return blocked ? <section className="flow-section" data-flow-section="blocked" aria-label={t('flow-section-title')}>
      <h3 className="m-0 flex items-center gap-2 text-sm font-semibold normal-case tracking-normal"><Icon name="flow" className="size-4 text-muted" />{t('flow-section-title')}</h3>
      <dl className="flow-kv"><dt>{t('flow-section-aside-label')}</dt><dd data-flow-blocked="">{column ? t('flow-section-set-aside', { column }) : t('flow-section-blocked-unknown')}</dd></dl>
      {giveBack}
    </section> : null;
  }
  const sameFlow = flowOfRun(flows, flow, run);
  const step = stepLine(sameFlow, run);
  const stopped = run.state === 'paused' && run.pausedWhy === 'stopped';
  const distrust = distrustOfRun(source, sameFlow, run);
  const why = pauseExplanation(run);
  const offline = offlineOfRun(source, sameFlow, run, task.ownerId);
  const reviewNotice = task.review?.state === 'pending' && !task.review.reviews ? flowReviewNotice(sameFlow, run, task.review.byPerson) : undefined;
  const [note, output, head] = noteOf(run);
  return (
    <section className="flow-section" data-flow-section="" aria-label={t('flow-section-title')}>
      {lastKnown && <p className="m-0 text-caption text-muted" data-flow-last-known={lastKnown}>{t('flow-last-known')} · {t(lastKnown === 'offline' ? 'flow-machine-offline' : 'flow-machine-reconnecting')}</p>}
      <div className="flex min-w-0 items-center gap-2">
        <h3 ref={heading} tabIndex={-1} className="m-0 flex flex-1 items-center gap-2 text-sm font-semibold normal-case tracking-normal"><Icon name="flow" className="size-4 text-muted" />{t('flow-section-title')}</h3>
        <StopTaskFlow flowKey={flowKey} task={task} fallbackFocus={() => heading.current} />
      </div>
      {reviewNotice && <p className="m-0 text-caption text-muted" data-review-flow="">{reviewNotice}</p>}
      <dl className="flow-kv">
        <dt>{t('flow-section-flow')}</dt><dd><b>{run.name}</b> <Pill tone={!lastKnown && run.state === 'running' ? 'working' : 'plain'}>{lastKnown ? t('flow-last-known') : stopped ? t('flow-state-stopped') : t(`flow-run-state-${run.state}`)}</Pill></dd>
        {why && <><dt>{t(stopped ? 'flow-stop-label' : 'flow-pause-label')}</dt><dd data-flow-pause-reason="" className="wrap-anywhere">{why}</dd></>}
        {blocked && <><dt>{t('flow-section-aside-label')}</dt><dd data-flow-blocked="">{column ? t('flow-section-set-aside', { column }) : t('flow-section-blocked-unknown')}</dd></>}
        {/* A run the flow blocked ends on the step that blocked it; after a move to Blocked it is already on its next step. */}
        <dt>{t(blocked && run.state === 'ended' ? 'flow-section-blocked-at' : 'flow-section-step')}</dt><dd>{step ?? t('flow-review-unknown')}{offline && <div className="text-muted" data-flow-check-offline="">{t('flow-check-machine-offline', { machine: offline })}</div>}</dd>
        {distrust ? <><dt>{t('flow-section-waits')}</dt><dd data-flow-run-untrusted="">{t('flow-untrusted-machines', distrust)} {t('flow-untrusted-next')}</dd></>
          : limit && <><dt>{t('flow-section-waits')}</dt><dd data-flow-plan-limit="" title={resetAtText(limit.wait.resetsAtMs, limit.now)}>{planLimitSentence(limit.slot, sameFlow?.bindings ?? [], limit.wait, limit.now)}</dd></>}
        {run.loopCount > 0 && <><dt>{t('flow-section-went-back')}</dt><dd>{t('flow-run-went-back', { count: run.loopCount })}</dd></>}
        {(note || output) && <><dt>{t('flow-section-note')}</dt><dd dir="auto" className="whitespace-pre-wrap wrap-anywhere">{note && visibleText(note)}
          {output && <div className="flow-output">
            <div className="flow-output__head"><Icon name="terminal" className="size-3.5" />{t(head)}</div>
            <pre dir="auto">{visibleText(output)}</pre>
          </div>}
        </dd></>}
      </dl>
      {giveBack}
    </section>
  );
}

/** A card with no Details (a machine's own board, t-6003 S3b-3c-3): its run's last note, and the check's output after it, folded under its
 *  run line, so why a run went back or paused is in the window. */
export function FlowNoteFold({ run }: { run: TaskFlowRun }) {
  const why = pauseExplanation(run);
  const [note, output, head] = noteOf(run);
  if (!why && !note && !output) return null;
  return <>
    {why && <p className="flow-note m-0 wrap-anywhere" data-flow-pause-reason="">{why}</p>}
    {(note || output) && <details className="flow-note" data-flow-note="">
      <summary className="flow-note__head">{t('flow-section-note')}</summary>
      {note && <p dir="auto" className="m-0 whitespace-pre-wrap wrap-anywhere">{visibleText(note)}</p>}
      {output && <div className="flow-output">
        <div className="flow-output__head"><Icon name="terminal" className="size-3.5" />{t(head)}</div>
        <pre dir="auto">{visibleText(output)}</pre>
      </div>}
    </details>}
  </>;
}

/** A run's note, its check's output, and that output's heading: as the board's writer says them, else read out of its one text. */
function noteOf(run: TaskFlowRun): [string | undefined, string | undefined, string] {
  return run.note || run.checkOutput ? [run.note, run.checkOutput, 'flow-section-check'] : [...splitNote(run.lastNote), 'flow-section-output'];
}

/** An older writer sends one text. The runner appends check output after a blank line (ADR-0169 decision 1). Notes can contain blank lines too.
 *  Split only for display. The second block may contain more of the note, output, or both. */
export function splitNote(note: string | undefined): [string | undefined, string | undefined] {
  if (!note) return [undefined, undefined];
  const at = note.indexOf('\n\n');
  return at < 0 ? [note, undefined] : [note.slice(0, at), note.slice(at + 2)];
}

/** Only explain a label mismatch if every possible To do entry is known and none matches. */
function missingLabel(flows: readonly ProjectFlow[], labels: readonly string[]): string | undefined {
  const wanted = new Map<string, string>();
  for (const flow of flows) {
    if (!flowInForce(flow)) continue;
    if (!flow.flow) return;
    for (const step of flow.flow.steps) {
      if (step.kind !== 'take' || step.column !== 'todo') continue;
      const label = step.label?.trim();
      if (!label || labels.some((value) => value.trim().toLowerCase() === label.toLowerCase())) return;
      wanted.set(label.toLowerCase(), visible(label));
    }
  }
  const names = [...wanted.values()];
  if (names.length === 1) return t('flow-missing-label', { label: names[0]! });
  if (names.length > 1) return t('flow-missing-labels', { labels: names.join(', ') });
}

function handLine(tasks: readonly FlowCard[], flow: ProjectFlow): string | undefined {
  const max = flow.flow?.atOnce ?? 1;
  if (!flow.flow || max <= 1) return undefined;
  const cards = inHand(tasks, flow);
  const { paused, waiting } = handStatus(cards, flow.flow);
  return [t('flow-hand-count', { count: cards.length, max }), waiting && t('flow-hand-you', { count: waiting }),
    paused && (paused === cards.length ? t(paused === 1 ? 'flow-hand-one' : 'flow-hand-all') : t('flow-hand-paused', { count: paused }))].filter(Boolean).join(' · ');
}
