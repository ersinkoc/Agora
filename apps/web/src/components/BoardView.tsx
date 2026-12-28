import { BoardEditAwayContext, BoardEditContext, BoardNoticesContext, BoardPickupContext, BoardReviewSwitchContext, ProjectGitHubContext } from './boardContexts';
import { TeamContext, useTeamTab } from './teamSource';
import { copyOrSay } from '../net/copyRefused';
import { TaskNumber, taskNumberOf } from './TaskNumber';
import * as Dialog from '@radix-ui/react-dialog';
import { useCallback, useContext, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type KeyboardEvent as ReactKeyboardEvent, type MouseEvent as ReactMouseEvent, type ReactNode } from 'react';
import { t } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { COLUMN_PAGE, OWNER_MAX, STAGE_TODO, TITLE_MAX, columnOf, plain, type ColumnId, plainProse } from './boardColumns';
import { ALL_TASKS, BOARD_GROUPS, BOARD_SORTS, FILTER_MAX, backlog, boardLabels, choreTasks, filterChoices, filtering, lanesOf, roleChoices, unfiltered, withRoles, type BoardCard, type BoardGroup, type BoardIdentity, type BoardQuery, type Lane } from './boardChores';
import { dropFor, type BoardMove, type BoardMoveRights } from './boardMoves';
import { useBoardDrag, type BoardDrop } from './boardDrag';
import { takeAddTask, takeOpenTask, useAddTaskAsk, useOpenTaskAsk, useSharedBoardQuery } from './boardQuery';
import { belowAnotherDialog } from './dialogStack';
import { GiveButton, useCanGive } from './GiveTask';
import { giveAsk, giveTaskOf, offersLocalGive } from '../net/give';
import { Icon, type IconName } from './Icon';
import { AgentAvatar, Button, EmptyState, FilterField, RoleBadge, SegmentedControl, StatusMark, StatusPill, Tag, type Tone } from './kit';
import { StateAvatar } from './StateAvatar';
import { useAgentRoles } from './useAgentRole';
import { TaskAnchor, TaskContextButton } from './TaskAnchor';
import { assignMachineColours, defaultMachineColour, machineColourVar, useMachineColours, type MachineColour } from '../net/machineColour';
import { BoardHandoffs } from './BoardHandoffs';
import { BoardReview, BoardReviewContext, reviewMayDecide, type ReviewAsk } from './BoardReview';
import { BoardPickup, PickupMark } from './BoardPickup';
import { useReviewBatch, type ReviewChoose } from './ReviewBatch';
import { BoardNotices } from './BoardNotices';
import { BoardReviewSwitch } from './BoardReviewSwitch';
import { ProjectWorkspaces } from './ProjectBoard';
import { ProjectTeam } from './ProjectTeam';
import { rolesByAgent, teamBoard, teamKey, type AgentRoleV, type TeamRoleName } from '../net/team';
import { ProjectGitHub } from './ProjectGitHub';
import { visible } from '../net/hidden';
import { visibleText } from '../net/untrustedText';
import { BoardFlowLine, FlowCardStep, GiveBackToFlow, FlowNoteFold, FlowRunLine, StopTaskFlow } from '../flows/FlowBoard';
import { blockedByFlow } from '../flows/flow';
import { FlowPage } from '../flows/FlowPage';
import { flowKey as flowKeyOf, useProjectFlow } from '../flows/flowSource';
import { hubNow } from '../net/hubClock';
import { ArchiveDone, archivableDone } from './ArchiveDone';
import { boardProblem, boardText, PRIORITIES, priorityKey, waitsForReview, type BoardEditApi } from '../net/boardEdit';
import { BoardLateEdits, BoardTaskDialog, openableHolder, taskIsStale, type TaskIntent } from './BoardTaskDetails';
import { BoardRecovery } from './BoardRecover';
import { BoardTaskNavigation, canOpenTaskContext, type TaskContextAction } from './boardTaskNavigation';
import { FoldedLane, LaneEdge, LaneFold, laneStyle } from './BoardLaneFrame';
import { LANE_REM, isFolded, useLanePrefs } from './boardColumnPrefs';
import { contextMenu, mergeHandlers } from '../layout/ContextMenu';
import type { MenuItem } from '../layout/Menu';
import { AgentMenuContext } from './agentMenu';
import { isNarrow, subscribeNarrow } from '../shell/nav';

// Each column's mark and hue (the kit's tones): Backlog is a neutral fact, To do the person's next (accent), Doing is working blue, Blocked
// waits on other work (idle grey: amber means only "needs you", ADR-0102), Done is finished green. The word and the count say the same,
// so the colour is never the only sign.
const COLUMN_LOOK: Record<ColumnId, { tone: Tone; icon: IconName }> = {
  backlog: { tone: 'plain', icon: 'stack' }, todo: { tone: 'accent', icon: 'step' }, doing: { tone: 'working', icon: 'play' },
  review: { tone: 'plain', icon: 'files' }, blocked: { tone: 'idle', icon: 'lock' }, done: { tone: 'finished', icon: 'check' },
};

const CONTEXT_ACTIONS: readonly TaskContextAction[] = ['conversation', 'files', 'history'];
const CONTEXT_LABEL = { conversation: 'chat-log', files: 'console-files', history: 'console-history' } as const;

function OwnerActions({ task, projectId, onNavigate }: { task: BoardTaskModel; projectId: string; onNavigate?: () => void }) {
  const actions = useContext(BoardTaskNavigation);
  const context = task.context;
  if (!context) return null;
  if (context.anchor) return <TaskAnchor context={context} task={task} />;
  return CONTEXT_ACTIONS.map(action => actions[action] && canOpenTaskContext(context, action) &&
    <TaskContextButton key={action} action={action} onClick={() => {
      if (actions[action]?.({ projectId, taskId: task.id, agentId: context.agentId })) onNavigate?.();
    }} />);
}

// ADR-0163: tabs when the board cannot fit one column and the row's padding (t-11729: two, before; a board between one and two columns
// wide now scrolls sideways, as a wider one does). The pixel minimum keeps compact themes readable; the rem width grows with large text.
function useBoardTabs(): [boolean, (el: HTMLDivElement | null) => void] {
  const [el, setEl] = useState<HTMLDivElement | null>(null);
  const [tabs, setTabs] = useState(false);
  useEffect(() => {
    if (!el || typeof ResizeObserver === 'undefined') return;
    const style = getComputedStyle(document.documentElement);
    const measure = (width: number) => {
      const rem = parseFloat(style.fontSize) || 16;
      const minimum = parseFloat(style.getPropertyValue('--board-column-min')) || 0;
      const one = Math.max(minimum, LANE_REM * rem) + 1.5 * rem;
      setTabs(width > 0 && width < one);
    };
    const watch = new ResizeObserver(entries => { for (const entry of entries) measure(entry.contentRect.width); });
    watch.observe(el);
    measure(el.getBoundingClientRect().width);
    return () => watch.disconnect();
  }, [el]);
  return [tabs, useCallback((next: HTMLDivElement | null) => setEl(next), [])];
}

function MachineDot({ id, colours }: { id: string; colours: ReadonlyMap<string, MachineColour> }) {
  return <span aria-hidden className="size-2 shrink-0 rounded-full" style={{ backgroundColor: machineColourVar(colours.get(id) ?? defaultMachineColour(id)) }} />;
}

/** t-5806: why the holder's role is not at work now, when the window's teams say so for that same role (the card's role is its board's team's). */
const awayAs = (roles: ReadonlyMap<string, AgentRoleV>, id: string | undefined, role: TeamRoleName | undefined) => {
  const v = id ? roles.get(id) : undefined;
  return v && v.role === role ? v.away : undefined;
};

function TaskChips({ task, colours }: { task: BoardCard; colours: ReadonlyMap<string, MachineColour> }) {
  const roles = useAgentRoles();
  const folder = task.context?.path;
  const branch = task.context?.branch;
  // t-4477 (R6-3): the chips are measured on their own row (app.css `.board-chips`): in a narrow card the holder's state is its mark
  // (the word in its tooltip and for a screen reader), so the agent's name keeps the room; a wide card shows the pill.
  return <div className="board-chips flex min-w-0 flex-wrap items-center gap-1 empty:hidden">
    {task.owner && <span className="board-holder inline-flex max-w-full items-center gap-1.5 rounded-s bg-surface-0 px-1.5 py-0.5 text-caption text-muted" data-board-holder="">
      {task.ownerTile && task.status === 'claimed' ? <StateAvatar agent={task.ownerTile} /> : task.ownerAvatar ? <AgentAvatar {...task.ownerAvatar} size="s" /> : <Icon name="terminal" className="size-3.5 shrink-0" />}
      <span className="min-w-0 truncate" dir="auto" title={visible(task.owner)}>{plain(task.owner, OWNER_MAX)}</span>
      {task.status === 'claimed' && task.ownerState && <>
        <span className="board-holder__pill"><StatusPill state={task.ownerState} /></span>
        <span className="board-holder__mark">{task.ownerTile ? <span className="sr-only">{t(`state-${task.ownerState}`)}</span> : <StatusMark state={task.ownerState} />}</span>
      </>}
    </span>}
    {/* ADR-0155 point 10: the holder's role in the project's team. */}
    {task.owner && <RoleBadge role={task.ownerRole} away={awayAs(roles, task.ownerId, task.ownerRole)} />}
    {/* ADR-0049 Amendment B addendum: held by an agent on a machine this person does not hold the project on. */}
    {task.ownerHidden && <span className="inline-flex max-w-full items-center gap-1.5 rounded-s bg-surface-0 px-1.5 py-0.5 text-caption text-muted">
      <Icon name="terminal" className="size-3.5 shrink-0" />
      <span className="min-w-0 truncate">{t('board-owner-elsewhere')}</span>
    </span>}
    {task.machine && <span title={visible(task.machine.name)} className="kit-tag max-w-48 gap-1">
      <MachineDot id={task.machine.id} colours={colours} />
      <span className="min-w-0 truncate" dir="auto">{plain(task.machine.name, OWNER_MAX)}</span>
    </span>}
    {branch && <span title={visible(branch)} className="kit-tag max-w-48 gap-1 font-mono">
      <Icon name="branch" className="size-3 shrink-0" /><span dir="auto" className="min-w-0 truncate">{plain(branch, 32)}</span>
    </span>}
    {folder && <span title={visible(folder)} className="kit-tag max-w-48 gap-1">
      <Icon name="folder" className="size-3 shrink-0" /><span dir="auto" className="min-w-0 truncate">{plain(folder.split(/[\\/]+/).filter(Boolean).at(-1) ?? folder, 32)}</span>
    </span>}
  </div>;
}

