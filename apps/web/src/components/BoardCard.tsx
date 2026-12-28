// A task's card on the board: its title, its holder's chips, its lines and its buttons, and the same again in its menu.
import { BoardEditContext } from './boardContexts';
import { copyOrSay } from '../net/copyRefused';
import { TaskNumber, taskNumberOf } from './TaskNumber';
import { useContext, useId, useRef, useState, type MouseEvent as ReactMouseEvent } from 'react';
import { t } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { OWNER_MAX, STAGE_TODO, TITLE_MAX, plain, type ColumnId, plainProse } from './boardColumns';
import type { BoardCard } from './boardChores';
import { dropFor, type BoardMove, type BoardMoveRights } from './boardMoves';
import { GiveButton } from './GiveTask';
import { giveAsk, giveTaskOf } from '../net/give';
import { Icon } from './Icon';
import { AgentAvatar, Button, RoleBadge, StatusMark, StatusPill, Tag } from './kit';
import { StateAvatar } from './StateAvatar';
import { useAgentRoles } from './useAgentRole';
import { TaskAnchor, TaskContextButton } from './TaskAnchor';
import { defaultMachineColour, machineColourVar, type MachineColour } from '../net/machineColour';
import { BoardHandoffs } from './BoardHandoffs';
import { BoardReview, type ReviewAsk } from './BoardReview';
import { PickupMark } from './BoardPickup';
import type { ReviewChoose } from './ReviewBatch';
import type { AgentRoleV, TeamRoleName } from '../net/team';
import { visible } from '../net/hidden';
import { visibleText } from '../net/untrustedText';
import { FlowCardStep, GiveBackToFlow, FlowNoteFold, FlowRunLine, StopTaskFlow } from '../flows/FlowBoard';
import { blockedByFlow } from '../flows/flow';
import { priorityKey, waitsForReview } from '../net/boardEdit';
import { openableHolder } from './BoardTaskDetails';
import { BoardTaskNavigation, canOpenTaskContext, type TaskContextAction } from './boardTaskNavigation';
import { contextMenu, mergeHandlers } from '../layout/ContextMenu';
import type { MenuItem } from '../layout/Menu';
import { AgentMenuContext } from './agentMenu';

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

export function MachineDot({ id, colours }: { id: string; colours: ReadonlyMap<string, MachineColour> }) {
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
export const stageOf = (task: BoardTaskModel): 'backlog' | 'todo' => task.fields?.stage === STAGE_TODO ? 'todo' : 'backlog';

/** t-6462: who created a card. On a machine's own board the hub has only that machine's word for it (`TaskFields.created_by`, taken
 *  unverified), so it is said as the machine's claim, and `flow` (a card the flow made there) as the flow, no person. The shared board's
 *  creator is said as before. */
export function createdByText(createdBy: string, machine?: string): string {
  if (machine === undefined) return t('board-task-created-by', { name: visible(createdBy) });
  // `Mesh::FLOW_RELEASER`: the word a machine's flow writes as the creator of the cards it makes.
  if (createdBy === 'flow') return t('board-task-created-by-flow-on-machine', { machine: visible(machine) });
  return t('board-task-created-by-on-machine', { name: visible(createdBy), machine: visible(machine) });
}

export function Card({ task, at, projectId, writer, writerName, flowKey, frozen, give, review, column, onNavigate, selected, onSelect, onParent, colours, onDetails, onGiveBack, moveRights, onMove, up, down, reviewAsk, dragging, dropEdge, stale, choose, statusOf }: {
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
