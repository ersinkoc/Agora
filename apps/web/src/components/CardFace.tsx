import { createContext, useContext, useMemo, type ReactNode } from 'react';
import { t } from '../i18n';
import { agentKind, type AgentTileModel } from '../model';
import type { AgentNumberLabel } from '../net/agentNumber';
import type { AgentRoleV } from '../net/team';
import { agoShort } from '../net/time';
import { kindWords, visible, type BoardModel, type MachineModel } from '../net/view';
import { plain } from './boardColumns';
import type { Field, Layout } from './cardLayouts';
import { Icon, type IconName } from './Icon';
import { AgentAvatar, StatusMark } from './kit';
import { roleIcons, roleWords } from './kit/RoleBadge';
import { reachWords } from './NoMailChip';
import { NoAskBadge } from './NoAskBadge';
import { ContextBar, hasContextBar } from './SessionBar';
import { actsFreely, contextLabel } from './sessionChoice';
import { LimitChip } from './Quota';
import { FinishedMark } from './FinishedMark';
import './cardThemes.css';

interface Work { task?: string; taskId?: string; claims: number; reviews: number; leases: number }
export const CardBoards = createContext<readonly BoardModel[]>([]);

// Index the visible board once, only for layouts that display work. Hidden owners have no id.
export function useCardWork(...layouts: (Layout | undefined)[]) {
  const boards = useContext(CardBoards);
  const show = layouts.some(layout => layout?.lines.some(line => line.some(f => ['task', 'task-id', 'claims', 'reviews', 'leases'].includes(f))));
  return useMemo(() => {
    if (!show) return;
    const out = new Map<string, Work>();
    function work(id: string) {
      const row = out.get(id) ?? { claims: 0, reviews: 0, leases: 0 };
      out.set(id, row);
      return row;
    }
    for (const board of boards) {
      for (const task of board.tasks) {
        if (!task.ownerId || task.ownerHidden || task.ownerEnded) continue;
        if (task.status === 'review') work(task.ownerId).reviews++;
        if (task.status !== 'claimed') continue;
        const row = work(task.ownerId);
        if (!row.claims++) { row.task = task.title; row.taskId = task.taskId; }
      }
      for (const lease of board.leases) if (lease.holderId) work(lease.holderId).leases++;
    }
    return out;
  }, [boards, show]);
}

export interface Facts {
  work?: Work;
  agent: AgentTileModel; machine?: MachineModel; role?: AgentRoleV; number?: AgentNumberLabel;
  now: number; stale?: boolean; doing?: string; title?: string;
}
const glyphs: Partial<Record<Field, IconName>> = {
  machine: 'machine', branch: 'branch', files: 'files', project: 'folder', folder: 'folder', title: 'history',
  claims: 'board', reviews: 'check', leases: 'lock', mail: 'chat', time: 'clock', tokens: 'gauge', confined: 'lock', parent: 'agents', step: 'step', path: 'code',
};

