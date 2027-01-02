// t-6005 (ADR-0169 decision 7, docs/ux/flows.md "The Flow page"): the Board place's Flow page for one project. The flow in force with its
// limits and Stop, its steps with how many tasks are at each, the tasks in it, who does each part and which machines take part; or, with
// none, what a flow does and who sets one up.
import { useContext, useEffect, useRef, useState, type ReactNode } from 'react';
import { BoardReview } from '../components/BoardReview';
import { BoardEditContext } from '../components/boardContexts';
import { waitsForReview } from '../net/boardEdit';
import { FlowEnds } from '../components/FlowEndCard';
import { Icon } from '../components/Icon';
import { MachineFlowPermission, machineFlowPermissionLabel } from '../components/MachineFlow';
import { Button, Callout, EmptyState } from '../components/kit';
import { t } from '../i18n';
import { resetAtText, resetShortText } from '../net/quota';
import { hubNow } from '../net/hubClock';
import { visible } from '../net/hidden';
import { visibleText } from '../net/untrustedText';
import { machinesHash } from '../net/paletteExtras';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { useMinute } from '../net/minute';
import { inHand, handStatus, pausedAt, pauseExplanation, planLimitSentence, slotWord, type FlowBinding } from './flow';
import { FlowRunLine, FlowStatePill, StopFlowButton, StopTaskFlow, flowAtLimit, flowEndLine, flowFactParts, flowInForce, FlowTold, planFacts, planWaits, tasksTaken, untrustedLine } from './FlowBoard';
import { FlowSteps } from './FlowSteps';
import { SetupFlowButton } from './SetupFlowButton';
import { flowKey, useProjectFlow, type ProjectFlow } from './flowSource';
import { useOpenDraft } from './openDrafts';
import { MAX_FLOWS } from '../net/flowEnable';
import './flows.css';

/** The tasks of the board in a run of this flow version, not ended. */
export function tasksInFlow(board: BoardModel, flow: ProjectFlow): BoardTaskModel[] {
  return inHand(board.tasks, flow);
}

/** One limit and how much of it is used; `full` (a running flow at this limit, t-6579) takes the warning tone and says so. */
function Use({ label, used, limit, note, full }: { label: string; used?: number; limit: number; note?: string; full?: boolean }) {
  return (
    <div className="flow-use" data-flow-use="" data-flow-use-full={full ? '' : undefined}>
      <div className="flex items-baseline gap-2 text-caption"><span className="flex-1 text-muted">{label}</span>
        <b className="tabular-nums">{used !== undefined ? t('flow-use-of', { used, limit }) : t('flow-use-up-to', { limit })}</b></div>
      {used !== undefined ? <progress className={`flow-use__bar${full ? ' flow-use__bar--full' : ''}`} value={used} max={limit} aria-label={`${label}: ${t('flow-use-of', { used, limit })}`} /> : note && <span className="text-caption text-muted">{note}</span>}
      {full && <span className="flow-use__full text-caption">{t('flow-use-limit-reached')}</span>}
    </div>
  );
}

function Panel({ title, children }: { title: string; children: ReactNode }) {
  return <section className="kit-card grid gap-2" aria-label={title}><h3 className="m-0 text-sm font-semibold normal-case tracking-normal">{title}</h3>{children}</section>;
}

function bindingLine(binding: FlowBinding | undefined, slot: string): string {
  if (!binding) return t('flow-part-unbound');
  return 'role' in binding ? t('flow-part-role', { role: t(`team-role-${binding.role}`) }) : t('flow-part-agent', { agent: visible(binding.agent.name) });
}

/** ADR-0169 Amendment D (t-11088 c2): the flows in force on a board, each with its state, what of its limits is used and its own Stop;
 *  choosing one shows its steps, tasks and parts under the list. */