function HeldFiles({ paths }: { paths: string[] }) {
  const [open, setOpen] = useState(false);
  return <details className="group min-w-0 text-caption text-muted" onToggle={event => setOpen(event.currentTarget.open)}>
    <summary className="flex cursor-pointer list-none items-center gap-1 rounded-xs pointer-coarse:min-h-11 [&::-webkit-details-marker]:hidden">
      <Icon name="chevron" className="size-3 shrink-0 group-open:rotate-90 rtl:rotate-180" />
      {t('board-card-holds', { count: paths.length })}
    </summary>
    {open && <div className="mt-1 grid max-h-32 gap-1 overflow-auto ps-4">
      {paths.map(path => <code key={path} dir="ltr" title={visible(path)} className="truncate font-mono">{plain(path, 120)}</code>)}
    </div>}
  </details>;
}

const MOVE_HINT = { give: 'board-menu-move-give', 'take-back': 'board-menu-move-take-back', return: 'board-menu-move-return', accept: 'board-menu-move-accept', stage: 'board-menu-move-stage', reopen: 'board-menu-move-reopen', 'mark-done': 'board-menu-move-mark-done', 'send-to-review': 'board-menu-move-send-to-review' } as const;
const MENU_DESTINATIONS = ['backlog', 'todo', 'doing', 'review', 'done'] as const;
/** The column a person put the task in (Backlog or To do), which a Blocked task keeps. */
const stageOf = (task: BoardTaskModel): 'backlog' | 'todo' => task.fields?.stage === STAGE_TODO ? 'todo' : 'backlog';

/** t-6462: who created a card. On a machine's own board the hub has only that machine's word for it (`TaskFields.created_by`, taken
 *  unverified), so it is said as the machine's claim, and `flow` (a card the flow made there) as the flow, no person. The shared board's
 *  creator is said as before. */
export function createdByText(createdBy: string, machine?: string): string {
  if (machine === undefined) return t('board-task-created-by', { name: visible(createdBy) });
  // `Mesh::FLOW_RELEASER`: the word a machine's flow writes as the creator of the cards it makes.
  if (createdBy === 'flow') return t('board-task-created-by-flow-on-machine', { machine: visible(machine) });
  return t('board-task-created-by-on-machine', { name: visible(createdBy), machine: visible(machine) });
}

