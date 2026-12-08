// The Board place's project rows (t-4304, UI round 3, the frame's notes-199 "Board"): under the projects, the shown project's Team and
// Workspaces, which the old frame kept as tabs of the project dialog. A row opens its page in the main area in place of the columns; a
// click on the project's own row goes back to the columns. Which page is open is kept for this visit only, per project.
import { useContext, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import { Icon } from '../components/Icon';
import { ListRow } from '../components/kit';
import { ProjectTeam, TeamContext, useTeamTab } from '../components/ProjectTeam';
import { ProjectWorkspaces } from '../components/ProjectBoard';
import { leaderOf, teamBoard, teamKey, teamRows } from '../net/team';
import type { BoardModel } from '../net/view';
import { visible } from '../net/hidden';

export type BoardPage = 'columns' | 'team' | 'workspaces';

let open: { project: string; page: BoardPage } | undefined;
const listeners = new Set<() => void>();
const subscribe = (cb: () => void) => { listeners.add(cb); return () => listeners.delete(cb); };

/** Opens a page of the project in the main area ('columns' goes back to its columns). */
export function openBoardPage(project: string, page: BoardPage): void {
  open = page === 'columns' ? undefined : { project, page };
  for (const l of listeners) l();
}
/** The page the main area shows for this project. */
export function useBoardPage(project: string | undefined): BoardPage {
  return useSyncExternalStore(subscribe, () => (project !== undefined && open?.project === project ? open.page : 'columns'), () => 'columns');
}

/** The Team row's line: who leads and how many hold a role, or that no one does yet. */
function useTeamLine(board: BoardModel): string {
  const source = useContext(TeamContext);
  const target = teamBoard(board) ?? { projectId: board.projectId };
  const team = source?.teams?.get(teamKey(target.projectId, target.writer?.id));
  if (!team || team.members.length === 0) return t('shell-board-team-none');
  const leader = leaderOf(team);
  const row = leader && teamRows({ ...team, members: [leader] }, source?.agents ?? [], source?.online ?? new Set())[0];
  const name = row?.agent?.name ?? leader?.identity.agent;
  return name ? t('shell-board-team-line', { agent: visible(name), count: team.members.length }) : t('shell-board-team-roles', { count: team.members.length });
}

function Two({ name, line }: { name: string; line: string }) {
  return <span className="grid min-w-0"><span className="truncate">{name}</span><span className="truncate text-caption text-muted">{line}</span></span>;
}

/** The second area's Project group for the shown board: Team where the project dialog offered it, and Workspaces. */
export function BoardProjectRows({ board, group }: { board: BoardModel; group: (label: string) => React.ReactNode }) {
  const team = useTeamTab(board);
  const page = useBoardPage(board.projectId);
  const teamLine = useTeamLine(board);
  const machines = new Set(board.folders.map((f) => f.nodeId)).size;
  return <>
    {group(t('shell-board-project'))}
    <div className="shell-list" data-board-project-rows="">
      {team && <ListRow current={page === 'team'} onClick={() => openBoardPage(board.projectId, 'team')} leading={<Icon name="agents" className="size-4 text-muted" />}
        label={<Two name={t('projects-tab-team')} line={teamLine} />} />}
      <ListRow current={page === 'workspaces'} onClick={() => openBoardPage(board.projectId, 'workspaces')} leading={<Icon name="files" className="size-4 text-muted" />}
        label={<Two name={t('projects-tab-workspaces')} line={t('shell-board-workspaces-line', { count: board.folders.length, machines })} />} />
    </div>
  </>;
}

/** The main area's Team or Workspaces page for the shown board, under its name. */
export function BoardProjectPage({ board, page, machines }: { board: BoardModel; page: 'team' | 'workspaces'; machines: readonly { id: string; name: string }[] }) {
  return page === 'team' ? <ProjectTeam board={board} machines={machines} /> : <ProjectWorkspaces board={board} machines={machines} />;
}