function FlowList({ board, flows, chosen, onChoose, phone, fallbackFocus }: { board: BoardModel; flows: readonly ProjectFlow[]; chosen: string;
  onChoose: (sha: string) => void; phone?: boolean; fallbackFocus: () => HTMLElement | null }) {
  const { source } = useProjectFlow(flowKey(board));
  if (!source) return null;
  const lastKnown = source.lastKnown?.(flowKey(board) ?? '');
  const now = source.now ?? hubNow();
  return <Panel title={t('flow-list-title', { count: flows.length })}>
    <ul className="m-0 grid list-none p-0" data-flow-list="">{flows.map((f) => {
      const distrust = untrustedLine(source, f);
      const facts = lastKnown ? [t('flow-last-known')] : [...(distrust ? [distrust] : []), ...planFacts(f, planWaits(source, f, now), now), ...flowFactParts(f, now, tasksTaken(board.tasks, f))];
      const checks = f.used?.checksThisHour;
      return <li key={f.sha} className="flow-row flow-list__row" data-flow-list-row={f.sha} data-chosen={f.sha === chosen ? '' : undefined}>
        <button type="button" className="flow-list__choose grid min-w-0 flex-1 text-start" aria-pressed={f.sha === chosen} onClick={() => onChoose(f.sha)}>
          <span className={`flex min-w-0 items-center gap-x-2 ${phone ? 'flex-wrap' : ''}`}><b className={phone ? 'min-w-0 wrap-anywhere' : 'truncate'}>{f.name}</b><FlowTold flow={f} among={flows} />{!lastKnown && <FlowStatePill state={f.state} paused={!!pausedAt(board.tasks, f, now)} still={source.standsStill?.(f)} />}</span>
          <span className="min-w-0 text-caption text-muted" title={facts.join(' · ')}>
            <span className="flow-list__facts block truncate">{facts.join(' · ')}</span>
            {/* A touch window cannot rely on the title. Give the hourly limit the first of two lines. */}
            <span className="flow-list__brief hidden">
              {!f.known && !lastKnown && <span className="block truncate">{checks === undefined
                ? t('flow-list-hour', { limit: f.limits.checksPerHour })
                : t('flow-list-hour-used', { used: checks, limit: f.limits.checksPerHour })}</span>}
              <span className="block truncate">{facts[0]}</span>
            </span>
            {!lastKnown && f.state === 'budget_spent' && <span className="block" data-flow-budget="">{t('flow-list-budget-spent')}</span>}
          </span>
        </button>
        {!phone && <StopFlowButton source={source} flow={f} fallbackFocus={fallbackFocus} />}
      </li>;
    })}</ul>
  </Panel>;
}

/** The Flow page. On a phone (`phone`; docs/ux/flows.md "Phone") Stop
 *  takes the whole width. */
