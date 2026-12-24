import { createContext, useContext, useEffect, useRef, useState } from 'react';
import { agora } from '../gen/agora.js';
import { getLanguage, t } from '../i18n';
import type { Device } from '../net/approval';
import { CommandError, type CommandBody } from '../net/live';
import { num } from '../net/view';
import { visible } from '../net/hidden';
import { plain } from './boardColumns';
import { Button, EmptyState, Tag } from './kit';
import { ProjectGitHubDrafts, type DraftTarget } from './ProjectGitHubDrafts';
import { GitHubConnect } from './GitHubConnect';
import { ConfirmDialog } from './kit';
import { connectMachines } from '../net/githubConnect';
import type { MachineModel } from '../net/view';

export const ProjectGitHubContext = createContext<{
  command: (node: string, body: CommandBody) => Promise<agora.v1.CommandOk.$Properties>;
  live: boolean;
  device?: Device;
  /** ADR-0172 (t-6009): the window's machines, for the binding's machine name and the owner's connect. */
  machines?: readonly MachineModel[];
  /** The window may offer the connect (the owner's; the hub still checks it is the owner of the whole hub). */
  owner?: boolean;
} | undefined>(undefined);

const State = agora.v1.GitHubPollState;
const Check = agora.v1.GitHubChecks;
const Kind = agora.v1.GitHubItemKind;
const CHECK_LABEL = {
  [Check.GIT_HUB_CHECKS_PASSING]: 'github-checks-passing',
  [Check.GIT_HUB_CHECKS_PENDING]: 'github-checks-pending',
  [Check.GIT_HUB_CHECKS_FAILING]: 'github-checks-failing',
};

