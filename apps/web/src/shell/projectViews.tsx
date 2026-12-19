// t-10507 (the owner: a project's Flow, Workspaces and Team at the bottom of Board's second area were hard to reach): a project's sections
// are a strip of views under its title, as an agent pane's views are under its name (ADR-0024 Amendment B, S5): the same segmented look
// and the same sliding selection. Tasks, Team, Flow and Workspaces stand in the strip while they fit (Workspaces, then Flow, then Team
// move into More where they do not); GitHub and Board settings are always in More. A section the project does not have is not drawn.
// The window's Board and the phone's Board draw the same strip.
import { useContext, useLayoutEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { Icon, type IconName } from '../components/Icon';
import { Menu } from '../layout/Menu';
import { useSelectionSlide } from '../components/kit/useSelectionSlide';
import { onFontsLoaded } from '../design/fontsLoaded';
import { useTeamTab } from '../components/ProjectTeam';
import { ProjectGitHubContext } from '../components/ProjectGitHub';
import { BoardReviewSwitchContext } from '../components/BoardReviewSwitch';
import { BoardNoticesContext } from '../components/BoardNotices';
import { BoardPickupContext } from '../components/BoardPickup';
import { flowKey, useProjectFlow } from '../flows/flowSource';
import type { BoardModel } from '../net/view';
import type { BoardPage } from './boardProject';

/** The views the phone's frame still draws as a strip; the window's project has tabs (`useProjectTabs`) instead. */
export type ProjectView = Exclude<BoardPage, 'overview' | 'changes'>;

const VIEW: Record<ProjectView, { key: string; icon: IconName }> = {
  columns: { key: 'projects-tab-tasks', icon: 'board' },
  team: { key: 'projects-tab-team', icon: 'agents' },
  flow: { key: 'flow-row', icon: 'flow' },
  workspaces: { key: 'projects-tab-workspaces', icon: 'files' },
  github: { key: 'projects-tab-github', icon: 'branch' },
  settings: { key: 'projects-tab-settings', icon: 'settings' },
};
/** Always in More: what a person opens now and then. */
const IN_MORE: readonly ProjectView[] = ['github', 'settings'];

/** The sections this project has here, in the strip's order (the old frame's project dialog offers the same ones). */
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
  const flow = useProjectFlow(flowKey(board)).offered;
  const github = !!useContext(ProjectGitHubContext);
  const review = useContext(BoardReviewSwitchContext);
  const notices = useContext(BoardNoticesContext);
  const pickup = useContext(BoardPickupContext);
  // ADR-0125 Amendment C: the owner turns a shared board's Review on or off there, so the page is there with Review off too.
  const settings = !!review || (!!board.reviewEnabled && (!!notices || !!pickup));
  return projectViewsOf(board, { team: !!team, flow, github, settings });
}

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

/** How many of the strip's own views fit in `room` px, given each one's width, More's width, and whether More is drawn anyway. The
 *  first view (Tasks) always stays. */
export function viewsThatFit(widths: readonly number[], more: number, room: number, moreAnyway: boolean, gap = 2): number {
  let n = widths.length;
  const used = (k: number) => widths.slice(0, k).reduce((a, w) => a + w + gap, 0) + (k < widths.length || moreAnyway ? more + gap : 0);
  while (n > 1 && used(n) > room) n--;
  return n;
}

export function ProjectViews({ board, view, onPick }: { board: BoardModel; view: ProjectView; onPick: (view: ProjectView) => void }) {
  const views = useProjectViews(board);
  const own = views.filter((v) => !IN_MORE.includes(v));
  const extra = views.filter((v) => IN_MORE.includes(v));
  const box = useRef<HTMLDivElement>(null);
  const track = useRef<HTMLSpanElement>(null);
  const [fit, setFit] = useState(own.length);
  const ids = views.join(' ');
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const measure = () => {
      const probe = el.querySelector<HTMLElement>('[data-project-views-measure]');
      // Not laid out (hidden, or no layout at all): keep what it has.
      if (!probe || !el.clientWidth) return;
      const widths = [...probe.querySelectorAll<HTMLElement>('[data-measure-view]')].map((b) => b.getBoundingClientRect().width);
      // More as it would be drawn: its plain word while the chosen view stands in the strip, else that view's icon and word (measured
      // bold, the widest), so choosing a view never moves it into More.
      const [plain, on] = [...probe.querySelectorAll<HTMLElement>('[data-measure-more]')].map((b) => b.getBoundingClientRect().width);
      const room = el.clientWidth - 6; // the track's own padding and border (2 + 1 px each side)
      const n = viewsThatFit(widths, plain ?? 0, room, extra.length > 0);
      const at = own.indexOf(view);
      setFit((at >= 0 && at < n) || on === undefined ? n : viewsThatFit(widths, Math.max(plain ?? 0, on), room, extra.length > 0));
    };
    measure();
    const seen = typeof ResizeObserver === 'undefined' ? undefined : new ResizeObserver(measure);
    seen?.observe(el);
    const stop = onFontsLoaded(measure);
    return () => { seen?.disconnect(); stop(); };
  }, [ids, view]); // eslint-disable-line react-hooks/exhaustive-deps -- the views and the chosen one decide the widths
  const shown = own.slice(0, fit);
  const rest = [...own.slice(fit), ...extra];
  const inMore = rest.includes(view);
  useSelectionSlide(track, '[data-view-on]', view, 'project-views__ghost');
  const word = (v: ProjectView) => t(VIEW[v].key);
  return <div ref={box} className="project-views" data-project-views="">
    <span ref={track} role="group" aria-label={t('projects-tabs')} className="project-views__track">
      {shown.map((v) => <button key={v} type="button" className="project-views__btn" data-project-view={v} aria-pressed={view === v} data-view-on={view === v ? '' : undefined}
        onClick={() => onPick(v)}><Icon name={VIEW[v].icon} className="size-3.5 flex-none" /><span>{word(v)}</span></button>)}
      {rest.length > 0 && <span className="project-views__more" data-project-views-more="" data-view-on={inMore ? '' : undefined}>
        <Menu label={inMore ? t('projects-tab-more-on', { name: word(view) }) : t('projects-tab-more')} align="start" className={`project-views__btn${inMore ? ' project-views__btn--on' : ''}`}
          items={rest.map((v) => ({ label: word(v), icon: VIEW[v].icon, checked: view === v, run: () => onPick(v) }))}>
          {inMore ? <><Icon name={VIEW[view].icon} className="size-3.5 flex-none" /><span>{word(view)}</span></> : <span>{t('projects-tab-more')}</span>}
          <Icon name="chevronDown" className="size-3 flex-none" />
        </Menu>
      </span>}
    </span>
    {/* The widths the strip measures: every own view and More, drawn alike, out of sight and out of reach. */}
    <span aria-hidden="true" className="project-views__measure" data-project-views-measure="">
      {own.map((v) => <span key={v} className="project-views__btn" data-measure-view=""><Icon name={VIEW[v].icon} className="size-3.5 flex-none" /><span>{word(v)}</span></span>)}
      <span className="project-views__btn" data-measure-more=""><span>{t('projects-tab-more')}</span><Icon name="chevronDown" className="size-3 flex-none" /></span>
      {view !== 'columns' && <span className="project-views__btn" data-measure-more=""><Icon name={VIEW[view].icon} className="size-3.5 flex-none" /><span>{word(view)}</span><Icon name="chevronDown" className="size-3 flex-none" /></span>}
    </span>
  </div>;
}