export function cardValue(field: Field, f: Facts): string | undefined {
  const { agent: a, machine: m, now, stale } = f;
  const s = a.session;
  const activity = a.state === 'working' && !stale ? a.activity : undefined;
  const since = (ms?: number) => ms && !stale ? agoShort(ms, now) : undefined;
  const count = (n: number | undefined) => n === undefined ? undefined : `${t(`cards-${field}`)} · ${n}`;
  switch (field) {
    case 'task': return f.work?.task;
    case 'task-id': return f.work?.taskId;
    case 'claims': case 'reviews': case 'leases': return count(f.work?.[field] || undefined);
    case 'name': return a.name;
    case 'auto': return a.autoName;
    case 'number': return f.number?.text;
    case 'role': return roleWords(f.role?.role, f.role?.away);
    case 'kind': return kindWords(agentKind(a));
    case 'model': return a.model || s?.currentModel;
    case 'effort': return a.effort;
    case 'provider': return a.provider;
    case 'context': {
      const label = contextLabel(s);
      return label && t(label.key, { percent: label.percent });
    }
    case 'state': return t(`state-${a.state}`);
    case 'time': return since(a.since);
    case 'age': return since(a.startedMs);
    case 'doing': return f.doing;
    case 'title': return f.title;
    case 'project': return a.project;
    case 'folder': return a.workspace;
    case 'branch': return a.branch;
    case 'files': return a.git !== false && a.filesChanged !== undefined ? t('changes-files', { count: a.filesChanged }) : undefined;
    case 'tokens': return a.tokens !== undefined ? t('agent-tokens', { count: a.tokens }) : undefined;
    case 'machine': return a.machine;
    case 'os': return m?.os;
    case 'online': return m && t(m.online ? 'machine-online' : 'machine-offline');
    case 'build': return m?.build;
    case 'running': return count(m?.agentsRunning);
    case 'mail': return a.unreadMessages ? t('agent-unread', { count: a.unreadMessages }) : undefined;
    case 'waiting': return since(a.unreadSinceMs);
    case 'shared': return a.shared ? t('ide-shared') : undefined;
    case 'parent': return a.parentName && t('helper-started-by', { name: visible(a.parentName) });
    case 'mode': {
      const mode = s?.config?.find(c => c.category === 'mode');
      return mode?.choices.find(c => c.id === mode.current)?.name || mode?.current || s?.modes.find(c => c.id === s.currentMode)?.name || s?.currentMode;
    }
    case 'window': return s?.contextWindow ? `${s.contextTokens} / ${s.contextWindow}` : undefined;
    case 'cost': return s?.currency && s.costMicros !== undefined ? `${s.costMicros / 1e6} ${s.currency}` : undefined;
    case 'tool': return activity?.tool || (activity?.kind && t(`activity-${activity.kind}-none`));
    case 'path': return activity?.path;
    case 'step': return activity?.step;
    case 'reach': return reachWords(a);
    case 'permissions': return a.skipsPermissions || actsFreely(s) ? t('agent-does-not-ask') : undefined;
    case 'allowed': return a.alwaysAllowed?.length ? t('agent-always-allowed-short') : undefined;
    case 'confined': return a.confinement && t(({ off: 'agent-confined-none', worktree: 'agent-confined-worktree', 'worktree-offline': 'agent-confined-offline' })[a.confinement]);
    case 'held': return a.heldTooLong?.files ? t('held-too-long-files', { count: a.heldTooLong.files }) : undefined;
    case 'commits': return a.heldTooLong?.commits ? t('held-too-long-commits', { count: a.heldTooLong.commits }) : undefined;
    case 'interface': return a.terminal === undefined ? undefined : t(a.terminal ? 'start-runs-terminal' : 'start-runs-chat');
    case 'source': return a.reportedBy && t(`focus-why-${a.reportedBy}`);
    case 'items': return count(a.sharedItems?.length);
    case 'missing': return count(a.notGivenItems?.length);
  }
}

export function CardFace({ layout, facts, preview }: { layout: Layout; facts: Facts; preview?: boolean }) {
  const { agent: a, role } = facts;
  const { logo, rail, lines } = layout;
  const side = rail !== 'off' && cardValue(rail, facts);
  const needs = a.state === 'needs-you';
  const skip = !a.skipsPermissions && actsFreely(a.session);
  const render = (field: Field): ReactNode => {
    if (field === 'context') return hasContextBar(a.session) && <span key={field} data-featured={field === layout.featured || undefined} data-fact={field}><ContextBar session={a.session} compact /></span>;
    const raw = cardValue(field, facts);
    if (!raw) return null;
    const label = visible(plain(raw, 160));
    const icon = field === 'role' && role ? roleIcons[role.role] : glyphs[field];
    const count = field === 'files' ? a.filesChanged : field === 'mail' ? a.unreadMessages
      : field === 'claims' || field === 'reviews' || field === 'leases' ? facts.work?.[field] : undefined;
    return <span key={field} data-featured={field === layout.featured || undefined} data-fact={field} title={field === 'number' ? facts.number?.full : label}>
      {icon && <Icon name={icon} className="size-3" />}<bdi className="truncate">{label}</bdi>
      {count !== undefined && <span aria-hidden className="card-count">{count}</span>}
    </span>;
  };
  return <>
    {side && <span className="card-spine" title={visible(side)}>{visible(side)}</span>}
    {logo !== 'none' && <AgentAvatar kind={agentKind(a)} accent={a.accent} needsYou={needs} size={logo === 'large' ? 'l' : 's'} />}
    <span className="card-copy" data-spacing={layout.spacing}>
      {lines.map((line, i) => <span key={i} className="card-line">{line.map(render)}</span>)}
      {needs && !lines.some(line => line.includes('doing') && facts.doing) &&
        <span className="card-line" data-request><span className="truncate">{visible(facts.doing || t('state-needs-you'))}</span></span>}
      {!preview && <LimitChip agent={a} compact fit />}
    </span>
    <NoAskBadge agent={skip ? { skipsPermissions: true } : a} session={skip} nested bare />
    {!preview && <FinishedMark agentId={a.id} compact />}
    <StatusMark state={a.state} />
  </>;
}
