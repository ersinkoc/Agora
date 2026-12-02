import * as Dialog from '@radix-ui/react-dialog';
import { useContext, useEffect, useId, useRef, useState } from 'react';
import { t } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { COLUMN_PAGE, HELD_SHOWN, OWNER_MAX, TITLE_MAX, plain, type ColumnId } from './boardColumns';
import { ALL_TASKS, BOARD_GROUPS, BOARD_SORTS, FILTER_MAX, STATUS_COLUMN, lanesOf, type BoardQuery, type Lane } from './boardChores';
import { belowAnotherDialog } from './dialogStack';
import { GiveButton, useCanGive } from './GiveTask';
import { giveTaskOf } from '../net/give';
import { Icon, type IconName } from './Icon';
import { Button, EmptyState, SegmentedControl, StatusPill, Tag, type Tone } from './kit';
import { TaskAnchor } from './TaskAnchor';
import { NoAskBadge } from './NoAskBadge';
import { BoardHandoffs } from './BoardHandoffs';
import { BoardReview } from './BoardReview';
import { BoardPickup, BoardPickupContext, PickupMark } from './BoardPickup';
import { BoardNotices, BoardNoticesContext } from './BoardNotices';
import { ProjectWorkspaces } from './ProjectBoard';
import { ProjectGitHub, ProjectGitHubContext } from './ProjectGitHub';
import { visible } from '../net/hidden';
import { BoardTaskNavigation, canOpenTaskContext, type TaskContextAction } from './boardTaskNavigation';

// Each column's mark and hue (the kit's tones): Backlog is a neutral fact, Doing is working blue, Done is finished green. The word and the
// count say the same, so the colour is never the only sign.
const COLUMN_LOOK: Record<ColumnId, { tone: Tone; icon: IconName }> = { backlog: { tone: 'plain', icon: 'stack' }, doing: { tone: 'working', icon: 'play' }, review: { tone: 'plain', icon: 'files' }, done: { tone: 'finished', icon: 'check' } };

const CONTEXT_ACTIONS = [
  ['conversation', 'chat-log'],
  ['files', 'console-files'],
  ['history', 'console-history'],
] as const satisfies readonly [TaskContextAction, string][];

function OwnerContext({ task, projectId, onNavigate }: { task: BoardTaskModel; projectId: string; onNavigate?: () => void }) {
  const actions = useContext(BoardTaskNavigation);
  const context = task.context;
  if (!context) return null;
  if (context.anchor) return <TaskAnchor context={context} task={task} />;
  const buttons = CONTEXT_ACTIONS.filter(([action]) => actions[action] && canOpenTaskContext(context, action));
  return (
    <div className="grid min-w-0 gap-1 text-xs text-muted">
      <dl className="m-0 grid min-w-0 gap-0.5">
        <dt>{t('board-card-workspace')}</dt>
        <dd dir="auto" className="m-0 font-mono wrap-anywhere">{plain(context.path, 240)}</dd>
        {context.branch && <>
          <dt>{t('board-card-branch')}</dt>
          <dd dir="auto" className="m-0 font-mono wrap-anywhere">{plain(context.branch, 120)}</dd>
        </>}
      </dl>
      {buttons.length > 0 && <div className="flex flex-wrap gap-1">
        {buttons.map(([action, label]) => <Button key={action} variant="ghost" size="sm" className="min-h-11" onClick={() => {
          if (actions[action]?.({ projectId, taskId: task.id, agentId: context.agentId })) onNavigate?.();
        }}>{t(label)}</Button>)}
      </div>}
    </div>
  );
}