// Repo and item URLs are constructed from validated identifiers. External titles are just text.
// A line whose commands are in backticks (the locale's): each command is shown as code, the rest as text.
function CommandLine({ text }: { text: string }) {
  return <>{text.split(/(`[^`\n]+`)/).map((part, i) => part.length > 2 && part.startsWith('`') && part.endsWith('`')
    ? <code key={i} className="rounded-xs bg-surface-2 px-1 py-px font-mono text-[0.92em]">{part.slice(1, -1)}</code>
    : part)}</>;
}

function repositoryUrl(name: string | null | undefined): string | undefined {
  const parts = name?.split('/');
  return parts?.length === 2 && parts.every(p => /^[A-Za-z0-9._-]+$/.test(p) && p !== '.' && p !== '..')
    ? `https://github.com/${parts.join('/')}` : undefined;
}

const Action = agora.v1.GitHubItemDeliveryAction;
const DELIVERY_LABEL = {
  [Action.GIT_HUB_ITEM_DELIVERY_ACTION_OPENED]: 'github-delivery-opened',
  [Action.GIT_HUB_ITEM_DELIVERY_ACTION_EDITED]: 'github-delivery-edited',
  [Action.GIT_HUB_ITEM_DELIVERY_ACTION_REOPENED]: 'github-delivery-reopened',
  [Action.GIT_HUB_ITEM_DELIVERY_ACTION_CLOSED]: 'github-delivery-closed',
  [Action.GIT_HUB_ITEM_DELIVERY_ACTION_MERGED]: 'github-delivery-merged',
  [Action.GIT_HUB_ITEM_DELIVERY_ACTION_SYNCHRONIZED]: 'github-delivery-synchronized',
  [Action.GIT_HUB_ITEM_DELIVERY_ACTION_READY_FOR_REVIEW]: 'github-delivery-ready',
  [Action.GIT_HUB_ITEM_DELIVERY_ACTION_CONVERTED_TO_DRAFT]: 'github-delivery-draft',
};

function Deliveries({ repository, facts }: {
  repository: string;
  facts: readonly agora.v1.GitHubDeliveryFact.$Properties[];
}) {
  const format = new Intl.DateTimeFormat(getLanguage(), { dateStyle: 'medium', timeStyle: 'short' });
  const rows = new Map<string, { heading: string; href?: string; object?: string; actor: string; time: string }>();
  for (const fact of facts) {
    const actor = visible(fact.actorLogin ?? '');
    const at = num(fact.receivedAtMs);
    const time = at > 0 && at < 8.64e15 ? format.format(at) : '';
    if (fact.push?.fullRef && fact.push.objectId && /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/.test(fact.push.objectId)) {
      const { fullRef, objectId } = fact.push;
      rows.set(JSON.stringify([at, actor, fullRef, objectId]), {
        heading: visible(fullRef), object: objectId, actor, time,
      });
    } else if (fact.item?.number && fact.item.action) {
      const pull = fact.item.kind === Kind.GIT_HUB_ITEM_KIND_PULL_REQUEST;
      if (!pull && fact.item.kind !== Kind.GIT_HUB_ITEM_KIND_ISSUE) continue;
      const label = DELIVERY_LABEL[fact.item.action as keyof typeof DELIVERY_LABEL];
      if (!label) continue;
      const id = fact.item.number;
      rows.set(JSON.stringify([at, actor, fact.item.kind, id, label]), {
        heading: t(pull ? 'github-delivery-pr' : 'github-delivery-issue', { id, state: t(label) }),
        href: `${repository}/${pull ? 'pull' : 'issues'}/${id}`, actor, time,
      });
    }
  }
  if (!rows.size) return null;
  return <section className="kit-card min-w-0 content-start gap-2">
    <h3 className="m-0 text-sm font-semibold normal-case tracking-normal">{t('github-delivery-history')}</h3>
    <ul className="m-0 grid list-none gap-2 p-0">
      {[...rows].map(([key, { heading, href, object, actor, time }]) => <li key={key} className="grid min-w-0 gap-1 border-t border-line pt-2">
        {href ? <a className="w-fit text-sm font-medium text-accent" href={href} target="_blank" rel="noreferrer noopener">{heading}</a>
          : <p className="m-0 flex min-w-0 flex-wrap items-baseline gap-2 text-sm"><span>{t('github-delivery-push')}</span>
            <code className="break-all text-xs" dir="ltr">{heading}</code></p>}
        {object && <code className="break-all text-xs text-muted" dir="ltr">{object}</code>}
        {(actor || time) && <p className="m-0 flex flex-wrap gap-x-2 text-xs text-muted"><span dir="auto">{actor}</span><span>{time}</span></p>}
      </li>)}
    </ul>
  </section>;
}

function Items({ repository, pull, items, partial, busy, onInvestigate, onDraft }: {
  repository: string;
  pull: boolean;
  items: readonly agora.v1.GitHubItem.$Properties[];
  partial: boolean;
  busy: boolean;
  onInvestigate?: (number: number, pull: boolean) => void;
  onDraft?: (target: DraftTarget) => void;
}) {
  return <section className="kit-card min-w-0 content-start gap-2">
    <h3 className="m-0 flex items-center justify-between gap-2 text-sm font-semibold normal-case tracking-normal">
      {t(pull ? 'github-pull-requests' : 'github-issues')}
      <Tag>{partial ? t('github-count-partial', { count: items.length }) : items.length}</Tag>
    </h3>
    {items.length === 0 ? <p className="m-0 text-xs text-muted">{t(pull ? 'github-no-pulls' : 'github-no-issues')}</p> :
      <ul className="m-0 grid list-none gap-1 p-0">
        {items.map(item => {
          const number = item.number ?? 0;
          if (!Number.isInteger(number) || number <= 0) return null;
          const check = CHECK_LABEL[item.checks as keyof typeof CHECK_LABEL];
          return <li key={number} className="min-w-0 border-t border-line pt-1.5">
            <a className="ide-row items-start px-2 py-1.5 text-sm" href={`${repository}/${pull ? 'pull' : 'issues'}/${number}`}
              target="_blank" rel="noreferrer noopener">
              <span dir="ltr" className="shrink-0 font-mono text-xs leading-5 text-muted">#{number}</span>
              <span dir="auto" className="min-w-0 flex-1 break-words">{plain(item.title ?? '', 240) || t('github-untitled')}</span>
            </a>
            {(item.draft || check || onInvestigate || onDraft) && <div className="flex flex-wrap items-center gap-1 px-2 pb-1">
              {item.draft && <Tag>{t('github-draft')}</Tag>}
              {check && <Tag>{t(check)}</Tag>}
              {onInvestigate && <button type="button" className="kit-btn kit-btn--ghost kit-btn--sm ms-auto" disabled={busy}
                aria-label={t('github-investigate-number', { id: number })} onClick={() => onInvestigate(number, pull)}>{t('github-investigate')}</button>}
              {onDraft && <button type="button" className="kit-btn kit-btn--ghost kit-btn--sm"
                aria-label={t('github-draft-action-number', { id: number })}
                onClick={event => onDraft({ number, pull, trigger: event.currentTarget })}>{t('github-draft-action')}</button>}
            </div>}
          </li>;
        })}
      </ul>}
  </section>;
}

export function ProjectGitHub({ projectId, onInvestigated, showDrafts, folderNodes = [] }: {
  projectId: string; onInvestigated?: () => void; showDrafts?: boolean;
  /** ADR-0172 (t-6009): the machines the project's folders are on, asked for a connect plan on the empty tab. */
  folderNodes?: readonly string[];
}) {
  const source = useContext(ProjectGitHubContext);
  const command = source?.command;
  const live = source?.live;
  const [result, setResult] = useState<agora.v1.ProjectGitHubResult.$Properties>();
  const [readState, setReadState] = useState<'idle' | 'failed' | 'retrying'>('idle');
  const [offered, setOffered] = useState(false);
  const [refresh, setRefresh] = useState<'idle' | 'pending' | 'queued' | 'failed'>('idle');
  const refreshBusy = useRef(false);
  const generation = useRef(0);
  const boardBusy = useRef(false);
  const disconnectBusy = useRef(false);
  const [adding, setAdding] = useState(false);
  const [investigationFailed, setInvestigationFailed] = useState(false);
  const [draftSelection, setDraftSelection] = useState<{ scope: string; target: DraftTarget }>();
  const [reread, setReread] = useState(0);
  // t-6435 (ADR-0172 decision 3): the owner's Disconnect of a read-only binding, asked first; `failed` when the machine refused it.
  const [disconnect, setDisconnect] = useState<'asking' | 'busy' | 'failed'>();
  // F461: another project's page never shows under this one; a dropped link keeps the last page (agora-86's review).
  const shownFor = useRef(projectId);
  useEffect(() => {
    const token = ++generation.current;
    if (shownFor.current !== projectId) {
      shownFor.current = projectId;
      setResult(undefined);
      setReadState('idle');
      setInvestigationFailed(false);
      setDisconnect(undefined);
    }
    if (!command || !live) return;
    let next: ReturnType<typeof setTimeout> | undefined;
    const read = async () => {
      try {
        const page = (await command('', { projectGithubGet: { projectId } })).projectGithub;
        if (generation.current !== token) return;
        if (!page) throw new Error();
        setResult(page);
        setReadState('idle');
        next = setTimeout(read, 15_000);
      } catch (error) {
        if (generation.current !== token) return;
        setResult(undefined);
        setReadState('failed');
        if (!(error instanceof CommandError) || error.code === 'node.offline' || error.code === 'node.timeout') {
          next = setTimeout(read, 15_000);
        }
      }
    };
    void read();
    return () => { generation.current++; clearTimeout(next); refreshBusy.current = false; boardBusy.current = false; disconnectBusy.current = false; setAdding(false); setRefresh('idle'); setDisconnect(d => d === 'busy' ? undefined : d); };
  }, [command, live, projectId, reread]);
  const disconnectOpener = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const summary = result?.summary;
  const checkedAt = num(summary?.checkedAtMs);
  const checkVersion = useRef(0);
  useEffect(() => {
    checkVersion.current++;
    setRefresh(state => state === 'queued' ? 'idle' : state);
  }, [checkedAt, summary?.state]);
  const request = async () => {
    if (!command || !live || !result?.canRefresh || refreshBusy.current) return;
    const token = generation.current;
    const before = checkVersion.current;
    refreshBusy.current = true;
    setRefresh('pending');
    try {
      await command('', { projectGithubGet: { projectId, refresh: true } });
      // A regular read can show the check's outcome before the acknowledgement arrives.
      if (token === generation.current) setRefresh(before === checkVersion.current ? 'queued' : 'idle');
    } catch { if (token === generation.current) setRefresh('failed'); }
    finally { if (token === generation.current) refreshBusy.current = false; }
  };
  const investigate = live && result?.canInvestigate && command && onInvestigated ? async (number: number, pull: boolean) => {
    const repositoryId = summary?.repositoryId;
    if (!repositoryId || boardBusy.current) return;
    const token = generation.current;
    boardBusy.current = true;
    setAdding(true);
    setInvestigationFailed(false);
    try {
      const response = await command('', { projectGithubInvestigate: { projectId, repositoryId, number,
        kind: pull ? Kind.GIT_HUB_ITEM_KIND_PULL_REQUEST : Kind.GIT_HUB_ITEM_KIND_ISSUE,
      } });
      if (!response.projectGithubInvestigation?.taskId) throw new Error();
      if (token === generation.current) onInvestigated();
    } catch { if (token === generation.current) setInvestigationFailed(true); }
    finally { if (token === generation.current) { boardBusy.current = false; setAdding(false); } }
  } : undefined;
  // Keep the focused button mounted during a poll. Only a manual retry announces that it is busy.
  const retrying = readState === 'retrying';
  const empty = !live ? 'github-offline' : readState !== 'idle' ? 'github-unavailable' : !result ? 'github-loading'
    : result.conflictingBindings ? 'github-conflict' : 'github-unbound';
  const connectable = empty === 'github-unbound' && source?.owner && source.device && command
    ? connectMachines(folderNodes, source.machines ?? []) : [];
  if (!summary) return <div ref={panel} tabIndex={-1} className="grid flex-1 place-content-center justify-items-center gap-4 p-4">
    <EmptyState icon="folder" title={t(empty)} line={empty === 'github-unbound'
      ? <CommandLine text={t(offered && connectable.length > 0 ? 'github-unbound-short' : 'github-unbound-ways')} /> : undefined}
      action={empty === 'github-unavailable' && command && <Button aria-busy={retrying} aria-disabled={retrying} onClick={() => {
        if (retrying) return;
        setReadState('retrying');
        setReread((n) => n + 1);
      }}>{t(retrying ? 'github-loading' : 'changes-retry')}</Button>} />
    {connectable.length > 0 && command && source?.device && <GitHubConnect projectId={projectId} machines={connectable} command={command}
      device={source.device} onConnected={() => setReread((n) => n + 1)} onOffer={setOffered} />}
  </div>;
  const bindingMachine = source?.machines?.find((m) => m.id === result.nodeId)?.name ?? visible(result.nodeId ?? '');
  const repository = repositoryUrl(summary.repository);
  const drafts = showDrafts && live && command && result.canDraft && result.nodeId && summary.repositoryId && repository
    ? { projectId, repositoryId: summary.repositoryId, bindingNodeId: result.nodeId } : undefined;
  const draftScope = drafts ? JSON.stringify([drafts.projectId, drafts.bindingNodeId, drafts.repositoryId.toString()]) : undefined;
  const selectDraft = draftScope ? (target: DraftTarget) => setDraftSelection({ scope: draftScope, target }) : undefined;
  const time = checkedAt > 0 && checkedAt < 8.64e15 ? new Date(checkedAt) : undefined;
  // t-6435: the owner removes a read-only binding (`ProjectGitHubDisconnect`, unsigned: it only narrows), sent to the machine that keeps
  // it; an App binding is never offered this. The tab reads the project again after it.
  const bindingNode = result.nodeId;
  const disconnects = result.readOnly && source?.owner && live && command && bindingNode ? async () => {
    if (disconnectBusy.current) return;
    disconnectBusy.current = true;
    const token = generation.current;
    setDisconnect('busy');
    try {
      await command(bindingNode, { projectGithubDisconnect: { projectId } });
      if (token !== generation.current) return;
      setDisconnect(undefined);
      setReread((n) => n + 1);
    } catch { if (token === generation.current) setDisconnect('failed'); }
    finally { if (token === generation.current) disconnectBusy.current = false; }
  } : undefined;
  const status = !live || !result.online ? 'github-offline' : summary.state === State.GIT_HUB_POLL_STATE_RATE_LIMITED ? 'github-rate-limited'
    : summary.state === State.GIT_HUB_POLL_STATE_UNAUTHORIZED && result.readOnly ? 'github-unauthorized'
    : summary.state === State.GIT_HUB_POLL_STATE_UNAVAILABLE ? 'github-unavailable' : !checkedAt ? 'github-first-check'
    : summary.state === State.GIT_HUB_POLL_STATE_WAITING || Date.now() - checkedAt > 6 * 60_000 || checkedAt - Date.now() > 2 * 60_000 ? 'github-stale' : undefined;
  return <div ref={panel} tabIndex={-1} className="mx-auto grid w-full max-w-5xl content-start gap-4 p-4">
    <header className="flex flex-wrap items-start justify-between gap-2">
      <div className="grid min-w-0 gap-1">
        {repository && <a className="break-all font-semibold text-accent pointer-coarse:min-h-11 pointer-coarse:content-center" href={repository} target="_blank" rel="noreferrer noopener">{summary.repository}</a>}
        {time && <p className="m-0 text-xs text-muted">{t('github-checked-at', { time: new Intl.DateTimeFormat(getLanguage(), { dateStyle: 'medium', timeStyle: 'short' }).format(time) })}</p>}
        {result.readOnly && <p className="m-0 text-xs text-muted" data-github-read-only="">{t('github-read-only', { machine: bindingMachine })}</p>}
        {status && <p className="m-0 text-xs text-muted" role="status">{t(status, { machine: bindingMachine })}</p>}
      </div>
      <div className="flex flex-wrap gap-2">
        {result.canRefresh && live && <button className="kit-btn kit-btn--sm" type="button" disabled={refresh === 'pending'} onClick={() => void request()}>{t('github-check-now')}</button>}
        {disconnects && <button className="kit-btn kit-btn--sm" type="button" data-github-disconnect="" disabled={disconnect === 'busy'}
          ref={disconnectOpener} onClick={() => setDisconnect('asking')}>{t('github-disconnect')}</button>}
      </div>
    </header>
    {disconnects && <ConfirmDialog open={disconnect === 'asking'} icon="close" title={t('github-disconnect-title', { repository: summary.repository ?? '', machine: bindingMachine })}
      body={t('github-disconnect-body')} cancel={t('github-disconnect-keep')} confirm={t('github-disconnect-confirm')}
      returnFocus={() => disconnectOpener.current} fallbackFocus={() => panel.current}
      onCancel={() => setDisconnect(undefined)} onConfirm={() => void disconnects()} />}
    {disconnect === 'failed' && <p className="m-0 text-xs text-danger" role="alert">{t('github-disconnect-failed')}</p>}
    {refresh === 'queued' && <p className="m-0 text-xs text-muted" role="status">{t('github-check-queued')}</p>}
    {refresh === 'failed' && <p className="m-0 text-xs text-danger" role="alert">{t('github-check-failed')}</p>}
    {investigationFailed && <p className="m-0 text-xs text-danger" role="alert">{t('github-investigate-failed')}</p>}
    {drafts && command && <ProjectGitHubDrafts key={draftScope} scope={drafts} command={command}
      canPrepare={!!result.canPrepareAction}
      canReadStatus={!!result.canReadActionStatus}
      device={source?.device}
      target={draftSelection?.scope === draftScope ? draftSelection?.target : undefined}
      onCloseEditor={target => setDraftSelection(current => current?.target === target ? undefined : current)} />}
    {repository && !!result.recentDeliveries?.length && <Deliveries repository={repository} facts={result.recentDeliveries} />}
    {repository && checkedAt > 0 && <div className="grid gap-3 lg:grid-cols-2">
      <Items repository={repository} pull items={summary.pullRequests ?? []} partial={!!summary.pullsPartial} busy={adding} onInvestigate={investigate} onDraft={selectDraft} />
      <Items repository={repository} pull={false} items={summary.issues ?? []} partial={!!summary.issuesPartial} busy={adding} onInvestigate={investigate} onDraft={selectDraft} />
    </div>}
  </div>;
}