function Card({ task, at, projectId, writer, writerName, flowKey, frozen, give, review, column, onNavigate, selected, onSelect, onParent, colours, onDetails, onGiveBack, moveRights, onMove, up, down, reviewAsk, dragging, dropEdge, stale, choose, statusOf }: {
  task: BoardCard;
  /** The column it shows in. */
  at: ColumnId;
  projectId: string;
  writer?: string;
  /** t-6462: the name of the machine whose own board this is, which alone says who created a card there. */
  writerName?: string;
  /** t-6005: the key the board's flow is found by (`flowKey`). */
  flowKey?: string;
  frozen?: boolean;
  give?: BoardModel;
  review?: boolean;
  column: boolean;
  onNavigate?: () => void;
  selected: boolean;
  onSelect: () => void;
  onParent: (id: string) => void;
  colours: ReadonlyMap<string, MachineColour>;
  onGiveBack?: () => void;
  onDetails?: (trigger: HTMLElement) => void;
  moveRights: BoardMoveRights;
  onMove: (move: BoardMove, target: ColumnId, trigger: HTMLElement) => void;
  up?: () => void;
  down?: () => void;
  reviewAsk?: ReviewAsk;
  dragging?: boolean;
  dropEdge?: 'before' | 'after';
  stale?: boolean;
  /** t-10701: while the person chooses reports to accept together, this card's box. */
  choose?: ReviewChoose;
  /** ADR-0195: where another task of this board stands, by its task id (to name the one a report in Review waits for). */
  statusOf?: (taskId: string) => BoardTaskModel['status'] | undefined;
}) {
  const actions = useRef<HTMLDivElement>(null);
  // ADR-0195: a report in Review on a task that builds on one not accepted yet is not accepted before it: its keeper says so
  // (`waitsOnReview`; or `waits` from a hub that keeps the rule). Which one it waits for is read from the task's details.
  const editing = useContext(BoardEditContext);
  const cardApi = writer ? editing?.machine?.(writer) : editing;
  const reviewWaits = task.status === 'review' && waitsForReview(task.fields, cardApi);
  const readTask = cardApi?.read;
  const taskId = task.taskId;
  const blockedBy = reviewWaits && readTask && taskId
    // A dependency this board does not show (archived, or on another board) is not named: it may be done there.
    ? async () => (await readTask(projectId, taskId)).dependsOn?.find(id => { const status = statusOf?.(id); return !!status && status !== 'done'; })
    : undefined;
  const card = useRef<HTMLLIElement>(null);
  const actionsId = useId();
  const title = visibleText(task.title).trim() || t('board-task-untitled');
  // t-6005: a card the flow set aside on a machine's own board, which has no Blocked column for it: the chip says it, not "Returned".
  const flowBlocked = blockedByFlow(task);
  // t-3729: the card's right-click menu: what its buttons do, its agent's view, and its id to copy. Each is also on the card or in the
  // details. t-3918: "Move to" lists the columns this card can go to with an action the person already has (ADR-0148: a move keeps its
  // meaning, only an agent claims and only a person accepts), each behind the same check and question as that action's button:
  // Doing gives it to an agent, Backlog takes it back (asked in the details) or returns its review, Done accepts its review (the report
  // is read first, on the card). A column with no such action is not listed; a done task has none.
  const navigate = useContext(BoardTaskNavigation);
  const agentMenu = useContext(AgentMenuContext);
  const context = task.context;
  const moves: MenuItem[] = MENU_DESTINATIONS.flatMap(target => {
    const move = dropFor(at, target, moveRights, stageOf(task));
    return move && move !== 'place' ? [{ label: t(`board-col-${target}`), hint: t(MOVE_HINT[move]), run: () => {
      if (card.current) onMove(move, target, card.current);
    } }] : [];
  });
  const detailsItem = (open: (trigger: HTMLElement) => void): MenuItem => {
    // Capture the control before the menu takes focus. The card itself is a non-focusable list item.
    const item = card.current;
    const trigger = item?.querySelector<HTMLElement>(':focus') ?? item?.querySelector<HTMLElement>('[data-task-select]') ?? item;
    return { label: t('board-task-details'), run: () => { if (trigger) open(trigger); } };
  };
  const menuItems = (): MenuItem[] => [
    ...(onDetails ? [detailsItem(onDetails)] : []),
    ...(agentMenu.open && context?.agentId && context.online && !task.ownerHidden ? [{ label: t('board-menu-open-agent'), run: () => { agentMenu.open?.(context.agentId as string); onNavigate?.(); } }] : []),
    ...(context && !context.anchor ? CONTEXT_ACTIONS.filter(action => navigate[action] && canOpenTaskContext(context, action)).map(action => ({
      label: t(CONTEXT_LABEL[action]), run: () => { if (navigate[action]?.({ projectId, taskId: task.id, agentId: context.agentId })) onNavigate?.(); } })) : []),
    ...(give ? [{ label: t('give-action'), divider: true, run: () => giveAsk.ask(giveTaskOf(give, task)) }] : []),
    ...(moves.length ? [{ label: t('board-menu-move-to'), divider: !give, items: moves }] : []),
    ...(up ? [{ label: t('board-task-move-up'), run: up }] : []),
    ...(down ? [{ label: t('board-task-move-down'), run: down }] : []),
    ...(task.taskId ? [{ label: t('board-menu-copy-id'), divider: !give && !moves.length, hint: task.taskId, run: () => { void copyOrSay(task.taskId as string); } }] : []),
  ];
  // t-4142: the holder opens in one click, and the board makes way for it.
  const holder = agentMenu.open && openableHolder(task);
  const number = taskNumberOf(task.taskId);
  const parentTitle = task.parent && (visibleText(task.parent.title).trim() || t('board-task-untitled'));
  const parentId = task.parent?.id;
  return (
    <li ref={card} className={`kit-card kit-card--dense relative min-w-0 gap-2 ${task.fields?.priority === 4 ? 'border-risk/60' : ''} ${selected || choose?.on ? 'ring-2 ring-accent' : ''} ${dragging ? 'border-dashed opacity-40' : ''} ${dropEdge === 'before' ? 'before:absolute before:inset-x-0 before:top-0 before:border-t-2 before:border-accent' : dropEdge === 'after' ? 'after:absolute after:inset-x-0 after:bottom-0 after:border-b-2 after:border-accent' : ''}`} data-task-id={task.id} data-selected={selected || undefined} data-review-chosen={choose ? choose.on : undefined}
      {...mergeHandlers(contextMenu(t('board-menu', { title }), menuItems), { onClick: (event: ReactMouseEvent<HTMLLIElement>) => {
        if (event.target instanceof Element && event.currentTarget.contains(event.target) && !event.target.closest('button, a, summary, input, [tabindex]')) {
          onSelect();
        }
      } })}>
      <div className="flex min-w-0 items-start gap-2">
        {/* t-11729: a report the person may decide on has its box beside the title; the card still opens, moves and drags as any card. */}
        {choose && <input type="checkbox" className="review-choose" checked={choose.on} aria-label={t('board-batch-choose-card', { title })} data-review-choose={task.id}
          onClick={event => choose.toggle(event.shiftKey)} onChange={() => undefined} />}
        <button type="button" className="min-w-0 flex-1 cursor-pointer rounded-xs text-start text-strong font-semibold wrap-anywhere pointer-coarse:min-h-11"
          dir="auto" title={title} aria-pressed={selected} aria-controls={actionsId} data-task-select={task.id} onClick={event => {
            onSelect();
            if (event.detail === 0) actions.current?.querySelector<HTMLElement>('button:not([disabled]), a[href], summary')?.focus();
          }}>{plainProse(title, TITLE_MAX)}</button>
        {/* t-10886: the task's number, as agents and messages name it; a click copies it. t-10943: beside Details when the card has it,
            so it never takes width from the title; here only on a board without Details. */}
        {number && !onDetails && <TaskNumber id={number} className="mt-px" />}
      </div>
      <TaskChips task={task} colours={colours} />
      {task.flowRun && <FlowRunLine flowKey={flowKey} run={task.flowRun} inReview={task.status === 'review'} />}
      {task.flowRun && !onDetails && <FlowCardStep flowKey={flowKey} run={task.flowRun} />}
      {task.flowRun && !onDetails && <FlowNoteFold run={task.flowRun} />}
      <div className={`flex flex-wrap gap-1 empty:hidden ${flowBlocked && onGiveBack ? 'items-center' : ''}`}>
        {flowBlocked && <Tag><span className="inline-flex items-center gap-1" data-flow-blocked=""><Icon name="flow" className="size-3" />{t('flow-blocked-chip', { column: t('board-col-blocked') })}</span></Tag>}
        {flowBlocked && onGiveBack && <GiveBackToFlow onClick={onGiveBack} />}
        {!!task.fields?.priority && <Tag>{t(priorityKey(task.fields.priority))}</Tag>}
        {(task.fields?.labels ?? []).map(label => <Tag key={label}><bdi>{visible(label)}</bdi></Tag>)}
        {stale && <Tag><span className="text-risk">{t('board-task-stale')}</span></Tag>}
      </div>
      {task.fields?.createdBy && <span className="text-caption text-muted wrap-anywhere" data-created-by="">{createdByText(task.fields.createdBy, writer ? writerName ?? writer : undefined)}</span>}
      {/* ADR-0163 Amendment A: a person's own move is never shown as an agent's reviewed work. */}
      {task.status === 'review' && task.review?.byPerson && <span className="text-caption text-muted">{t('board-card-sent-to-review-by-person')}</span>}
      {task.status === 'done' && !task.owner && !task.ownerId && !task.ownerHidden && !!task.taskId && !task.taskId.startsWith('local:') && task.review?.state !== 'accepted'
        && <span className="text-caption text-muted">{t('board-card-marked-done-by-person')}</span>}
      {task.fields?.releaseReason && !flowBlocked && <p dir="auto" className="m-0 line-clamp-2 border-s-2 border-line ps-2 text-caption text-muted wrap-anywhere"
        title={visibleText(task.fields.releaseReason)}>{t('board-task-release-reason', { text: visibleText(task.fields.releaseReason) })}</p>}
      {task.waitsOnArchived ? <span className="text-caption text-muted">{t('board-card-waits-on-archived')}</span>
        : task.status === 'open' && task.fields?.waits ? <span className="text-caption text-muted">{t('board-card-waits')}</span>
        : (task.status === 'open' || task.status === 'claimed') && task.fields?.waitsOnReview
          && <span className="text-caption text-muted" data-waits-on-review="">{t('board-card-waits-on-review')}</span>}
      {task.subtasks && <div className="flex items-center gap-2 text-caption text-muted">
        <progress className="h-1 min-w-0 flex-1 appearance-none overflow-hidden rounded-full bg-surface-0 [&::-moz-progress-bar]:bg-finished [&::-webkit-progress-bar]:bg-surface-0 [&::-webkit-progress-value]:bg-finished"
          value={task.subtasks.accepted} max={task.subtasks.total} aria-label={t('board-card-subtask-progress', { accepted: task.subtasks.accepted, total: task.subtasks.total })} />
        <span aria-hidden="true" className="tabular-nums">{task.subtasks.accepted}/{task.subtasks.total}</span>
      </div>}
      {parentTitle && (parentId
        ? <button type="button" className="flex min-w-0 items-center gap-1 rounded-xs text-start text-caption text-accent hover:underline pointer-coarse:min-h-11"
          title={parentTitle} aria-label={t('board-card-parent-task', { title: parentTitle })} onClick={() => onParent(parentId)}>
          <span aria-hidden>↳</span><span className="min-w-0 truncate" dir="auto">{parentTitle}</span>
        </button>
        : <span className="truncate text-caption text-muted" dir="auto" title={parentTitle}>↳ {parentTitle}</span>)}
      {(task.status === 'claimed' || task.status === 'review') && !!task.held?.length && <HeldFiles paths={task.held} />}
      <div ref={actions} id={actionsId} role="group" aria-label={t('board-card-actions')} className="flex min-w-0 flex-wrap items-center gap-1 empty:hidden">
        {onDetails && <Button size="sm" variant="ghost" aria-label={t('board-task-details-for', { title })}
          onClick={event => onDetails(event.currentTarget)}>{t('board-task-details')}</Button>}
        {holder && <Button size="sm" variant="ghost" aria-label={t('board-card-open-holder-for', { agent: visible(task.owner) })}
          onClick={() => { agentMenu.open?.(holder); onNavigate?.(); }}><Icon name="terminal" className="size-3.5" />{t('board-card-open-holder')}</Button>}
        <OwnerActions task={task} projectId={projectId} onNavigate={onNavigate} />
        {task.flowRun && !onDetails && !task.taskId?.startsWith('local:') && <StopTaskFlow flowKey={flowKey} task={task}
          fallbackFocus={() => card.current?.querySelector<HTMLElement>('[data-task-select]') ?? null} />}
        {task.review && task.taskId && <BoardReview key={(task.review.reportRevision ?? task.review.revision).toString()} projectId={projectId} taskId={task.taskId} review={task.review} writer={writer} frozen={frozen} ask={reviewAsk} flowKey={flowKey} flowRun={task.flowRun}
          waits={reviewWaits} blockedBy={blockedBy} />}
        {give && <GiveButton task={giveTaskOf(give, task)} />}
        {review && task.status === 'open' && task.taskId && <PickupMark projectId={projectId} taskId={task.taskId} marked={!!task.pickup} />}
        {number && onDetails && <TaskNumber id={number} className="ms-auto" />}
        {task.handoffs && <div className="w-full"><BoardHandoffs deliveries={task.handoffs} /></div>}
      </div>
      <div className="flex min-w-0 flex-wrap items-center gap-1 empty:hidden">
        {column && <Tag>{t(`board-col-${at}`)}</Tag>}
        {task.pickedUp && task.status !== 'open' && <Tag>{t('board-card-picked-up')}</Tag>}
        {task.status === 'claimed' && task.ownerSkips && <Tag><span className="inline-flex items-center gap-1 text-risk"><Icon name="bolt" className="size-3" />{t('board-card-does-not-ask')}</span></Tag>}
      </div>
    </li>
  );
}

/** ADR-0163 follow-up (t-5512): Add inside To do, where the hub keeps To do and this window edits the board. The new task lands there. */
function AddToTodo({ onAdd, row }: { onAdd: (trigger: HTMLElement) => void; /** A phone's tab: a low-key row, like an empty lane's slot. */ row?: boolean }) {
  const label = t('board-task-add-to', { column: t('board-col-todo') });
  if (row) return <button type="button" data-board-add-todo="row" onClick={event => onAdd(event.currentTarget)}
    className="flex w-full flex-none items-center justify-center gap-1.5 rounded-s border border-dashed border-line px-3 py-2 text-caption text-muted hover:border-line-strong hover:text-ink pointer-coarse:min-h-11">
    <Icon name="plus" className="size-3.5" />{label}</button>;
  return <button type="button" className="ide-iconbtn pointer-coarse:size-11" data-board-add-todo="" aria-label={label} title={label}
    onClick={event => onAdd(event.currentTarget)}><Icon name="plus" /></button>;
}