// `give`: the board this card is on, when its Backlog cards offer "Give to an agent" (ADR-0095 step 2). `column`: the card says which column
// it is in (the board is grouped by agent, so its lane does not say it).
function Card({ task, projectId, give, review, column, onNavigate }: { task: BoardTaskModel; projectId: string; give?: { projectId: string; project: string }; review?: boolean; column?: boolean; onNavigate?: () => void }) {
  const held = task.held ?? [];
  return (
    <li className="kit-card kit-card--dense min-w-0 gap-1.5" data-task-id={task.id}>
      {column && <span className="w-fit"><Tag>{t(`board-col-${STATUS_COLUMN[task.status] ?? 'backlog'}`)}</Tag></span>}
      {/* Task text is untrusted: plain text only, cut short, never HTML or a link. */}
      <span dir="auto" className={`break-words ${task.status === 'done' ? 'text-muted' : 'font-medium'}`}>{plain(task.title, TITLE_MAX) || t('board-task-untitled')}</span>
      {task.parent && <span dir="auto" className="break-words text-xs text-muted">
        {t('board-card-parent-task', { title: plain(task.parent.title, TITLE_MAX) || t('board-task-untitled') })}
      </span>}
      {task.subtasks && <span className="text-xs text-muted">
        {t('board-card-subtask-progress', { accepted: task.subtasks.accepted, total: task.subtasks.total })}
      </span>}
      {/* ADR-0131: its current (or finished) claim is the one a rule made, not one a person gave. */}
      {task.pickedUp && task.status !== 'open' && <span className="break-words text-xs text-muted">{t('board-card-picked-up')}</span>}
      {task.status !== 'open' && task.owner && <span className="flex min-w-0 flex-wrap items-center gap-1.5 text-xs text-muted">
        <span className="min-w-0 break-words">{t('board-card-owner', { name: plain(task.owner, OWNER_MAX) })}</span>
        {task.status === 'claimed' && task.ownerState && <StatusPill state={task.ownerState} />}
        {task.status === 'claimed' && <NoAskBadge agent={{ skipsPermissions: task.ownerSkips }} />}
      </span>}
      {task.context && <OwnerContext task={task} projectId={projectId} onNavigate={onNavigate} />}
      {task.status === 'claimed' && held.length > 0 && <span className="grid min-w-0 gap-1 text-xs text-muted">
        <span>{t('board-card-holds', { count: held.length })}</span>
        {held.slice(0, HELD_SHOWN).map((path) => <code key={path} dir="ltr" className="truncate font-mono">{plain(path, 80)}</code>)}
        {held.length > HELD_SHOWN && <span>{t('board-card-more-paths', { count: held.length - HELD_SHOWN })}</span>}
      </span>}
      {task.review && task.taskId && <BoardReview key={task.review.revision} projectId={projectId} taskId={task.taskId} review={task.review} />}
      {task.handoffs && <BoardHandoffs deliveries={task.handoffs} />}
      {give && task.status === 'open' && <GiveButton task={giveTaskOf(give, task)} />}
      {review && task.status === 'open' && task.taskId && <PickupMark projectId={projectId} taskId={task.taskId} marked={!!task.pickup} />}
    </li>
  );
}

// A lane's header: a column's mark, word and hue, or an agent's name (the tasks nobody holds yet are "Nobody yet").
function LaneHead({ lane, id }: { lane: Lane; id: string }) {
  const look = lane.by === 'column' ? COLUMN_LOOK[lane.column] : { tone: (lane.agent ? 'working' : 'plain') as Tone, icon: (lane.agent ? 'terminal' : 'stack') as IconName };
  const name = lane.by === 'column' ? t(`board-col-${lane.column}`) : lane.agent || t('board-lane-nobody');
  return (
    <h3 id={id} className={`m-0 flex items-center gap-2 px-1 pt-0.5 text-strong font-semibold normal-case tracking-normal text-ink kit-tone-${look.tone}`}>
      <span aria-hidden className="kit-chip size-6!"><Icon name={look.icon} className="size-3.5" /></span>
      <span className="min-w-0 flex-1 truncate" dir="auto">{name}</span><Tag>{lane.total}</Tag>
    </h3>
  );
}

// ADR-0096 decision 6: filter, sort and group, done here over the board's data (boardChores.ts); nothing is sent and no task changes.
function BoardTools({ query, onChange, shown, total }: { query: BoardQuery; onChange: (q: BoardQuery) => void; shown: number; total: number }) {
  return (
    <div data-board-tools="" className="flex flex-none flex-wrap items-center gap-x-3 gap-y-2 border-b border-line bg-surface-0 px-3 py-2">
      <label className="flex min-w-0 flex-[1_1_14rem] items-center gap-2">
        <Icon name="search" className="size-4 shrink-0 text-muted" />
        <input type="search" value={query.text} maxLength={FILTER_MAX} aria-label={t('board-filter-label')} placeholder={t('board-filter-placeholder')}
          className="min-h-11 min-w-0 flex-1 text-body" onChange={(e) => onChange({ ...query, text: e.target.value })} />
      </label>
      <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-2">
        <SegmentedControl label={t('board-sort-label')} value={query.sort} onChange={(sort) => onChange({ ...query, sort })}
          items={BOARD_SORTS.map((v) => ({ value: v, label: t(`board-sort-${v}`), title: t(`board-sort-${v}`) }))} />
        <SegmentedControl label={t('board-group-label')} value={query.group} onChange={(group) => onChange({ ...query, group })}
          items={BOARD_GROUPS.map((v) => ({ value: v, label: t(`board-group-${v}`), title: t(`board-group-${v}`) }))} />
      </div>
      {query.text.trim() && <span role="status" className="text-caption text-muted">{t('board-filter-count', { count: shown, total })}</span>}
    </div>
  );
}

