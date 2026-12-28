import { createContext, useContext, useEffect, useMemo, useState } from 'react';
import { getLanguage, t } from '../i18n';
import { boardKey, type BoardModel, type BoardTaskModel } from '../net/view';
import { Icon } from './Icon';
import { ProjectBoard } from './ProjectBoard';
import { OWNER_MAX, plain, TITLE_MAX, plainProse } from './boardColumns';
import { ProjectMenu, projectRowActions, useProjectRemoval } from './SidebarProjects';
import { runningInProject, useProjectList } from '../net/projectList';
import { BoardView } from '../shell/DeferredBoard';
import type { AgentTileModel } from '../model';

export const ShowAcceptedTasks = createContext(false);

const NOTICE_LIMIT = 50;
const compareId = (a: string, b: string) => (a < b ? -1 : a === b ? 0 : 1);

interface AcceptedTaskNotice {
  board: BoardModel;
  task: BoardTaskModel;
  revision: number;
  decidedAtMs: number;
}

export function acceptedTaskNotices(boards: readonly BoardModel[]): AcceptedTaskNotice[] {
  const notices: AcceptedTaskNotice[] = [];
  for (const board of boards) {
    if (!board.reviewEnabled) continue;
    for (const task of board.tasks) {
      const review = task.review;
      if (task.status === 'done' && review?.state === 'accepted' && review.decidedAtMs !== undefined) {
        notices.push({ board, task, revision: review.revision, decidedAtMs: review.decidedAtMs });
      }
    }
  }
  notices.sort((a, b) => b.decidedAtMs - a.decidedAtMs
    || compareId(a.board.projectId, b.board.projectId) || compareId(a.task.id, b.task.id));
  return notices.slice(0, NOTICE_LIMIT);
}

// t-10620: `menus` (the right sidebar's Projects, given the agents): each row has the project's ⋯ as the left list's rows (Pin, Colour,
// Remove from list), and a removal shows its Undo line over the list.
export function SharedBoards({ boards, menus }: { boards: readonly BoardModel[]; menus?: readonly AgentTileModel[] }) {
  const list = useProjectList();
  const removal = useProjectRemoval(runningInProject(menus ?? []), 'm-0');
  const owner = useContext(ShowAcceptedTasks);
  const notices = useMemo(() => owner ? acceptedTaskNotices(boards) : [], [boards, owner]);
  const [opened, setOpened] = useState<{ key: string; trigger: HTMLButtonElement }>();
  const active = opened && boards.find(board => boardKey(board) === opened.key);
  useEffect(() => { if (opened && !active) setOpened(undefined); }, [opened, active]);
  const open = (board: BoardModel, trigger: HTMLButtonElement) => setOpened({ key: boardKey(board), trigger });
  const dateFormat = notices.length > 0 ? new Intl.DateTimeFormat(getLanguage(), { dateStyle: 'medium', timeStyle: 'short' }) : undefined;

  // A machine's ID is needed only when more than one machine shares its name.
  const machines = active ? [...new Map(boards.flatMap(b => b.folders).map(f => [f.nodeId, { id: f.nodeId, name: f.machine }] as const)).values()] : [];
  const nameCounts = new Map<string, number>();
  for (const board of boards) nameCounts.set(board.project, (nameCounts.get(board.project) ?? 0) + 1);
  return <div className="grid gap-2">
    {dateFormat && <details className="min-w-0 rounded-m border border-edge bg-surface-0">
      <summary className="cursor-pointer px-3 py-2 text-xs font-semibold text-ink">{t('board-recently-accepted')}</summary>
      <ul className="m-0 max-h-64 list-none overflow-auto px-1 pb-1">
        {notices.map(({ board, task, revision, decidedAtMs }) => {
          const date = new Date(decidedAtMs);
          const title = plainProse(task.title, TITLE_MAX) || t('board-task-untitled');
          return <li key={`${task.id}/${revision}`}>
            <button type="button" aria-haspopup="dialog" title={t('board-accepted-open')}
              className="ide-row min-h-11 w-full items-center justify-between gap-2 px-2 py-1.5 text-start"
              onClick={e => open(board, e.currentTarget)}>
              <span className="grid min-w-0 gap-0.5">
                <span dir="auto" className="truncate text-xs font-medium text-ink">{title}</span>
                <span className="flex min-w-0 flex-wrap items-baseline gap-x-2 text-xs text-muted">
                  <span dir="auto" className="truncate">{plain(board.project, OWNER_MAX)}</span>
                  {board.writer && <span dir="auto" className="truncate">{plain(board.writer.name, OWNER_MAX)}</span>}
                  <time dateTime={date.toISOString()}>{dateFormat.format(date)}</time>
                </span>
              </span>
              <Icon name="board" className="size-4 shrink-0 text-muted" />
            </button>
          </li>;
        })}
      </ul>
    </details>}
    {menus && removal.line}
    {boards.map(board => {
      const row = <ProjectBoard key={boardKey(board)} board={board} showIdentity={(nameCounts.get(board.project) ?? 0) > 1} onOpen={trigger => open(board, trigger)} />;
      if (!menus) return row;
      const item = { key: board.projectId, name: board.project, pinned: !!list.get(board.projectId)?.pinned };
      return <div key={boardKey(board)} className="group relative rounded-m bg-surface-0" data-side-project={board.projectId}>
        {row}
        <span className={projectRowActions} data-group-actions><ProjectMenu row={item} onRemove={() => removal.ask(item)} className="ide-iconbtn size-6" /></span>
      </div>;
    })}
    {menus && removal.dialog}
    {active && <BoardView key={boardKey(active)} board={active} machines={machines} onClose={() => setOpened(undefined)} returnFocus={opened?.trigger} />}
  </div>;
}