const laneLook = (lane: Lane): { tone: Tone; icon: IconName } => lane.by === 'column' ? COLUMN_LOOK[lane.column]
  : lane.by === 'machine' ? { tone: 'plain', icon: 'monitor' }
  : lane.agent ? { tone: 'working', icon: 'terminal' } : { tone: 'plain', icon: 'stack' };
const laneName = (lane: Lane): string => lane.by === 'column' ? t(`board-col-${lane.column}`)
  : lane.by === 'machine' ? lane.machine.name || t('board-lane-no-machine') : lane.agent || t('board-lane-nobody');

function LaneHead({ lane, id, colours, onAdd, action, onFold }: { lane: Lane; id: string; colours: ReadonlyMap<string, MachineColour>; onAdd?: (trigger: HTMLElement) => void; /** t-10701: the Review column's Choose several. */ action?: ReactNode; /** t-11729: folds the lane to a strip. */ onFold?: () => void }) {
  const look = laneLook(lane);
  const name = laneName(lane);
  return (
    <h3 id={id} className={`m-0 flex flex-none items-center gap-2 border-b border-line px-1 pb-2 text-strong font-semibold normal-case tracking-normal text-ink kit-tone-${look.tone}`}>
      <span aria-hidden className="kit-chip size-6!"><Icon name={look.icon} className="size-3.5" /></span>
      {lane.by === 'machine' && lane.machine.id && <MachineDot id={lane.machine.id} colours={colours} />}
      <span className="min-w-0 flex-1 truncate" dir="auto" title={visible(name)}>{visible(name)}</span><Tag>{lane.total}</Tag>
      {onAdd && <AddToTodo onAdd={onAdd} />}
      {action}
      {onFold && <LaneFold name={visible(name)} onFold={onFold} />}
    </h3>
  );
}

/** docs/ux/phone.md (t-4141): on a phone-narrow window the columns are tabs, each saying its count, and one column shows at a time. One tab
 *  stop; the arrow keys (and Home, End) move and choose, as the Agents list's tabs do. The row scrolls when the names do not fit (a
 *  narrow phone, a longer language): the chosen tab is brought whole into view, since focus alone leaves a half-shown tab where it is. */
function LaneTabs({ lanes, chosen, idOf, panel, onChoose }: {
  lanes: readonly Lane[];
  chosen: string;
  idOf: (lane: Lane) => string;
  panel: string;
  onChoose: (id: string) => void;
}) {
  const row = useRef<HTMLDivElement>(null);
  useEffect(() => {
    row.current?.querySelector<HTMLElement>('[aria-selected="true"]')?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  }, [chosen]);
  const key = (e: ReactKeyboardEvent<HTMLElement>) => {
    const i = lanes.findIndex(lane => lane.id === chosen);
    const rtl = getComputedStyle(e.currentTarget).direction === 'rtl';
    const step = { ArrowRight: rtl ? -1 : 1, ArrowLeft: rtl ? 1 : -1 }[e.key];
    const next = step !== undefined ? lanes[(i + step + lanes.length) % lanes.length]
      : e.key === 'Home' ? lanes[0] : e.key === 'End' ? lanes[lanes.length - 1] : undefined;
    if (!next) return;
    e.preventDefault();
    onChoose(next.id);
    document.getElementById(idOf(next))?.focus();
  };
  return <div ref={row} role="tablist" aria-label={t('board-lane-tabs')} className="board-lane-tabs">
    {lanes.map(lane => lane.by === 'column' && <button key={lane.id} id={idOf(lane)} type="button" role="tab" data-lane-tab={lane.column}
      aria-selected={lane.id === chosen} aria-controls={lane.id === chosen ? panel : undefined} tabIndex={lane.id === chosen ? 0 : -1}
      onClick={() => onChoose(lane.id)} onKeyDown={key}>
      {t(`board-col-${lane.column}`)}{' '}<span className="board-lane-tabs__count">{lane.total}</span>
    </button>)}
  </div>;
}

function BoardTools({ query, onChange, shown, tasks, groups, colours, add, side = false }: {
  query: BoardQuery;
  onChange: (q: BoardQuery) => void;
  shown: number;
  tasks: readonly BoardCard[];
  groups: readonly BoardGroup[];
  colours: ReadonlyMap<string, MachineColour>;
  add?: ReactNode;
  /** The window's second area holds the agent, machine, role, label and priority filters, the order and the grouping (t-4304, t-4357). */
  side?: boolean;
}) {
  // The field can be narrow even on a desktop with both sidebars open. Keep the full hint available at every width.
  const input = useRef<HTMLInputElement>(null);
  const [compact, setCompact] = useState(false);
  useEffect(() => {
    const field = input.current;
    if (!field || typeof ResizeObserver === 'undefined') return;
    const watch = new ResizeObserver(([entry]) => {
      if (entry) setCompact(entry.contentRect.width < 27 * (parseFloat(getComputedStyle(field).fontSize) || 16));
    });
    watch.observe(field);
    return () => watch.disconnect();
  }, []);
  const hint = t('board-filter-placeholder');
  const withFacets = !side;
  const facets = (by: 'agent' | 'machine', items: BoardIdentity[]) => items.length > 0 &&
    <div role="group" aria-label={t(`board-filter-${by}`)} className="flex min-w-0 flex-wrap items-center gap-1">
      <span className="text-caption text-muted">{t(`board-filter-${by}`)}</span>
      {items.map(({ id, name }) => <button key={id} type="button" aria-pressed={query[by] === id} title={visible(name)}
        className="kit-tag max-w-48 cursor-pointer gap-1 hover:text-ink aria-pressed:bg-surface-raised aria-pressed:text-accent aria-pressed:ring-1 aria-pressed:ring-accent pointer-coarse:min-h-11"
        onClick={() => onChange({ ...query, [by]: query[by] === id ? undefined : id })}>
        {by === 'machine' && <MachineDot id={id} colours={colours} />}
        <span className="min-w-0 truncate" dir="auto">{plain(name, OWNER_MAX)}</span>
      </button>)}
    </div>;
  const agents = filterChoices(tasks, query, 'agent');
  const machines = filterChoices(tasks, query, 'machine');
  const roles = roleChoices(tasks, query);
  const labels = useMemo(() => boardLabels(tasks), [tasks]);
  const hasPriority = tasks.some(task => task.fields?.priority) || query.priority !== undefined;
  const ranked = hasPriority || tasks.some(task => task.fields?.rank);
  return (
    <div data-board-tools="" className="flex max-h-[45%] flex-none flex-wrap items-center gap-x-3 gap-y-2 overflow-auto border-b border-line bg-surface-0 px-3 py-2">
      <FilterField inputRef={input} value={query.text} maxLength={FILTER_MAX} label={t('board-filter-label')}
        placeholder={compact ? undefined : hint} aria-description={hint} title={hint}
        className="flex-[1_1_14rem]" onChange={(text) => onChange({ ...query, text })} />
      {add}
      {!side && <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-2">
        <SegmentedControl label={t('board-sort-label')} value={query.sort} onChange={(sort) => onChange({ ...query, sort })}
          items={BOARD_SORTS.map(value => {
            const label = t(value === 'added' && ranked ? 'board-sort-backlog' : `board-sort-${value}`);
            return { value, label, title: label };
          })} />
        <SegmentedControl label={t('board-group-label')} value={query.group} onChange={(group) => onChange({ ...query, group })}
          items={groups.map((v) => ({ value: v, label: t(`board-group-${v}`), title: t(`board-group-${v}`) }))} />
      </div>}
      {withFacets && (hasPriority || labels.length > 0 || query.label) && <div className="flex min-w-0 flex-wrap gap-2">
        {hasPriority && <select aria-label={t('board-task-filter-priority')} value={query.priority ?? ''} className="min-h-11 rounded-s border border-line bg-surface-1 px-2 text-sm"
          onChange={event => onChange({ ...query, priority: event.target.value === '' ? undefined : Number(event.target.value) })}>
          <option value="">{t('board-task-filter-priority')}</option>
          {PRIORITIES.map(priority => <option key={priority} value={priority}>{t(priorityKey(priority))}</option>)}
        </select>}
        {(labels.length > 0 || query.label) && <select aria-label={t('board-task-filter-label')} value={query.label ?? ''} className="max-w-48 min-h-11 rounded-s border border-line bg-surface-1 px-2 text-sm"
          onChange={event => onChange({ ...query, label: event.target.value || undefined })}>
          <option value="">{t('board-task-filter-label')}</option>
          {labels.map(label => <option key={label.id} value={label.id}>{visible(label.name)}</option>)}
        </select>}
      </div>}
      {withFacets && (agents.length > 0 || machines.length > 0 || roles.length > 0) && <div className="flex w-full min-w-0 flex-wrap items-center gap-x-4 gap-y-2">
        {facets('agent', agents)}
        {facets('machine', machines)}
        {roles.length > 0 && <div role="group" aria-label={t('board-filter-role')} className="flex min-w-0 flex-wrap items-center gap-1">
          <span className="text-caption text-muted">{t('board-filter-role')}</span>
          {roles.map(role => <button key={role} type="button" aria-pressed={query.role === role} data-board-role={role}
            className="kit-tag cursor-pointer hover:text-ink aria-pressed:bg-surface-raised aria-pressed:text-accent aria-pressed:ring-1 aria-pressed:ring-accent pointer-coarse:min-h-11"
            onClick={() => onChange({ ...query, role: query.role === role ? undefined : role })}>{t(`team-role-${role}`)}</button>)}
        </div>}
      </div>}
      {filtering(query) && <span role="status" className="text-caption text-muted">{t('board-filter-count', { count: shown, total: tasks.length })}</span>}
    </div>
  );
}

