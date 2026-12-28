import { ProjectGitHubContext } from '../components/boardContexts';
import { useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { Icon } from '../components/Icon';
import { ProjectGitHub } from '../shell/DeferredBoard';
import { t } from '../i18n';
import { agora } from '../gen/agora.js';
import type { PanelSources } from '../layout/panels';
import type { AgentTileModel } from '../model';
import { visible } from '../net/hidden';
import { visibleText } from '../net/untrustedText';
import { sameProject } from '../terminal/typingGrant';
import type { CommitItem } from '../net/history';
import type { BoardModel } from '../net/view';
import type { campusProjects } from './overview';
import { repositoryDeliveries, type RepositoryDelivery, type RepositoryResult } from './repository';

type Project = ReturnType<typeof campusProjects>[number];
interface Investigation { task: string; number: number; pull: boolean }

export function RepositoryOffice({ projects, project, fleet, live, loadHistory, board, onProject, onReport, onInvestigated, onBoard }: {
  projects: readonly Project[];
  project?: Project;
  fleet: readonly AgentTileModel[];
  live: boolean;
  loadHistory?: PanelSources['loadHistory'];
  board?: BoardModel;
  onInvestigated: (projectId: string, node?: string) => void;
  onBoard: (id: string, trigger: HTMLElement) => void;
  onProject: (id: string) => void;
  onReport: (projectId: string, node?: string, deliveries?: RepositoryDelivery[]) => void;
}) {
  return <section className="office-section office-repository-view">
    <h3><Icon name="branch" />GitHub</h3>
    <div className="office-nav office-project-filter">
      <label>
        <span>{t('office-campus-project')}</span>
        <select value={project?.id ?? ''} onChange={(event) => onProject(event.target.value)}>
          <option value="">{t('office-campus-all-projects')}</option>
          {projects.map(({ id, name }) => <option key={id} value={id}>{visible(name)}</option>)}
        </select>
      </label>
    </div>
    {project && <RepositoryProject key={project.id} project={project} fleet={fleet}
      live={live} loadHistory={loadHistory} board={board} onReport={onReport} onInvestigated={onInvestigated} onBoard={onBoard} />}
  </section>;
}

function RepositoryProject({ project, fleet, live, loadHistory, board, onReport, onInvestigated, onBoard }: {
  project: Project;
  fleet: readonly AgentTileModel[];
  live: boolean;
  loadHistory?: PanelSources['loadHistory'];
  board?: BoardModel;
  onInvestigated: (projectId: string, node?: string) => void;
  onBoard: (id: string, trigger: HTMLElement) => void;
  onReport: (projectId: string, node?: string, deliveries?: RepositoryDelivery[]) => void;
}) {
  const prior = useRef<RepositoryResult | undefined>(undefined);
  const [updates, setUpdates] = useState<RepositoryDelivery[]>([]);
  const confirmed = useRef<Investigation | undefined>(undefined);
  const seen = useRef(new Set<string>());
  const [investigation, setInvestigation] = useState<Investigation>();
  const receipt = useRef<HTMLDivElement>(null);
  useEffect(() => { if (investigation) receipt.current?.focus(); }, [investigation]);
  const report = useCallback((result?: RepositoryResult) => {
    const next = result ? repositoryDeliveries(prior.current, result) : [];
    const scope = result?.summary;
    const sameRepository = scope?.repositoryId?.toString() === prior.current?.summary?.repositoryId?.toString()
      && result?.nodeId === prior.current?.nodeId;
    if (!sameRepository) setUpdates([]);
    prior.current = result;
    if (next.length) setUpdates((old) => [...next, ...old].slice(0, 5));
    const node = result?.online && scope?.projectId && sameProject(scope.projectId, project.id) ? result.nodeId ?? undefined : undefined;
    onReport(project.id, node, next);
  }, [onReport, project.id]);

  const source = useContext(ProjectGitHubContext);
  const command = source?.command;
  const connected = source?.live;
  const device = source?.device;
  const generation = useRef(0);
  useLayoutEffect(() => {
    generation.current++;
    return () => { generation.current++; };
  }, [command, connected, project.id]);
  // Observe the existing tracker read so the building does not poll the hub a second time.
  const tracker = useMemo((): typeof source => command ? {
    live: !!connected,
    device,
    command: async (node, body) => {
      const current = generation.current;
      const reading = !!body.projectGithubGet?.projectId && sameProject(body.projectGithubGet.projectId, project.id) && !body.projectGithubGet.refresh;
      const request = body.projectGithubInvestigate;
      if (request) confirmed.current = undefined;
      try {
        const response = await command(node, body);
        if (connected && current === generation.current) {
          if (reading) report(response.projectGithub ?? undefined);
          const task = response.projectGithubInvestigation?.taskId;
          if (request?.projectId && sameProject(request.projectId, project.id) && task && request.number) {
            confirmed.current = { task, number: request.number, pull: request.kind === agora.v1.GitHubItemKind.GIT_HUB_ITEM_KIND_PULL_REQUEST };
          }
        }
        return response;
      } catch (error) {
        if (reading && connected && current === generation.current) report();
        throw error;
      }
    },
  } : undefined, [command, connected, device, project.id, report]);
  useEffect(() => { if (!connected) report(); }, [connected, report]);

  const receive = () => {
    const delivery = confirmed.current;
    confirmed.current = undefined;
    if (!delivery) return;
    setInvestigation(delivery);
    if (!seen.current.has(delivery.task)) {
      seen.current.add(delivery.task);
      onInvestigated(project.id, prior.current?.nodeId ?? undefined);
    }
  };
  const task = investigation && board?.tasks.find((entry) => entry.taskId === investigation.task ||
    entry.id === `${project.id}/${investigation.task}`);

  return <>
    {investigation && <div ref={receipt} tabIndex={-1} className="office-repository-entry office-investigation">
      <div role="status">
        <small>{t(investigation.pull ? 'github-pull-requests' : 'github-issues')} · #{investigation.number}</small>
        <strong dir="auto">{task ? visibleText(task.title) : t('office-board')}</strong>
        {task && <small>{t(`office-task-${task.status}`)}</small>}
      </div>
      {board && <button type="button" className="kit-btn kit-btn--sm"
        onClick={(event) => onBoard(project.id, event.currentTarget)}>{t('office-open-board')}</button>}
    </div>}
    <div className="office-repository-tracker">
      <ProjectGitHubContext.Provider value={tracker}>
        <ProjectGitHub projectId={project.id} onInvestigated={receive} showDrafts />
      </ProjectGitHubContext.Provider>
    </div>
    {!investigation && board && <button type="button" className="kit-btn kit-btn--sm"
      onClick={(event) => onBoard(project.id, event.currentTarget)}>{t('office-open-board')}</button>}
    {updates.length > 0 && <div className="office-repository-activity">
      <h4>{t('console-activity')}</h4>
      <ul className="office-list">{updates.map((delivery, index) => (
        <li className="office-repository-entry" key={`${delivery.kind}:${delivery.number}:${index}`} dir="auto">
          <small>{t(delivery.kind === 'pull' ? 'github-pull-requests' : 'github-issues')} · #{delivery.number}</small>
          {visible(delivery.title) || t('github-untitled')}
        </li>
      ))}</ul>
    </div>}
    {loadHistory && <LocalHistory project={project} fleet={fleet} live={live} loadHistory={loadHistory} />}
  </>;
}

function LocalHistory({ project, fleet, live, loadHistory }: {
  project: Project;
  fleet: readonly AgentTileModel[];
  live: boolean;
  loadHistory: NonNullable<PanelSources['loadHistory']>;
}) {
  const workspaces = new Map<string, { agent: AgentTileModel; name: string }>();
  for (const agent of fleet) {
    const reference = agent.workspaceRef;
    if (!agent.projectId || !sameProject(agent.projectId, project.id) || agent.git === false || !reference || agent.closed) continue;
    const building = project.buildings.find(({ id }) => reference.node === id);
    if (!building?.online) continue;
    const key = JSON.stringify([reference.node, reference.id]);
    workspaces.set(key, { agent, name: [building.name, agent.workspace, agent.branch].filter(Boolean).join(' · ') });
  }
  const [key, setKey] = useState('');
  const [request, setRequest] = useState(0);
  const [result, setResult] = useState<{ key: string; commits?: CommitItem[] }>();
  const agent = workspaces.get(key)?.agent;
  const agentRef = useRef(agent);
  useEffect(() => { agentRef.current = agent; }, [agent]);
  useEffect(() => {
    const chosen = agentRef.current;
    if (!key || !chosen || !live) return;
    let active = true;
    setResult(undefined);
    void loadHistory(chosen).then((commits) => {
      if (active) setResult({ key, commits: commits.slice(0, 8) });
    }).catch(() => { if (active) setResult({ key }); });
    return () => { active = false; };
  }, [key, live, loadHistory, request, !!agent]);

  if (!workspaces.size) return null;
  const loaded = key === result?.key ? result : undefined;
  return <div className="office-repository-activity">
    <div className="office-section-heading">
      <h4>{t('history-title', { name: visible(project.name) })}</h4>
      {live && agent && <button className="kit-btn kit-btn--sm" type="button" onClick={() => setRequest(request + 1)}>{t('github-check-now')}</button>}
    </div>
    <div className="office-nav office-project-filter">
      <label>
        <span>{t('office-workspace')}</span>
        <select aria-label={t('office-workspace')} disabled={!live} value={agent ? key : ''} onChange={(event) => setKey(event.target.value)}>
          <option value="">{'—'}</option>
          {[...workspaces].map(([id, { name }]) => <option key={id} value={id}>{visible(name)}</option>)}
        </select>
      </label>
    </div>
    {live && agent && (!loaded ? <p role="status" className="office-muted">{t('loading-label')}</p> : !loaded.commits ?
      <p role="status" className="office-muted">{t('history-failed')}</p> : loaded.commits.length === 0 ?
      <p className="office-muted">{t('history-none')}</p> : <ul className="office-list">
        {loaded.commits.map((commit) => <li className="office-repository-entry" key={commit.id} dir="auto">
          <code>{visible(commit.id).slice(0, 8)}</code>{visible(commit.subject) || t('history-no-subject')}
        </li>)}
      </ul>)}
  </div>;
}
