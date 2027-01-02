// A project's Overview tab (ADR-0024 Amendment C, S4): what needs the person in this project first (Needs you and Review), then who is
// working in it, how its tasks stand, what changed and what it used. Every part reads what the window already knows; each one opens
// the tab or place that has the rest. Pure reading: nothing here changes state.
import { ProjectPauses } from '../components/PauseAgents';
import { QuietNote, StateAvatar } from '../components/StateAvatar';
import { shownState } from '../components/StateBadge';
import { useMemo } from 'react';
import { t } from '../i18n';
import { Icon } from '../components/Icon';
import { Card, KeyValue, ListRow, StatTile, stateTone } from '../components/kit';
import { shortCount } from '../components/sessionChoice';
import { needsAttention } from '../model';
import { visible } from '../net/hidden';
import { sameProject } from '../terminal/typingGrant';
import { usageView } from '../net/usageView';
import { changesForProject } from './BoardPlace';
import { projectsOf } from './places/usage/plans';
import type { PanelState } from '../layout/panels';
import type { BoardModel } from '../net/view';
import type { BoardPage } from './projectPage';

/** The agents of a project: the ones whose folder is in it, and not yet closed (`ended`: the closed ones too, for what they used). */
export const agentsOfProject = (fleet: PanelState['fleet'], projectId: string, ended = false) =>
  fleet.filter((a) => a.projectId !== undefined && sameProject(a.projectId, projectId) && (ended || !a.closed));

/** What waits for the person in a project: the agents that wait in their terminals and the requests of its agents. */
export function projectNeeds(state: Pick<PanelState, 'fleet' | 'approvals'>, projectId: string): number {
  const own = agentsOfProject(state.fleet, projectId);
  const waiting = needsAttention([...own]);
  const ids = new Set(own.map((a) => a.id));
  return waiting.length + state.approvals.filter((x) => ids.has(x.agentId) && !waiting.some((a) => a.id === x.agentId)).length;
}

export const reviewOf = (board: Pick<BoardModel, 'tasks'>) => board.tasks.filter((x) => x.status === 'review' && !x.review?.reviews).length;

export function ProjectOverview({ board, state, onNeeds, onOpen }: {
  board: BoardModel; state: Pick<PanelState, 'fleet' | 'approvals' | 'changed' | 'now'>; onNeeds: () => void; onOpen: (page: BoardPage) => void;
}) {
  const own = useMemo(() => agentsOfProject(state.fleet, board.projectId), [state.fleet, board.projectId]);
  const needs = projectNeeds(state, board.projectId);
  const review = reviewOf(board);
  const count = (status: string) => board.tasks.filter((x) => x.status === status).length;
  const changed = changesForProject(state.changed, board.projectId);
  const files = changed.reduce((n, a) => n + (a.filesChanged ?? 0), 0);
  const tokens = useMemo(() => projectsOf(usageView(agentsOfProject(state.fleet, board.projectId, true), state.now)).reduce((n, p) => n + p.tokens, 0), [state.fleet, board.projectId, state.now]);
  return <div className="mt-3 grid gap-4" data-project-overview="">
    <div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,7.5rem),1fr))] gap-3 sm:max-w-md">
      <StatTile value={needs} label={t('attention-title')} tone="needs" onPress={onNeeds} />
      <StatTile value={review} label={t('board-col-review')} onPress={() => onOpen('columns')} />
    </div>
    <div className="grid gap-4 md:grid-cols-2">
      <Card label={t('shell-place-agents')}>
        <h3 className="m-0 mb-2 text-sm font-semibold">{t('shell-place-agents')}</h3>
        {own.length === 0 ? <p className="m-0 text-sm text-muted">{t('project-overview-agents-empty')}</p>
          // The 0.3.89 polish pass (the maintainer's yes, 2026-12-20): the state's word sits in the sub line, coloured, and its shape at the
          // end, so a half-width card keeps the agent's whole name ("claude · amber", not "claude · …") in every language.
          // One whose machine is offline says that (t-19180), never its last state as if it were now.
          : <div className="shell-list">{own.slice(0, 6).map((a) => <ListRow key={a.id} leading={<StateAvatar agent={a} />}
            label={visible(a.name)} sub={<>{a.machine && <>{a.machine} · </>}<span className={`kit-word kit-tone-${stateTone(shownState(a).state)}`} data-project-agent-state="">{shownState(a).word ?? t(`state-${a.state}`)}</span></>}
            meta={<QuietNote agent={a} />} />)}</div>}
        {/* ADR-0210: pausing its agents before a machine is restarted, and the pauses that are open. */}
        <div className="mt-2 empty:hidden"><ProjectPauses project={board.projectId} name={board.project} agents={state.fleet} now={state.now} /></div>
      </Card>
      <Card label={t('projects-tab-tasks')}>
        <h3 className="m-0 mb-2 text-sm font-semibold">{t('projects-tab-tasks')}</h3>
        <KeyValue items={[
          { label: t('board-col-backlog'), value: count('open') },
          { label: t('board-col-doing'), value: count('claimed') },
          { label: t('board-col-review'), value: review },
          { label: t('board-col-done'), value: count('done') },
        ]} />
        <button type="button" className="ide-chip mt-2 w-fit text-ink" onClick={() => onOpen('columns')}>{t('projects-tab-tasks')}<Icon name="chevron" className="size-3 rtl:rotate-180" /></button>
      </Card>
      <Card label={t('ide-tab-changes')}>
        <h3 className="m-0 mb-2 text-sm font-semibold">{t('ide-tab-changes')}</h3>
        {changed.length === 0 ? <p className="m-0 text-sm text-muted">{t('empty-changes-title')}</p>
          : <p className="m-0 text-sm">{[t('ide-status-agents', { count: changed.length }), ...(files > 0 ? [t('shell-changes-files', { count: files })] : [])].join(' · ')}</p>}
        <button type="button" className="ide-chip mt-2 w-fit text-ink" onClick={() => onOpen('changes')}>{t('ide-tab-changes')}<Icon name="chevron" className="size-3 rtl:rotate-180" /></button>
      </Card>
      <Card label={t('project-overview-tokens')}>
        <h3 className="m-0 mb-2 text-sm font-semibold">{t('project-overview-tokens')}</h3>
        <p className="m-0 text-sm">{tokens > 0 ? t('project-overview-tokens-count', { tokens: shortCount(tokens) }) : t('shell-usage-tokens-none')}</p>
      </Card>
    </div>
  </div>;
}