/** How a board's cards may be grouped: by machine only where the project spans more than one. */
export function boardGroups(board: Pick<BoardModel, 'folders' | 'tasks'>): readonly BoardGroup[] {
  const ids = new Set(board.folders.map(folder => folder.nodeId));
  for (const task of board.tasks) if (task.machine) ids.add(task.machine.id);
  return ids.size > 1 ? BOARD_GROUPS : BOARD_GROUPS.filter(group => group !== 'machine');
}

/** The board's cards with each holder's team role (ADR-0155 point 10), as its columns and the window's Show rows (t-4304) filter them. */
export function useBoardCards(board: BoardModel): readonly BoardCard[] {
  const team = useContext(TeamContext);
  const teamWriter = teamBoard(board)?.writer?.id;
  const shownTeam = teamBoard(board) && team?.teams?.get(teamKey(board.projectId, teamWriter));
  return useMemo(() => withRoles(board.tasks, rolesByAgent(shownTeam, team?.agents ?? [])), [board.tasks, shownTeam, team?.agents]);
}

/** A board's columns. With `queryKey` the filter is the one the window's second area also shows (t-4304, `boardQuery.ts`): the agent,
 *  machine, role, label and priority filters, the order and the grouping are then there (t-4357), and so is Add task (the second area's
 *  head asks for its dialog here); this bar keeps the search. `ownAdd`: a phone has no second area, so Add task stays in this bar. */