export function BoardColumns({ board, onNavigate }: { board: BoardModel; onNavigate?: () => void }) {
  const [shown, setShown] = useState<Record<string, number>>({});
  const [query, setQuery] = useState<BoardQuery>(ALL_TASKS);
  // Another project's board starts as the whole board again: its filter, order and grouping are this board's only.
  useEffect(() => { setShown({}); setQuery(ALL_TASKS); }, [board.projectId]);
  const lanes = lanesOf(board.tasks, query, shown, board.reviewEnabled);
  const canGive = useCanGive(board.projectId);
  if (board.tasks.length === 0) return <div className="grid min-h-0 flex-1 place-content-center bg-surface-0 p-3"><EmptyState icon="board" title={t('board-view-empty-title')} line={t('board-view-empty-hint')} /></div>;
  const matching = lanes.reduce((n, l) => n + l.total, 0);
  const columns = query.group === 'column' ? lanes.length : 0;
  // The cards are kit cards on surface-1 over the board's surface-0, so they stand apart in both themes; a lane is a quiet frame with its header.
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <BoardTools query={query} onChange={(q) => { setQuery(q); setShown({}); }} shown={matching} total={board.tasks.length} />
      {matching === 0 ? <div className="grid min-h-0 flex-1 place-content-center bg-surface-0 p-3">
        <EmptyState icon="search" title={t('board-filter-none-title')} line={t('board-filter-none-hint')} action={<Button onClick={() => setQuery({ ...query, text: '' })}>{t('board-filter-clear')}</Button>} />
      </div> : <div className={`grid min-h-0 flex-1 grid-cols-1 content-start gap-3 overflow-auto bg-surface-0 p-3 ${columns === 4 ? 'md:grid-cols-2 xl:grid-cols-4' : columns ? 'md:grid-cols-3' : 'md:grid-cols-[repeat(auto-fill,minmax(16rem,1fr))]'}`}>
        {lanes.map((lane, i) => {
          const headId = lane.by === 'column' ? `board-col-${lane.column}` : `board-lane-${i}`;
          return (
            <section key={lane.id} aria-labelledby={headId} data-column={lane.by === 'column' ? lane.column : undefined} data-lane={lane.by === 'agent' ? lane.agent || '-' : undefined}
              className="grid min-w-0 content-start gap-2 rounded-m border border-line p-2">
              <LaneHead lane={lane} id={headId} />
              {lane.total === 0 ? <p className="m-0 rounded-s border border-dashed border-line px-3 py-4 text-center text-xs text-muted">{lane.by === 'column' ? t(`board-col-${lane.column}-empty`) : ''}</p> : <ul className="m-0 grid list-none gap-2 p-0">
                {lane.cards.map((task) => <Card key={task.id} task={task} projectId={board.projectId} onNavigate={onNavigate} column={lane.by === 'agent'}
                  give={canGive && task.status === 'open' ? board : undefined} review={board.reviewEnabled} />)}
              </ul>}
              {lane.total > lane.cards.length && <button type="button" className="kit-btn kit-btn--ghost kit-btn--sm" onClick={() => setShown({ ...shown, [lane.id]: lane.cards.length + COLUMN_PAGE })}>
                {t('board-show-more', { count: lane.cards.length, total: lane.total })}
              </button>}
            </section>
          );
        })}
      </div>}
    </div>
  );
}

const PROJECT_TABS = { tasks: 'projects-tab-tasks', workspaces: 'projects-tab-workspaces', github: 'projects-tab-github', settings: 'projects-tab-settings' } as const;
type ProjectTab = keyof typeof PROJECT_TABS;

export function BoardView({ board, machines = board.folders.map(f => ({ id: f.nodeId, name: f.machine })), onClose, returnFocus, onNavigate }: {
  board: BoardModel;
  machines?: readonly { id: string; name: string }[];
  onClose: () => void;
  returnFocus?: HTMLElement;
  onNavigate?: () => void;
}) {
  const content = useRef<HTMLDivElement>(null);
  const navigated = useRef(false);
  const id = useId();
  const notices = useContext(BoardNoticesContext);
  const pickup = useContext(BoardPickupContext);
  const tabs: ProjectTab[] = ['tasks', 'workspaces'];
  if (useContext(ProjectGitHubContext)) tabs.push('github');
  if (board.reviewEnabled && (notices || pickup)) tabs.push('settings');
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
            {tab === 'tasks' && <BoardColumns board={board} onNavigate={() => { navigated.current = true; onClose(); onNavigate?.(); }} />}
            {tab === 'workspaces' && tab === active && <ProjectWorkspaces board={board} machines={machines} />}
            {tab === 'github' && tab === active && <ProjectGitHub projectId={board.projectId} showDrafts onInvestigated={() => {
              setSelected('tasks');
              content.current?.querySelector<HTMLElement>('[data-project-tab="tasks"]')?.focus();
            }} />}
            {tab === 'settings' && tab === active && <div className="mx-auto grid w-full max-w-3xl content-start gap-4 p-4">
              <BoardNotices projectId={board.projectId} />
              <BoardPickup projectId={board.projectId} />
            </div>}
          </div>)}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
