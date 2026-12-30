// The Agents place: the head of its list, the calm card while the link is down, the panes, and its trail in the top bar.
import { getLanguage, t } from '../i18n';
import { Icon } from '../components/Icon';
import { useGroupBy } from '../net/fleetPrefs';
import type { PanelState } from '../layout/panels';
import { LoadingList, LoadingPane, waitingForFleet } from './LoadingShape';
import type { Crumb, Place, PlaceProps } from './place';
import { visible } from '../net/hidden';
import { sameProject } from '../terminal/typingGrant';
import { useProjectAdding } from '../components/SidebarProjects';
import { SideHead } from './sideHead';

const running = (s: PanelState) => s.fleet.filter((a) => !a.closed).length;

// Agents: one list, four groupings (the same preference Home's tiles follow); its head (filter, project, tabs) is the list's own.
// t-4151 (notes-199.md, Agents offline): while the link is down, one calm card over the list says the agents keep running on their
// machines and how old the view is; the list and the panes are dimmed (shell.css), the top bar keeps the word Offline.
// t-5390: with Home's banner, the one place that offers Retry while the link is down (the top bar only names the state).
function OfflineCard({ since, onRetry }: { since?: number; onRetry?: () => void }) {
  const time = since === undefined ? undefined : new Intl.DateTimeFormat(getLanguage(), { timeStyle: 'short' }).format(since);
  return <div role="status" className="shell-offline" data-offline-card>
    <Icon name="clock" className="size-4 flex-none text-muted" /><span className="min-w-0 flex-1">{t('shell-offline-card', { time: time ?? '—' })}</span>
    {onRetry && <button type="button" className="kit-btn kit-btn--sm flex-none" onClick={onRetry}>{t('link-retry')}</button>}
  </div>;
}

function AgentsSecond({ host, actions, state }: PlaceProps) {
  const by = useGroupBy();
  const canAdd = !!useProjectAdding() && !!host.addProject;
  return <>
    <SideHead labelKey="shell-place-agents">
      {actions.start && <button type="button" className="kit-btn kit-btn--primary kit-btn--sm" title={t('action-start-agent')} onClick={() => actions.start?.()}><Icon name="plus" className="size-3.5" /><span data-label>{t('action-start-agent')}</span></button>}
      {canAdd && <button type="button" className="kit-btn kit-btn--sm" title={t('project-add')} aria-label={t('project-add')} data-project-add-open="side" onClick={() => host.addProject?.()}><Icon name="folderPlus" className="size-3.5" /><span data-label>{t('project-add')}</span></button>}
    </SideHead>
    {state.link === 'offline' && <OfflineCard since={host.offlineSince} {...(actions.retry ? { onRetry: actions.retry } : {})} />}
    <div className="shell-fill">{waitingForFleet(state) ? <LoadingList /> : host.agentList(by)}</div>
  </>;
}
// t-4149: while the window waits for the hub and knows nothing yet, the list and the pane show their shape in grey (after 300 ms).
const AgentsMain = ({ state, host }: PlaceProps) => <>{waitingForFleet(state) ? <LoadingPane /> : host.workspace()}</>;

/** Agents' breadcrumb (t-3845): the project, then the agent in the focused pane. The project is the agent's, or the list's filter when no
 *  agent is shown; it narrows the list to its agents. */
export function agentsTrail({ state, nav, host }: PlaceProps): Crumb[] {
  const agent = nav.item !== undefined ? state.fleet.find((a) => a.id === nav.item) : undefined;
  const projectId = agent ? agent.projectId : host.project?.id || undefined;
  const out: Crumb[] = [];
  if (projectId) {
    const name = (agent?.projectId && sameProject(agent.projectId, projectId) && agent.project)
      || state.fleet.find((a) => a.projectId !== undefined && sameProject(a.projectId, projectId) && a.project)?.project
      || projectId;
    const choose = host.project?.choose;
    out.push({ label: visible(name), ...(choose ? { go: () => choose(projectId) } : {}) });
  }
  if (agent) out.push({ label: agent.name });
  return out;
}

export const agentsPlace: Place = { id: 'agents', icon: 'agents', labelKey: 'shell-place-agents', count: running, trail: agentsTrail, leave: ({ host }) => host.project?.choose(''), Second: AgentsSecond, Main: AgentsMain };