export function BoardColumns({ board, onNavigate, queryKey, ownAdd, tools, onOpenFlow }: { board: BoardModel; onNavigate?: () => void; queryKey?: string; ownAdd?: boolean; /** Beside the search: the phone's Show. */ tools?: ReactNode; /** t-6005: opens the project's Flow page. */ onOpenFlow?: () => void }) {
  const [shown, setShown] = useState<Record<string, number>>({});
  const [ownQuery, setOwnQuery] = useState<BoardQuery>(ALL_TASKS);
  const shared = useSharedBoardQuery(queryKey);
  const query = shared ? shared.query : ownQuery;
  const setQuery = shared ? shared.set : setOwnQuery;
  const [selected, setSelected] = useState<string>();
  const [reveal, setReveal] = useState<{ id: string }>();
  // t-4141: the column a phone-narrow window shows; none chosen yet is the first that holds a task.
  const [laneTab, setLaneTab] = useState<string>();
  const narrow = useSyncExternalStore(subscribeNarrow, isNarrow, () => false);
  const root = useRef<HTMLDivElement>(null);
  const [needsTabs, measured] = useBoardTabs();
  // t-11729: each lane's width and fold, as the person left them on this board.
  const [lanePrefs, setLanePref] = useLanePrefs(`${board.writer?.id ?? 'hub'}:${board.projectId}`);
  const [rowEl, setRowEl] = useState<HTMLDivElement | null>(null);
  const laneRow = useRef<HTMLDivElement | null>(null);
  laneRow.current = rowEl;
  const [rowEdges, setRowEdges] = useState({ start: false, end: false });
  const measureRow = useCallback(() => {
    const el = laneRow.current;
    if (!el) return;
    // In a right-to-left page scrollLeft runs from 0 down to minus the overflow.
    const from = Math.abs(el.scrollLeft);
    const more = el.scrollWidth - el.clientWidth;
    const start = from > 1;
    const end = from < more - 1;
    setRowEdges((was) => (was.start === start && was.end === end ? was : { start, end }));
  }, []);
  useLayoutEffect(measureRow);
  useEffect(() => {
    if (!rowEl || typeof ResizeObserver === 'undefined') return;
    const watch = new ResizeObserver(measureRow);
    watch.observe(rowEl);
    return () => watch.disconnect();
  }, [rowEl, measureRow]);
  const frame = useCallback((el: HTMLDivElement | null) => { root.current = el; measured(el); }, [measured]);
  const headingPrefix = useId();
  const editing = useContext(BoardEditContext);
  const reviewApi = useContext(BoardReviewContext);
  // ADR-0163 (t-6186): a machine's own board takes the owner's edits where that machine offers them (`board.stage.v1`), sent to it.
  const writerId = board.writer?.id;
  const api = useMemo(() => writerId ? editing?.machine?.(writerId) : editing, [writerId, editing]);
  // F518994: an open dialog alone goes on over a dropped link, with the held edits in their away form; the board's buttons read `api`.
  const awayEditing = useContext(BoardEditAwayContext);
  const awayApi = useMemo(() => writerId ? awayEditing?.machine?.(writerId) : awayEditing, [writerId, awayEditing]);
  const dialogEdits = api ?? awayApi;
  // Where a person moves and adds cards: the hub's shared board, or a machine's own board that takes it.
  const editable = !!board.shared || !!board.writer;
  // ADR-0155 point 10: each card says its holder's team role, and the Board filters by it.
  const tasks = useBoardCards(board);
  const [dialog, setDialog] = useState<{ task?: string; lookup?: boolean; intent?: TaskIntent; todo?: boolean; trigger: HTMLElement }>();
  // ADR-0163: To do shows where the board's writer keeps the stage: the hub, or a machine that offers it (t-6186).
  const todo = editable && !!api?.stage;
  const [reviewMove, setReviewMove] = useState<{ task: string; ask: ReviewAsk }>();
  const [moveStatus, setMoveStatus] = useState('');
  const placePending = useRef(false);
  const editGen = useRef(0);
  const [now, setNow] = useState(hubNow);
  const anyClaims = board.tasks.some(task => task.status === 'claimed');
  const statusOf = useCallback((id: string) => board.tasks.find(task => task.taskId === id)?.status, [board.tasks]);
  useEffect(() => {
    if (!anyClaims) return;
    setNow(hubNow());
    const clock = setInterval(() => setNow(hubNow()), 30_000);
    return () => clearInterval(clock);
  }, [anyClaims]);
  const boardTask = dialog?.task ? board.tasks.find(task => task.id === dialog.task) : undefined;
  // F518994: a task deleted while its dialog is open stays shown as it was last, so what was typed is seen before it goes.
  const lastTask = useRef<BoardTaskModel | undefined>(undefined);
  useLayoutEffect(() => { if (boardTask) lastTask.current = boardTask; }, [boardTask]);
  const dialogTask = boardTask ?? (dialog?.task && lastTask.current?.id === dialog.task ? lastTask.current : undefined);
  // Said only with the live edits back: until then (the return's snapshot and the rows that follow it) a missing task is not yet news.
  const dialogGone = !!dialogTask && !boardTask && !!api;
  // t-6381 (#1279): a card on a machine's own board opens its details read from that machine, read-only: the hub board's edits
  // (Edit task, Archive, the backlog moves) are not offered there, since that board keeps no Archive and its moves are on the card.
  // t-6432: a person's Mark done or Send to review moved there from the card is asked in them, at the claim revision read.
  const detailsApi = useMemo(() => writerId && dialogEdits
    ? { ...(dialogEdits.read ? { read: dialogEdits.read } : {}), ...(dialogEdits.finish ? { finish: dialogEdits.finish } : {}), ...(dialogEdits.away ? { away: true as const } : {}) }
    : dialogEdits, [writerId, dialogEdits]);
  const projectMachines = useMemo(() => {
    const ids = new Set(board.folders.map(folder => folder.nodeId));
    for (const task of board.tasks) if (task.machine) ids.add(task.machine.id);
    return [...ids];
  }, [board.folders, board.tasks]);
  const chosenColours = useMachineColours();
  const colours = useMemo(() => assignMachineColours(board.machineIds ?? projectMachines, chosenColours), [board.machineIds, projectMachines, chosenColours]);
  const groups = boardGroups(board);
  const activeQuery = groups.includes(query.group) ? query : { ...query, group: 'column' } as const;
  const changeQuery = (next: BoardQuery) => { setQuery(next); setShown({}); setReveal(undefined); setReviewMove(undefined); setMoveStatus(''); };
  // Each project starts with its full board.
  // A shared query is already the board's own (`boardQuery.ts`), and the second area may have set it before the columns open.
  useEffect(() => {
    editGen.current += 1;
    placePending.current = false;
    setShown({}); setOwnQuery(ALL_TASKS); setSelected(undefined); setReveal(undefined); setDialog(undefined); setLaneTab(undefined); setReviewMove(undefined); setMoveStatus('');
    return () => {
      editGen.current += 1;
      placePending.current = false;
    };
  }, [board.projectId, board.writer?.id]);
  useLayoutEffect(() => {
    if (!reveal) return;
    const buttons = root.current?.querySelectorAll<HTMLButtonElement>('[data-task-select]');
    if (buttons) [...buttons].find(button => button.dataset.taskSelect === reveal.id)?.focus();
  }, [reveal]);
  const focusParent = (id: string) => {
    const parent = board.tasks.find(task => task.id === id);
    if (!parent) return;
    if (!choreTasks(tasks.filter(task => task.id === id), activeQuery).length) changeQuery(unfiltered(activeQuery));
    setSelected(id);
    setReveal({ id });
    setLaneTab(`col:${columnOf(parent, todo)}`);
  };
  const lanes = lanesOf(tasks, activeQuery, shown, board.reviewEnabled, reveal?.id, todo);
  // t-10701: several reports in Review chosen and accepted together; Shift chooses a run of them in the column's order.
  const reviewLane = lanes.find(lane => lane.by === 'column' && lane.column === 'review');
  const batch = useReviewBatch(board, useMemo(() => reviewLane?.cards.map(card => card.id) ?? [], [reviewLane]));
  // ADR-0095 Amendment A (t-2315): a local board's card is given on its writer's machine, while the hub published that machine's link with
  // `task.dispatch.local_writer.v1`.
  const canGive = useCanGive(board.writer && !offersLocalGive(board.writer.id) ? '' : board.projectId, board.writer?.id);
  const inOrder = activeQuery.group === 'column' && activeQuery.sort === 'added' && !filtering(activeQuery);
  const openQueue = useMemo(() => backlog(board.tasks), [board.tasks]);
  const openPositions = useMemo(() => new Map(openQueue.map((task, position) => [task.id, position])), [openQueue]);
  // ADR-0163: `rank` orders each of Backlog and To do. A column's queue is the open tasks in it, in the board's order; a place before a
  // card past its last one is before the next open task of the whole board, so the order stays one order.
  const queues = useMemo(() => {
    const by = new Map<ColumnId, BoardTaskModel[]>();
    for (const task of openQueue) { const at = columnOf(task, todo); by.set(at, [...(by.get(at) ?? []), task]); }
    return by;
  }, [openQueue, todo]);
  const queueOf = (task: BoardTaskModel) => { const at = columnOf(task, todo); return at === 'backlog' || at === 'todo' ? queues.get(at) ?? [] : []; };
  const beforeAt = (queue: readonly BoardTaskModel[], to: number) => {
    if (to < queue.length) return queue[to]?.taskId ?? '';
    const last = queue.at(-1);
    const after = last ? openPositions.get(last.id) : undefined;
    return after === undefined ? '' : openQueue[after + 1]?.taskId ?? '';
  };
  const rightsFor = (task: BoardCard): BoardMoveRights => {
    const recorded = !!task.taskId && !task.taskId.startsWith('local:');
    const review = !!task.taskId && task.review?.state === 'pending' && reviewMayDecide(reviewApi, board.writer?.id, board.frozen);
    const shapes = recorded && editable && !!api?.edit && !board.frozen;
    // ADR-0163 Amendment A: the owner's own Mark done and Send to review, on a hub that takes them; Review needs a board with Review.
    // t-6432: on a machine's own board too, where that machine takes them (`board.finish.v1`, t-6360: its `finish` is the window's
    // only there).
    const finishes = recorded && (!!board.shared || !!board.writer) && !!api?.finish && !board.frozen;
    return { give: canGive && !board.frozen, 'take-back': recorded && !!api?.takeBack && !board.frozen,
      return: review, accept: review, place: shapes && inOrder, stage: shapes && todo, reopen: shapes && todo,
      'mark-done': finishes, 'send-to-review': finishes && !!board.reviewEnabled };
  };
  const moveFor = (task: BoardCard, target: BoardDrop) => dropFor(columnOf(task, todo), target.column, rightsFor(task), stageOf(task));
  const sendEdit = async (request: Parameters<NonNullable<BoardEditApi['edit']>>[1]) => {
    if (!api?.edit || placePending.current) return;
    placePending.current = true;
    const mine = editGen.current;
    try { await api.edit(board.projectId, request); }
    catch (error) { if (editGen.current === mine) setMoveStatus(boardText(boardProblem(error))); }
    finally { if (editGen.current === mine) placePending.current = false; }
  };
  const place = async (task: BoardCard, beforeTaskId: string) => {
    if (!task.taskId || !rightsFor(task).place) return;
    await sendEdit({ place: { taskId: task.taskId, beforeTaskId } });
  };
  const toTodo = (task: BoardCard) => async () => {
    if (task.taskId && api?.edit) await api.edit(board.projectId, { change: { taskId: task.taskId, stage: STAGE_TODO } });
  };
  const activeDialog = dialog && dialogEdits && detailsApi && (!dialog.task || dialogTask) &&
    <BoardTaskDialog key={dialog.task ?? (dialog.lookup ? 'lookup' : dialog.todo ? 'create-todo' : 'create')} board={board} task={dialogTask} api={dialog.task ? detailsApi : dialogEdits}
      onGiveBack={boardTask && rightsFor(boardTask).stage && !api?.away && blockedByFlow(boardTask) ? toTodo(boardTask) : undefined}
      {...(dialogGone ? { gone: true } : {})}
      lookup={dialog.lookup} intent={dialog.intent} todo={dialog.todo} returnFocus={dialog.trigger} fallbackFocus={() => root.current} onNavigate={onNavigate}
      onOpenTask={id => setDialog(current => current === dialog ? { task: id, trigger: dialog.trigger } : current)}
      onClose={() => setDialog(current => current === dialog ? undefined : current)} />;
  const runMove = (task: BoardCard, move: BoardMove, target: ColumnId, trigger: HTMLElement) => {
    if (!dropFor(columnOf(task, todo), target, rightsFor(task), stageOf(task))) return;
    setMoveStatus('');
    const taskId = task.taskId ?? '';
    const stage = target === 'todo' ? STAGE_TODO : 0;
    if (move === 'give') giveAsk.ask(giveTaskOf(board, task));
    if (move === 'take-back') setDialog({ task: task.id, intent: target === 'todo' ? 'take-back-todo' : 'take-back', trigger });
    // ADR-0163 Amendment A: asked in the details, where the claim revision is read and the person presses the button.
    if (move === 'mark-done' || move === 'send-to-review') setDialog({ task: task.id, intent: move, trigger });
    if (move === 'stage') void sendEdit({ change: { taskId, stage } });
    if (move === 'reopen') void sendEdit({ reopen: { taskId, stage } });
    if (move === 'return' || move === 'accept') {
      setLaneTab('col:review');
      const then = move === 'return' && target === 'todo' ? toTodo(task) : undefined;
      setReviewMove(previous => ({ task: task.id, ask: { decision: move, n: (previous?.ask.n ?? 0) + 1, ...(then ? { then } : {}) } }));
    }
  };
  const finishDrag = (source: BoardCard, target: BoardDrop, trigger: HTMLElement) => {
    const task = tasks.find(current => current.id === source.id);
    if (!task || activeQuery.group !== 'column') return;
    const move = columnOf(task, todo) === columnOf(source, todo) && moveFor(task, target);
    if (!move) {
      setMoveStatus(t('board-drop-refused', { target: t(`board-col-${target.column}`) }));
      return;
    }
    if (move !== 'place') { runMove(task, move, target.column, trigger.isConnected ? trigger : root.current ?? trigger); return; }
    if (target.tab) return;
    const queue = queueOf(task);
    const position = (id: string) => { const at = queue.findIndex(item => item.id === id); return at < 0 ? undefined : at; };
    const from = position(task.id);
    const to = target.before !== undefined ? position(target.before)
      : target.after !== undefined ? (position(target.after) ?? -1) + 1 : undefined;
    if (from === undefined || to === undefined || to === from || to === from + 1) return;
    void place(task, beforeAt(queue, to));
  };
  const drag = useBoardDrag(root, {
    moveFor, useTab: column => setLaneTab(`col:${column}`), finish: finishDrag,
  }, `${board.projectId}:${board.writer?.id ?? ''}:${JSON.stringify(activeQuery)}`);
  // t-4357: with the second area holding the filter, Add task is its head's (the frame's one primary action), which asks for this dialog.
  const ask = useAddTaskAsk(queryKey);
  const adds = editable && !!api?.edit;
  // ADR-0163: To do is the hub's (`board.stage.v1`): its column adds there.
  const addTodo = adds && api?.stage ? (trigger: HTMLElement) => setDialog({ todo: true, trigger }) : undefined;
  useEffect(() => {
    if (!ask || !adds) return;
    takeAddTask();
    setDialog({ trigger: ask.trigger });
  }, [ask, adds]);
  // t-10886: the palette asked for a task by its number: its details open over the columns, as a click on its card opens them, and the
  // keyboard goes back to that card (or the board) when they close.
  const openAsk = useOpenTaskAsk(queryKey);
  const opens = !!api && (!!api.read || (board.shared && !!api.edit));
  useEffect(() => {
    if (!openAsk) return;
    takeOpenTask();
    const task = board.tasks.find(x => x.id === openAsk.task);
    const at = root.current;
    if (!task || !opens || !at) return;
    const card = [...at.querySelectorAll<HTMLElement>('[data-task-select]')].find(button => button.dataset.taskSelect === task.id);
    setDialog({ task: task.id, trigger: card ?? at });
  }, [openAsk, opens, board.tasks]);
  const add = (!shared || ownAdd) && adds && <Button variant="primary" size="sm" onClick={event => setDialog({ trigger: event.currentTarget })}>
    <Icon name="plus" className="size-4" />{t('board-task-add')}
  </Button>;
  const lookup = api?.byId && api.read && <Button onClick={event => setDialog({ lookup: true, trigger: event.currentTarget })}>{t('board-task-find')}</Button>;
  if (board.tasks.length === 0) return <div ref={root} tabIndex={-1} className="grid min-h-0 flex-1 place-content-center bg-surface-0 p-3">
    <BoardLateEdits projectId={board.projectId} />
    <EmptyState icon="board" title={t('board-view-empty-title')} line={emptyLine(board)} action={add || lookup} />
    {activeDialog}
  </div>;
  const matching = lanes.reduce((n, l) => n + l.total, 0);
  const columns = activeQuery.group === 'column' ? lanes.length : 0;
  const tabbed = columns > 1 && (narrow || needsTabs);
  // t-11729: a column starts folded only while the whole board has nothing in it (not because a filter hides its cards), and To do, whose
  // head adds a task, never does; a phone-narrow window keeps its own layout, without folds or widths.
  const framed = !narrow;
  const used = new Set(tasks.map(task => columnOf(task, todo)));
  const tabLane = tabbed ? lanes.find(lane => lane.id === laneTab) ?? lanes.find(lane => lane.total > 0) ?? lanes[0] : undefined;
  const tabId = (lane: Lane) => `${headingPrefix}-tab-${lane.id}`;
  const panelId = `${headingPrefix}-panel`;
  return (
    <div ref={frame} tabIndex={-1} className="@container flex min-h-0 flex-1 flex-col" data-board-frame=""
      onPointerDown={event => {
        if (columns === 0 || !(event.target instanceof Element)) return;
        const card = event.target.closest<HTMLElement>('[data-task-id]');
        const task = card && tasks.find(item => item.id === card.dataset.taskId);
        if (card && task && !event.target.closest('[data-review-choose]')) { setMoveStatus(''); drag.start(event, task, card, plainProse(task.title, TITLE_MAX)); }
      }}
      onClickCapture={event => { if (drag.ignoreClick.current) { event.preventDefault(); event.stopPropagation(); } }}>
      <BoardTools add={<>{tools}{add}</>} query={activeQuery} onChange={changeQuery} shown={matching} tasks={tasks} groups={groups} colours={colours} side={!!shared} />
      <BoardLateEdits projectId={board.projectId} />
      {onOpenFlow && <BoardFlowLine flowKey={flowKeyOf(board)} tasks={board.tasks} onOpen={onOpenFlow} />}
      {tabLane && matching > 0 && <LaneTabs lanes={lanes} chosen={tabLane.id} idOf={tabId} panel={panelId} onChoose={id => { setReviewMove(undefined); setLaneTab(id); }} />}
      {moveStatus && <p role="status" className="m-0 px-3 text-caption text-muted">{moveStatus}</p>}
      {matching === 0 ? <div data-board-none="" className="grid min-h-0 flex-1 place-content-center bg-surface-0 p-3">
        <EmptyState icon="search" title={t('board-filter-none-title')} line={t('board-filter-none-hint')}
          action={<Button onClick={() => changeQuery(unfiltered(activeQuery))}>{t('board-filter-clear')}</Button>} />
      </div> : <div data-board-lanes="" ref={tabLane ? undefined : setRowEl} onScroll={tabLane ? undefined : measureRow}
        data-fade-start={!tabLane && rowEdges.start ? '' : undefined} data-fade-end={!tabLane && rowEdges.end ? '' : undefined} className={tabLane
        // t-5499: the lanes fill the board and never scroll it; each lane's cards scroll by themselves. ADR-0163: columns, like agents' or
        // machines' lanes, are one row as tall as the board that scrolls sideways when they do not fit; a tab shows one column.
        ? 'grid min-h-0 flex-1 auto-rows-[minmax(0,1fr)] grid-cols-1 gap-3 overflow-hidden bg-surface-0 p-3'
        : 'board-lane-row flex min-h-0 flex-1 gap-3 overflow-x-auto overflow-y-hidden overscroll-x-contain bg-surface-0 p-3'}>
        {(tabLane ? [tabLane] : lanes).map((lane, i) => {
          const headId = `${headingPrefix}-${i}`;
          const pref = lanePrefs[lane.id];
          const dropping = drag.view?.allowed && lane.by === 'column' && drag.view.target?.column === lane.column ? 'ring-2 ring-accent' : '';
          // t-11729: a folded lane (the person's fold, or an empty column nobody unfolded) is a strip with its name and count; it still
          // takes a dropped card (its `data-column`). A phone's tab is never folded.
          if (!tabLane && framed && isFolded(pref, lane.by === 'column' && lane.column !== 'todo' && !used.has(lane.column))) {
            const look = laneLook(lane);
            return <section key={lane.id} aria-label={visible(laneName(lane))} data-lane-frame="" data-folded=""
              data-column={lane.by === 'column' ? lane.column : undefined}
              data-lane={lane.by === 'agent' ? lane.agent || '-' : lane.by === 'machine' ? lane.machine.id || '-' : undefined}
              style={laneStyle(true, undefined)} className={`flex min-h-0 flex-col rounded-m border border-line ${dropping}`}>
              <FoldedLane name={visible(laneName(lane))} count={lane.total} icon={look.icon} tone={look.tone} onUnfold={() => setLanePref(lane.id, { ...pref, fold: false })} />
            </section>;
          }
          return (
            <section key={lane.id} aria-labelledby={tabLane ? tabId(lane) : headId} role={tabLane ? 'tabpanel' : undefined} id={tabLane ? panelId : undefined}
              onKeyDown={lane === reviewLane ? batch.onKeyDown : undefined}
              data-column={lane.by === 'column' ? lane.column : undefined} data-lane-frame={tabLane || !framed ? undefined : ''}
              data-lane={lane.by === 'agent' ? lane.agent || '-' : lane.by === 'machine' ? lane.machine.id || '-' : undefined}
              style={tabLane || !framed ? undefined : laneStyle(false, pref?.width)}
              className={`flex min-h-0 ${tabLane ? 'min-w-0' : 'relative min-w-[var(--board-column-min)]'} flex-col gap-2 rounded-m border border-line p-2 ${!tabLane && !framed ? 'flex-[1_0_16rem]' : ''} ${dropping}`}>
              {!tabLane && <LaneHead lane={lane} id={headId} colours={colours} onAdd={lane.by === 'column' && lane.column === 'todo' ? addTodo : undefined}
                action={lane === reviewLane ? batch.head : undefined} onFold={framed ? () => setLanePref(lane.id, { ...pref, fold: true }) : undefined} />}
              {!tabLane && framed && <LaneEdge name={visible(laneName(lane))} width={pref?.width} onWidth={(width) => setLanePref(lane.id, { ...pref, width })} />}
              {tabLane && lane === reviewLane && batch.head && <div className="flex justify-end">{batch.head}</div>}
              {/* A phone's tabs draw no head: the To do tab's panel has the add at its top. */}
              {tabLane && lane.by === 'column' && lane.column === 'todo' && addTodo && <AddToTodo onAdd={addTodo} row />}
              {lane.by === 'column' && lane.column === 'done' && board.shared && !board.frozen && api?.edit && <ArchiveDone projectId={board.projectId} ids={archivableDone(board.tasks)} edit={api.edit} />}
              <div data-lane-scroll="" className="-mx-1 grid min-h-0 flex-1 content-start gap-2 overflow-y-auto overscroll-y-contain px-1 py-0.5">
              {lane.total === 0 && lane.by === 'column' ? <p className="m-0 rounded-s border border-dashed border-line px-3 py-4 text-center text-caption text-muted">{t(`board-col-${lane.column}-empty`)}</p> : <ul className="m-0 grid list-none gap-2 p-0">
                {lane.cards.map((task) => {
                  const moveRights = rightsFor(task);
                  const queue = moveRights.place && task.status === 'open' ? queueOf(task) : [];
                  const found = queue.findIndex(item => item.id === task.id);
                  const position = found < 0 ? undefined : found;
                  const target = drag.view?.allowed === 'place' ? drag.view.target : undefined;
                  return <Card key={task.id} task={task} at={columnOf(task, todo)} projectId={board.projectId} writer={board.writer?.id} writerName={board.writer?.name} flowKey={flowKeyOf(board)} frozen={board.frozen} onNavigate={onNavigate} column={lane.by !== 'column'}
                  stale={taskIsStale(task, now)} choose={batch.chooseFor(task.id)} statusOf={statusOf}
                  onDetails={task.taskId && !task.taskId.startsWith('local:') && api && (api.read || (board.shared && api.edit))
                    ? trigger => setDialog({ task: task.id, trigger }) : undefined}
                  onGiveBack={moveRights.stage && !api?.away && blockedByFlow(task) ? () => {
                    // A flow block can already have the To do stage. Sending it again clears the block.
                    setMoveStatus('');
                    void sendEdit({ change: { taskId: task.taskId, stage: STAGE_TODO } });
                  } : undefined}
                  moveRights={moveRights} onMove={(move, target, trigger) => runMove(task, move, target, trigger)}
                  up={position !== undefined && position > 0 ? () => { void place(task, beforeAt(queue, position - 1)); } : undefined}
                  down={position !== undefined && position < queue.length - 1 ? () => { void place(task, beforeAt(queue, position + 2)); } : undefined}
                  reviewAsk={reviewMove?.task === task.id ? reviewMove.ask : undefined}
                  dragging={drag.view?.id === task.id} dropEdge={target?.before === task.id ? 'before' : target?.after === task.id ? 'after' : undefined}
                  selected={task.id === selected} onSelect={() => setSelected(task.id)} onParent={focusParent} colours={colours}
                  give={moveRights.give && task.status === 'open' && columnOf(task, todo) !== 'blocked' ? board : undefined} review={!board.writer && board.reviewEnabled} />;
                })}
              </ul>}
              {lane.total > lane.cards.length && <button type="button" className="kit-btn kit-btn--ghost kit-btn--sm" onClick={() => setShown({ ...shown, [lane.id]: (shown[lane.id] ?? COLUMN_PAGE) + COLUMN_PAGE })}>
                {t('board-show-more', { count: lane.cards.length, total: lane.total })}
              </button>}
              </div>
            </section>
          );
        })}
      </div>}
      {batch.bar}
      {batch.dialog}
      {activeDialog}
      {drag.view && <div aria-hidden data-board-drag-ghost className="kit-card pointer-events-none fixed z-50 max-w-64 border-line bg-surface-raised p-2 text-sm text-strong shadow-lg"
        style={{ left: drag.view.at.x + 12, top: drag.view.at.y + 12 }} dir="auto">{drag.view.title}</div>}
    </div>
  );
}

