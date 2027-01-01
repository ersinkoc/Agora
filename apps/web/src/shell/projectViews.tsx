// t-10507 (the owner: a project's Flow, Workspaces and Team at the bottom of Board's second area were hard to reach), ADR-0024
// Amendment C (S4, and S7b on the phone, t-11055): a project's sections are tabs under its head, in one row that scrolls sideways
// (DetailTabs), the same in the window and on the phone. A section the project does not have is not there.
import { useContext } from 'react';
import { t } from '../i18n';
import { useTeamTab } from '../components/teamSource';
import { BoardNoticesContext, BoardPickupContext, BoardReviewSwitchContext, ProjectGitHubContext } from '../components/boardContexts';
import { flowKey, useProjectFlow } from '../flows/flowSource';
import type { BoardModel } from '../net/view';
import type { BoardPage } from './projectPage';
import type { IconName } from '../components/Icon';

/** A project's sections other than Overview and Changes, as `projectViewsOf` lists them. */
export type ProjectView = Exclude<BoardPage, 'overview' | 'changes'>;

const VIEW: Record<ProjectView, { key: string }> = {
  columns: { key: 'projects-tab-tasks' },
  team: { key: 'projects-tab-team' },
  flow: { key: 'flow-row' },
  workspaces: { key: 'projects-tab-workspaces' },
  github: { key: 'projects-tab-github' },
  settings: { key: 'projects-tab-settings' },
};

/** The sections this project has here (the old frame's project dialog offers the same ones). */
export function projectViewsOf(board: Pick<BoardModel, 'writer' | 'reviewEnabled'>, has: { team: boolean; flow: boolean; github: boolean; settings: boolean }): ProjectView[] {
  const out: ProjectView[] = ['columns'];
  if (has.team) out.push('team');
  if (has.flow) out.push('flow');
  out.push('workspaces');
  if (!board.writer && has.github) out.push('github');
  if (!board.writer && has.settings) out.push('settings');
  return out;
}

export function useProjectViews(board: BoardModel): ProjectView[] {
  const team = useTeamTab(board);
  const flow = useProjectFlow(flowKey(board)).readable;
  const github = !!useContext(ProjectGitHubContext);
  const review = useContext(BoardReviewSwitchContext);
  const notices = useContext(BoardNoticesContext);
  const pickup = useContext(BoardPickupContext);
  // ADR-0125 Amendment C: the owner turns a shared board's Review on or off there, so the page is there with Review off too.
  const settings = !!review || (!!board.reviewEnabled && (!!notices || !!pickup));
  return projectViewsOf(board, { team: !!team, flow, github, settings });
}

/** A tab's picture before its word. */
export const TAB_ICON: Record<BoardPage, IconName> = { overview: 'grid', columns: 'board', flow: 'flow', team: 'agents', workspaces: 'folder', changes: 'diff', github: 'branch', settings: 'settings' };

/** A tab's word. */
export const projectTabWord = (page: BoardPage): string => (page === 'overview' ? t('projects-tab-overview') : page === 'changes' ? t('ide-tab-changes') : t(VIEW[page].key));

/** The window's project tabs, in the order of ADR-0024 Amendment C: Overview, Tasks, Flow, Team, Workspaces, Changes, GitHub, Settings. A
 *  section the project does not have is not there. */
export function useProjectTabs(board: BoardModel): BoardPage[] {
  const views = useProjectViews(board);
  const has = (v: ProjectView) => views.includes(v);
  return ['overview', 'columns', ...(has('flow') ? ['flow' as const] : []), ...(has('team') ? ['team' as const] : []), 'workspaces', 'changes',
    ...(has('github') ? ['github' as const] : []), ...(has('settings') ? ['settings' as const] : [])];
}