export function FlowPage({ board, phone, onOpenBoard }: { board: BoardModel; phone?: boolean; onOpenBoard?: () => void }) {
  const editing = useContext(BoardEditContext);
  const api = board.writer ? editing?.machine?.(board.writer.id) : editing;
  const content = useRef<HTMLDivElement>(null);
  const fallbackFocus = () => content.current;
  const key = flowKey(board);
  const { source, flow: last, flows } = useProjectFlow(key);
  const lastKnown = key === undefined ? undefined : source?.lastKnown?.(key);
  const draft = useOpenDraft(key);
  const [permission, setPermission] = useState<string>();
  const [addSlot, setAddSlot] = useState<HTMLElement | null>(null);
  const [chosen, setChosen] = useState<string>();
  // t-15686: opened from Needs you's word that a flow ends: that flow, with the focus on the button that gives it more time.
  const { asked, onLanded } = useContext(FlowEnds);
  const landing = asked && asked.at === key && !!source;
  useEffect(() => {
    if (!landing) return;
    setChosen(asked.sha);
    // Not yet drawn as the one chosen: the next pass has it. A flow gone meanwhile leaves the page as it opened.
    if (content.current?.querySelector(`[data-flow-chosen="${asked.sha}"]`)) {
      const to = content.current.querySelector<HTMLElement>('[data-flow-change] button') ?? content.current;
      to.focus({ preventScroll: true });
      to.scrollIntoView?.({ block: 'nearest' });
    } else if (chosen !== asked.sha) return;
    onLanded?.();
  }, [landing, asked, chosen, onLanded]);
  const clock = lastKnown ? last?.changedAtMs ?? 0 : source?.now ?? hubNow();
  useMinute(!lastKnown && !!source && flows.some((f) => planWaits(source, f, clock).length > 0));
  if (!source || key === undefined) return null;
  // ADR-0169 Amendment D: with several flows in force, the list over the page, and the page of the one chosen (the one enabled last first).
  const inForce = flows.filter(flowInForce);
  const flow = inForce.find((f) => f.sha === chosen) ?? (last?.sha === chosen ? last : undefined) ?? (last && flowInForce(last) ? last : inForce.at(-1)) ?? last;
  const owner = source.owner(key);
  const machines = source.machines(key);
  const machineList = machines.length > 0 && <Panel title={t('flow-machines-title')}>
    <ul className="m-0 grid list-none p-0">{machines.map((m) => <li key={m.id} className="flow-row" data-flow-machine={m.choice}>
      <Icon name={m.online !== false && m.choice === 'off' ? 'shieldOff' : 'machine'} className="size-4 text-muted" />
      <span className="grid min-w-0"><a className="truncate text-accent" href={machinesHash(m.id)}>{visible(m.name)}</a><span className="text-caption text-muted">{machineFlowPermissionLabel(m)}</span></span>
      <Button size="sm" className="ms-auto" data-flow-permission="" aria-expanded={permission === m.id}
        aria-label={t('machine-manage-name', { name: visible(m.name) })}
        onClick={() => setPermission(permission === m.id ? undefined : m.id)}>{t('shell-machine-manage')}</Button>
      {permission === m.id && <div className="col-span-full min-w-0"><MachineFlowPermission machine={m} owner={owner} /></div>}
    </li>)}</ul>
  </Panel>;
  // ADR-0169 Amendment D (t-11088 c3): another flow beside the ones in force, where the board takes several. It stands outside both pages
  // below, so that its open draft stays when the flow it was to run beside ends, or another window fills the last place.
  const addable = !!source.enable && inForce.length > 0 && inForce.length < MAX_FLOWS && !!(source.manyOffered?.(key) || (lastKnown && draft === 'beside'));
  const beside = source.enable && (addable || draft === 'beside')
    ? <SetupFlowButton source={source} flowKey={key} draft="beside" slot={addSlot} fallbackFocus={fallbackFocus} label={t('flow-add-open')} /> : undefined;
  // The draft of a first flow stays where it is when a flow comes into force meanwhile: it says so itself, and its words are kept.
  if (!flow || flow.state === 'replaced' || draft === 'first') {
    const online = machines.filter(m => m.online !== false);
    const next = source.away ? 'link-offline'
      : !owner ? 'flow-none-member'
      : !machines.length ? 'flow-none-machine'
      : lastKnown === 'reconnecting' ? 'flow-none-waiting'
      : !online.length || lastKnown ? 'flow-none-offline'
      : online.every(m => m.awaiting || m.unsupported) && online.some(m => m.awaiting) ? 'flow-none-waiting'
      : online.every(m => m.unsupported) ? 'flow-none-upgrade'
      : !source.enable ? 'flow-none-sign'
      : online.some(m => !m.unsupported && m.choice !== 'off') ? 'flow-none-owner'
      : 'flow-none-allow';
    return <><div ref={content} tabIndex={-1} className="grid gap-3" data-flow-page="none">
      <EmptyState icon="flow" title={t('flow-none-title')} line={<>{t('flow-none-line')}<br /><span className="text-caption">{t(next)}</span></>}
        action={source.enable ? <SetupFlowButton source={source} flowKey={key} draft="first" current={flow?.state === 'replaced' ? undefined : flow} fallbackFocus={fallbackFocus} label={t('flow-setup-open')} variant="primary" size="md" /> : undefined} />
      {machineList}
    </div>{beside}</>;
  }
  const now = clock;
  const tasks = tasksInFlow(board, flow);
  const max = flow.flow?.atOnce ?? 1;
  const many = max > 1;
  const { paused, waiting } = many && flow.flow ? handStatus(tasks, flow.flow) : { paused: 0, waiting: 0 };
  const takes = new Map(flow.flow?.steps.flatMap((step) => step.kind === 'take' && step.column === 'todo' ? [[step.label?.trim().toLowerCase(), step] as const] : []) ?? []);
  const emptyTakes = !lastKnown && flow.state === 'enabled' ? [...takes.values()].flatMap((step) => {
    const count = source.backlogTasks?.(key, step.label);
    return count !== undefined && source.matchingTasks?.(key, 'todo', step.label) === 0 ? [{ step, count }] : [];
  }) : [];
  const here = new Map<string, number>();
  for (const task of tasks) if (task.flowRun) here.set(task.flowRun.stepId, (here.get(task.flowRun.stepId) ?? 0) + 1);
  const full = flowAtLimit(flow, tasksTaken(board.tasks, flow));
  const still = lastKnown ? undefined : pausedAt(board.tasks, flow, now);
  const distrust = untrustedLine(source, flow);
  const stillWhy = still && pauseExplanation(still.flowRun);
  return (
    <><div ref={content} tabIndex={-1} className="flow-page grid gap-3" data-flow-page={flow.state} data-flow-last-known={lastKnown}>
      {lastKnown && <Callout tone="info" icon="machine" title={t('flow-last-known')}><p className="m-0">{t(lastKnown === 'offline' ? 'flow-machine-offline' : 'flow-machine-reconnecting')}</p></Callout>}
      {inForce.length > 1 && <FlowList board={board} flows={inForce} chosen={flow.sha} onChoose={setChosen} phone={phone} fallbackFocus={fallbackFocus} />}
      <section className="kit-card grid gap-3" aria-label={flow.name} data-flow-chosen={flow.sha}>
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          {/* The name keeps at least 14rem: when the buttons leave it less, they take their own row under it (as on the board's line). */}
          <span className={`flex min-w-0 flex-1 basis-56 items-center gap-x-2 ${phone ? 'flex-wrap' : ''}`}><b className={phone ? 'min-w-0 wrap-anywhere text-title' : 'truncate text-title'}>{flow.name}</b><FlowTold flow={flow} among={inForce} />{lastKnown ? <span className="text-caption text-muted">{t('flow-last-known')}</span> : <FlowStatePill state={flow.state} paused={!!still} still={source.standsStill?.(flow)} />}</span>
          {source.enable && <span className="contents" data-flow-change=""><SetupFlowButton source={source} flowKey={key} current={flow} fallbackFocus={fallbackFocus} label={t(flow.state === 'enabled' && !still ? 'flow-setup-change-open' : 'flow-setup-again')} /></span>}
          {addable && <span ref={setAddSlot} className="contents" />}
          {!phone && <StopFlowButton source={source} flow={flow} fallbackFocus={fallbackFocus} />}
        </div>
        {!lastKnown && <p className="m-0 text-caption text-muted">
          {flow.known ? <span data-flow-known={flow.known}>{t('flow-known-earlier')}</span> : <>
            {flow.setBy ? `${t(flow.setBy.you ? 'flow-set-up-by-you' : 'flow-set-up-by-owner', { device: visible(flow.setBy.device), time: resetShortText(flow.issuedAtMs, now) })} · ` : null}
            {flow.state === 'enabled' ? t('flow-facts-until', { time: resetShortText(flow.expiresAtMs, now) }) : null}
          </>}
          {flow.state !== 'enabled' && `${flow.known ? ' ' : ''}${flowEndLine(flow, now)}`}
        </p>}
        {many && <div className="flow-hand" data-flow-hand="">
          <div className="flex flex-wrap items-center gap-2">
            <b className="text-sm">{t('flow-hand-count', { count: tasks.length, max })}</b>
            <span className="flow-hand__slots" aria-hidden="true">{Array.from({ length: max }, (_, i) =>
              <span key={i} data-used={i >= tasks.length ? undefined : i < waiting ? 'person' : i < waiting + paused ? 'paused' : 'active'} />)}</span>
          </div>
          {(waiting > 0 || paused > 0) && <div className="flow-hand__facts flex flex-wrap gap-x-4 gap-y-1 text-caption">
            {waiting > 0 && <span className="flow-hand__waiting"><Icon name="person" className="size-4" />{t('flow-hand-you', { count: waiting })}</span>}
            {paused > 0 && <span><Icon name="stopCircle" className="size-4" />{paused === tasks.length ? t(paused === 1 ? 'flow-hand-one' : 'flow-hand-all') : t('flow-hand-paused', { count: paused })}</span>}
          </div>}
        </div>}
        {still && !many && <p className="m-0 wrap-anywhere text-sm" data-flow-still="">{[t('flow-line-task-paused', { title: visibleText(still.title) }), stillWhy, owner ? t('flow-paused-next') : undefined].filter(Boolean).join(' ')}</p>}
        {distrust && <Callout tone="info" icon="lock" title={distrust}>
          <p className="m-0" data-flow-untrusted="">{t('flow-untrusted-next')}</p>
          <a className="kit-btn kit-btn--sm mt-2 w-fit" href="#/device">{t('device-link')}</a>
        </Callout>}
        {planWaits(source, flow, now).map(({ slot, wait }) => <p key={slot} className="m-0 text-caption text-muted" data-flow-plan-limit={slot} title={resetAtText(wait.resetsAtMs, now)}>{planLimitSentence(slot, flow.bindings, wait, now)}</p>)}
        {emptyTakes.map(({ step, count }) => <div key={step.id} className="grid gap-1" data-flow-no-todo={step.id}>
          <p className="m-0 text-caption text-muted">{t(step.label !== undefined ? 'flow-no-todo-label' : 'flow-no-todo', { label: visible(step.label ?? ''), count })}</p>
          {onOpenBoard && <Button size="sm" variant="ghost" className="w-fit" onClick={onOpenBoard}>{t('flow-open-board')}</Button>}
        </div>)}
        {!flow.known && !lastKnown && <div className="flow-uses">
          <Use label={t('flow-use-tasks')} used={flow.used?.tasks ?? tasksTaken(board.tasks, flow)} limit={flow.limits.tasks} full={full.tasks} />
          {/* t-6579: this hour's checks only while the flow is in force (running, or paused at its limits), not once it stopped or ended. */}
          {(flow.state === 'enabled' || flow.state === 'budget_spent') &&
            <Use label={t('flow-use-checks')} used={flow.used?.checksThisHour} limit={flow.limits.checksPerHour} full={full.checks} />}
          <Use label={t('flow-use-steps')} limit={flow.limits.stepsPerTask} note={flow.used?.mostSteps !== undefined ? t('flow-use-most-steps', { count: flow.used.mostSteps }) : undefined} />
        </div>}
        {phone && <StopFlowButton source={source} flow={flow} fallbackFocus={fallbackFocus} size="md" wide />}
      </section>
      <div className="flow-page-grid" data-many={many || undefined}>
        <Panel title={t('flow-steps-title')}>{flow.flow ? <FlowSteps flow={flow.flow} bindings={flow.bindings} here={here} /> : <p className="m-0 text-caption text-muted">{t(flow.known ? 'flow-steps-unknown' : 'flow-steps-unread')}</p>}</Panel>
        <div className="flow-page-side grid content-start gap-3">
          <Panel title={t('flow-tasks-title')}>
            {tasks.length === 0 ? <p className="m-0 text-caption text-muted">{t('flow-tasks-none')}</p> : <ul className="m-0 grid list-none p-0">
              {tasks.map((task) => {
                const why = (phone || many) && task.flowRun && pauseExplanation(task.flowRun);
                const line = task.flowRun && <FlowRunLine flowKey={key} run={task.flowRun} inReview={task.status === 'review' && !task.review?.reviews} ownerId={task.ownerId} />;
                const stop = many && <StopTaskFlow flowKey={key} task={task} fallbackFocus={fallbackFocus} />;
                return <li key={task.id} className="flow-task">
                  {many ? <div className="flow-hand-title flex flex-wrap items-center gap-2">
                    <b className="min-w-0 flex-1 basis-44 wrap-anywhere" dir="auto"><span className="text-caption text-muted">{task.taskId && visible(task.taskId) + ' · '}</span>{visibleText(task.title)}</b>
                    {!phone && stop}
                  </div> : <b className="truncate" dir="auto" title={visibleText(task.title)}>{visibleText(task.title)}</b>}
                  <span className="flex min-w-0 items-center gap-2 text-caption text-muted">{task.owner && <span className="truncate">{visible(task.owner)}</span>}</span>
                  {many && task.taskId && task.review?.state === 'pending' && task.flowRun?.state === 'waiting'
                    ? <BoardReview key={JSON.stringify([key, task.taskId, String(task.review.reportRevision ?? task.review.revision)])}
                        projectId={board.projectId} taskId={task.taskId} review={task.review} writer={board.writer?.id} frozen={board.frozen}
                        waits={waitsForReview(task.fields, api)} flowKey={key} flowRun={task.flowRun} readLabel={line} />
                    : line}
                  {why && <span className="wrap-anywhere text-caption text-muted" data-flow-pause-reason="">{why}</span>}
                  {phone && stop && <div className="flow-hand-title">{stop}</div>}
                </li>;
              })}
            </ul>}
          </Panel>
          <Panel title={t('flow-parts-title')}>
            {flow.known && <p className="m-0 text-caption text-muted">{t('flow-parts-unknown')}</p>}
            <ul className="m-0 grid list-none p-0 empty:hidden">{(flow.flow?.slots ?? flow.bindings.map((b) => b.slot)).map((slot) => {
              const binding = flow.bindings.find((b) => b.slot === slot);
              return <li key={slot} className="flow-row"><Icon name="agents" className="size-4 text-muted" /><span className="grid min-w-0"><span className="truncate">{slotWord(slot, binding && 'role' in binding ? [binding] : [])}</span>
                <span className="truncate text-caption text-muted">{bindingLine(binding, slot)}</span></span></li>;
            })}</ul>
          </Panel>
          {machineList}
        </div>
      </div>
    </div>{beside}</>
  );
}