const PROJECT_TABS = { tasks: 'projects-tab-tasks', team: 'projects-tab-team', flow: 'flow-row', workspaces: 'projects-tab-workspaces', github: 'projects-tab-github', settings: 'projects-tab-settings' } as const;
type ProjectTab = keyof typeof PROJECT_TABS;

/** t-5393: what an empty board says. A board that is not shared (the project is on one machine, ADR-0039, or it is a machine's own
 *  Review board) is written on that machine, not here: it says whose agents add its tasks and to ask one of them, instead of a hint
 *  that leaves a person nothing to do. The machine is the board's writer, else the one machine its folders are on. */
function emptyLine(board: BoardModel): string {
  if (board.shared) return t('board-view-empty-hint');
  const machines = new Set(board.folders.map((f) => f.machine));
  const machine = board.writer?.name ?? (machines.size === 1 ? [...machines][0] : undefined);
  return machine ? t('board-view-empty-local', { machine: visible(machine) }) : t('board-view-empty-local-any');
}

export function BoardView({ board, machines = board.folders.map(f => ({ id: f.nodeId, name: f.machine })), onClose, returnFocus, onNavigate }: {
  board: BoardModel;
  machines?: readonly { id: string; name: string }[];
  onClose: () => void;
  returnFocus?: HTMLElement | SVGElement;
  onNavigate?: () => void;
}) {
  const content = useRef<HTMLDivElement>(null);
  const navigated = useRef(false);
  const id = useId();
  const notices = useContext(BoardNoticesContext);
  const pickup = useContext(BoardPickupContext);
  const review = useContext(BoardReviewSwitchContext);
  const github = useContext(ProjectGitHubContext);
  const team = useTeamTab(board);
  // t-6003 S3b-3c-3: a machine's own board is shown here only (Board's side lists the hub's copy), so its Flow page is a tab here.
  const flow = useProjectFlow(flowKeyOf(board)).offered;
  const tabs: ProjectTab[] = ['tasks', ...(team ? ['team' as const] : []), ...(flow ? ['flow' as const] : []), 'workspaces'];
  if (!board.writer && github) tabs.push('github');
  // ADR-0125 Amendment C: the owner turns a shared board's Review on or off there, so the tab is there with Review off too.
  if (!board.writer && (review || (board.reviewEnabled && (notices || pickup)))) tabs.push('settings');
  const [selected, setSelected] = useState<ProjectTab>('tasks');
  const active = tabs.includes(selected) ? selected : 'tasks';
  return (
    <Dialog.Root open onOpenChange={(o) => { if (!o) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content aria-describedby={undefined}
          // A dialog opened over the board (Give to an agent) takes Escape; the board never closes under it (dialogStack.ts).
          ref={content} onOpenAutoFocus={(e) => {
            const tab = content.current?.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]');
            if (tab) { e.preventDefault(); tab.focus(); }
          }} onEscapeKeyDown={(e) => { if (belowAnotherDialog(content.current)) e.preventDefault(); }}
          onCloseAutoFocus={(e) => {
            if (navigated.current) {
              e.preventDefault();
            } else if (returnFocus?.isConnected) {
              e.preventDefault();
              returnFocus.focus();
            }
          }}
          onKeyDown={(e) => { if (!e.ctrlKey && !e.metaKey && !e.altKey && e.key.length === 1) e.stopPropagation(); }}
          className="fixed inset-2 z-50 flex flex-col overflow-hidden rounded-l border border-line bg-surface-raised shadow-pop md:inset-x-[3vw] md:inset-y-[4vh]">
          {/* The kit's dialog header: an icon chip, the title, and the icon close used by every other dialog. */}
          <header className="flex flex-none items-center gap-3 border-b border-line px-4 py-3">
            <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="folder" className="size-4" /></span>
            <Dialog.Title dir="auto" className="m-0 min-w-0 flex-1 truncate text-base font-semibold tracking-normal text-ink normal-case">{visible(board.project)}</Dialog.Title>
            {board.writer && <span className="truncate text-xs text-muted" dir="auto">{visible(board.writer.name)}</span>}
            <Dialog.Close className="ide-iconbtn" aria-label={t('diff-close')} title={t('diff-close')}><Icon name="close" /></Dialog.Close>
          </header>
          <div role="tablist" aria-label={t('projects-tabs')} className="flex shrink-0 overflow-x-auto border-b border-line bg-surface-1" onKeyDown={(e) => {
            const at = tabs.indexOf(active);
            let next: ProjectTab | undefined;
            const rtl = getComputedStyle(e.currentTarget).direction === 'rtl';
            switch (e.key) {
              case 'ArrowLeft': next = tabs[(at + (rtl ? 1 : tabs.length - 1)) % tabs.length]; break;
              case 'ArrowRight': next = tabs[(at + (rtl ? tabs.length - 1 : 1)) % tabs.length]; break;
              case 'Home': next = tabs[0]; break;
              case 'End': next = tabs.at(-1); break;
            }
            if (!next) return;
            e.preventDefault();
            e.stopPropagation();
            setSelected(next);
            content.current?.querySelector<HTMLElement>(`[data-project-tab="${next}"]`)?.focus();
          }}>
            {tabs.map(tab => <button key={tab} type="button" role="tab" id={`${id}-${tab}-tab`} data-project-tab={tab} aria-selected={tab === active}
              aria-controls={`${id}-${tab}-panel`} tabIndex={tab === active ? 0 : -1} className="ide-tab min-w-max! shrink-0" onClick={() => setSelected(tab)}>
              {t(PROJECT_TABS[tab])}
            </button>)}
          </div>
          {tabs.map(tab => <div key={tab} role="tabpanel" id={`${id}-${tab}-panel`} aria-labelledby={`${id}-${tab}-tab`} tabIndex={0} hidden={tab !== active}
            className={tab === active ? 'flex min-h-0 flex-1 flex-col overflow-y-auto' : 'hidden'}>
            {/* ADR-0039 Amendment E: a hub board whose saved copy the hub cannot read; only the owner's window asks. */}
            {tab === 'tasks' && <BoardRecovery board={board} />}
            {tab === 'tasks' && <BoardColumns board={board} onNavigate={() => { navigated.current = true; onClose(); onNavigate?.(); }}
              onOpenFlow={flow ? () => setSelected('flow') : undefined} />}
            {tab === 'team' && tab === active && <ProjectTeam board={board} machines={machines} />}
            {tab === 'flow' && tab === active && <div className="mx-auto grid w-full max-w-4xl content-start gap-4 p-4"><FlowPage board={board} /></div>}
            {tab === 'workspaces' && tab === active && <ProjectWorkspaces board={board} machines={machines} />}
            {tab === 'github' && tab === active && <ProjectGitHub projectId={board.projectId} showDrafts folderNodes={board.folders.map((f) => f.nodeId)} onInvestigated={() => {
              setSelected('tasks');
              content.current?.querySelector<HTMLElement>('[data-project-tab="tasks"]')?.focus();
            }} />}
            {tab === 'settings' && tab === active && <div className="mx-auto grid w-full max-w-3xl content-start gap-4 p-4">
              <BoardReviewSwitch projectId={board.projectId} enabled={!!board.reviewEnabled} />
              {board.reviewEnabled && <BoardNotices projectId={board.projectId} />}
              {board.reviewEnabled && <BoardPickup projectId={board.projectId} />}
            </div>}
          </div>)}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
