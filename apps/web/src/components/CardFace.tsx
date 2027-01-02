import { QuietNote, StateAvatar } from './StateAvatar';
import { createContext, useContext, useMemo, type CSSProperties, type ReactNode } from 'react';
import { getLanguage, t } from '../i18n';
import { agentKind, endedWithError, shownExitCode, type AgentTileModel } from '../model';
import type { AgentNumberLabel } from '../net/agentNumber';
import type { AgentRoleV } from '../net/team';
import { agoShort, agoWords, duration } from '../net/time';
import { bytesLabel, kindWords, visible, type BoardModel, type MachineModel } from '../net/view';
import { cpuWords, figureTitle, memoryWords, staleResources } from '../net/agentResources';
import { CpuStrip } from './CpuStrip';
import { plain } from './boardColumns';
import type { Field, Layout } from './cardLayouts';

/** The colour a card's frame or fill takes from its agent. Amber is Needs you's and rose is the danger tone, so an agent of either colour keeps the neutral border
 *  and shows its colour on the avatar only (docs/ux/agent-cards.md, the colour rule). */
export const cardEdge = (accent: string | undefined): CSSProperties =>
  ({ '--agent-edge': !accent || /--agent-(amber|rose)\b/.test(accent) ? 'var(--border)' : accent }) as CSSProperties;
import { ActivityStrip } from './cardActivity';
import { Icon, type IconName } from './Icon';
import { StatusMark } from './kit';
import { roleIcons, roleWords } from './kit/RoleBadge';
import { wakeDetails } from './UnreadChip';
import { reachWords } from './NoMailChip';
import { NoAskBadge, showsNoAsk } from './NoAskBadge';
import { ContextBar, hasContextBar } from './SessionBar';
import { contextLabel } from './sessionChoice';
import { LimitChip } from './Quota';
import { FinishedMark } from './FinishedMark';
import { shownState } from './StateBadge';
import { confinedWords } from './Confined';
import './cardThemes.css';

// The window's own way to write a token count (42,000 in English, 42.000 in Turkish), as the remaining count beside it is written.
const tokenCount = (n: number) => new Intl.NumberFormat(getLanguage()).format(n);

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
        if (task.status === 'review' && !task.review?.reviews) work(task.ownerId).reviews++;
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
  'activity-age': 'clock', remaining: 'gauge', host: 'terminal',
  running: 'agents', terminals: 'terminal', held: 'files', commits: 'branch',
  claims: 'board', reviews: 'check', leases: 'lock', mail: 'chat', time: 'clock', tokens: 'gauge', confined: 'lock', parent: 'agents', step: 'step', path: 'code',
};

// Written out: these words stay in web.ftl, while the other fields' names come with the design dialogs (cardDesignWords.ts).
const COUNT_WORD = {
  claims: 'cards-claims', reviews: 'cards-reviews', leases: 'cards-leases', terminals: 'cards-terminals', running: 'cards-running', items: 'cards-items', missing: 'cards-missing',
} as const;

export function cardValue(field: Field, f: Facts): string | undefined {
  const { agent: a, machine: m, now, stale } = f;
  const s = a.session;
  const activity = a.state === 'working' && !stale && !a.away ? a.activity : undefined;
  const since = (ms?: number) => ms && !stale && !a.away ? agoShort(ms, now) : undefined;
  const options = (n?: number) => n ? t(`cards-count-${field}`, { count: n }) : undefined;
  const count = (n: number | undefined, word: string) => n === undefined ? undefined : `${t(word)} · ${n}`;
  switch (field) {
    case 'task': return f.work?.task;
    case 'task-id': return f.work?.taskId;
    case 'claims': case 'reviews': case 'leases': return count(f.work?.[field] || undefined, COUNT_WORD[field]);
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
    case 'state': return endedWithError(a) ? t('closed-failed-signal') : shownState(a).word ?? t(`state-${a.state}`);
    case 'time': return since(a.since);
    case 'age':
      if (!a.closed) return since(a.startedMs);
      return a.startedMs && a.endedMs && a.endedMs >= a.startedMs ? duration(a.endedMs - a.startedMs) : undefined;
    case 'exit': {
      const code = shownExitCode(a);
      return a.closed && code !== undefined ? t('fleet-exit-code', { code }) : undefined;
    }
    case 'ended': return a.closed && a.endedMs && !stale ? agoWords(a.endedMs, now) : undefined;
    case 'memory': return m?.memoryBytes ? t('cards-memory-used', { size: bytesLabel(m.memoryBytes) }) : undefined;
    // t-11669 step 4: absent is absent (no reading, or an ended agent, draws nothing).
    case 'cpu': return a.resources && !a.closed ? t('agent-use-cpu', { value: cpuWords(a.resources.cpuPermille) }) : undefined;
    case 'ram': return a.resources && !a.closed ? memoryWords(a.resources.memoryBytes) || '0 B' : undefined;
    case 'terminals': return count(m?.terminalsOpen, COUNT_WORD.terminals);
    case 'last-seen': return m?.lastSeenMs && !stale ? t('cards-last-report', { time: agoWords(m.lastSeenMs, now) }) : undefined;
    case 'files-age': return since(a.heldTooLong?.filesSinceMs);
    case 'commits-age': return since(a.heldTooLong?.commitsSinceMs);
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
    case 'running': return count(m?.agentsRunning, COUNT_WORD.running);
    case 'mail': return a.unreadMessages ? t('agent-unread', { count: a.unreadMessages }) : undefined;
    case 'waiting': return since(a.unreadSinceMs);
    case 'shared': return a.shared ? t('ide-shared') : undefined;
    case 'parent': return a.parentName && t('helper-started-by', { name: visible(a.parentName) });
    case 'mode': {
      const mode = s?.config?.find(c => c.category === 'mode');
      return mode?.choices.find(c => c.id === mode.current)?.name || mode?.current || s?.modes.find(c => c.id === s.currentMode)?.name || s?.currentMode;
    }
    case 'remaining': return s && s.contextWindow > 0
      ? t('cards-room-left', { count: Math.max(0, s.contextWindow - s.contextTokens) }) : undefined;
    case 'activity-age': return !a.closed ? since(activity?.sinceMs) : undefined;
    case 'host': return a.hostKind ? kindWords(a.hostKind) : undefined;
    case 'wake-reason': {
      return !a.closed && !stale && (a.unreadMessages ?? 0) > 0 ? wakeDetails(a) || undefined : undefined;
    }
    case 'models': case 'modes': {
      const category = field === 'models' ? 'model' : 'mode';
      const choices = s?.config?.find(c => c.category === category && c.type === 'select' && c.choices.length);
      return options(choices?.choices.length || s?.[field].length);
    }
    case 'commands': return options(s?.commands?.length);
    case 'settings': return options(s?.config?.filter(c => c.type === 'boolean' || c.choices.length).length);
    case 'window': return s?.contextWindow ? `${tokenCount(s.contextTokens)} / ${tokenCount(s.contextWindow)}` : undefined;
    case 'cost': return s?.currency && s.costMicros !== undefined ? `${s.costMicros / 1e6} ${s.currency}` : undefined;
    case 'tool': return activity?.tool || (activity?.kind && t(`activity-${activity.kind}-none`));
    case 'path': return activity?.path;
    case 'step': return activity?.step;
    case 'reach': return reachWords(a);
    case 'permissions': return showsNoAsk(a) ? t('agent-does-not-ask') : undefined;
    case 'allowed': return a.alwaysAllowed?.length ? t('agent-always-allowed-short') : undefined;
    case 'confined': return a.confinement && t(confinedWords(a) ?? 'agent-confined-none');
    case 'held': return a.heldTooLong?.files ? t('held-too-long-files', { count: a.heldTooLong.files }) : undefined;
    case 'commits': return a.heldTooLong?.commits ? t('held-too-long-commits', { count: a.heldTooLong.commits }) : undefined;
    // t-13780: an ended agent the window cannot tell is said as neither.
    case 'interface': return a.terminal === undefined || a.surfaceUnknown ? undefined : t(a.terminal ? 'start-runs-terminal' : 'start-runs-chat');
    case 'source': return a.reportedBy && t(`focus-why-${a.reportedBy}`);
    case 'items': return count(a.sharedItems?.length, COUNT_WORD.items);
    case 'missing': return count(a.notGivenItems?.length, COUNT_WORD.missing);
  }
}

// The card's acts-without-asking sign, started so or switched so (a session in a mode that skips approvals). The Agents list's hover tools
// draw this same one over the card's end (Explorer), so the sign they cover and the one they show cannot differ.
export function CardNoAsk({ agent: a }: { agent: AgentTileModel }) {
  return <NoAskBadge agent={a} nested bare />;
}

export function CardFace({ layout, facts, preview }: { layout: Layout; facts: Facts; preview?: boolean }) {
  const { agent: a, role } = facts;
  const { logo, rail, lines } = layout;
  const side = rail !== 'off' && cardValue(rail, facts);
  const needs = a.state === 'needs-you';
  const render = (field: Field): ReactNode => {
    if (field === 'context') return hasContextBar(a.session) && <span key={field} data-featured={field === layout.featured || undefined} data-fact={field}><ContextBar session={a.session} compact /></span>;
    const raw = cardValue(field, facts);
    if (!raw) return null;
    const label = visible(plain(raw, 160));
    const icon = field === 'role' && role ? roleIcons[role.role] : glyphs[field];
    const count = field === 'files' ? a.filesChanged : field === 'mail' ? a.unreadMessages
      : field === 'running' ? facts.machine?.agentsRunning : field === 'terminals' ? facts.machine?.terminalsOpen
      : field === 'held' ? a.heldTooLong?.files : field === 'commits' ? a.heldTooLong?.commits
      : field === 'claims' || field === 'reviews' || field === 'leases' ? facts.work?.[field] : undefined;
    // What the agent uses says what each figure is of, and a reading gone old is drawn in italics (agent-resources.md section 2).
    const use = (field === 'cpu' || field === 'ram') && a.resources;
    const old = use && staleResources(use, facts.now);
    // Keep the number outside the label's ellipsis. Keep any existing compact icon and count.
    const split = field in COUNT_WORD ? label.lastIndexOf(' · ') : -1;
    return <span key={field} data-featured={field === layout.featured || undefined} data-fact={field} data-stale={old ? '' : undefined} className={old ? 'italic' : undefined}
      title={field === 'number' ? facts.number?.full : use ? figureTitle(use, facts.machine?.machine?.cpuCount ?? 0, facts.now) : label}>
      {icon && <Icon name={icon} className="size-3" />}
      {split < 0 ? <bdi className="truncate">{label}</bdi> : <bdi className="flex min-w-0">
        <span className="truncate">{label.slice(0, split)}</span><span className="shrink-0 whitespace-pre">{label.slice(split)}</span>
      </bdi>}
      {count !== undefined && <span aria-hidden className="card-count">{count}</span>}
    </span>;
  };
  return <>
    {side && <span className="card-spine" data-rail={rail} title={visible(side)}>{visible(side)}</span>}
    {logo !== 'none' && <StateAvatar agent={a} role={role} needsYou={needs} size={logo === 'large' ? 'l' : 's'} say />}
    <span className="card-copy" data-spacing={layout.spacing} data-density={layout.density}>
      {lines.map((line, i) => <span key={i} className="card-line">{line.map(render)}</span>)}
      {layout.density === 'rich' && <span className="card-line card-strips">
        <ActivityStrip id={a.id} working={a.state === 'working' && !a.away} inline />
        {!a.closed && !facts.stale && a.resources && !staleResources(a.resources, facts.now) && <CpuStrip history={a.resources.history} inline />}
      </span>}
      {needs && !lines.some(line => line.includes('doing') && facts.doing) &&
        <span className="card-line" data-request><span className="truncate">{visible(facts.doing || t('state-needs-you'))}</span></span>}
      {!preview && !a.closed && <LimitChip agent={a} compact fit />}
    </span>
    <CardNoAsk agent={a} />
    {!preview && !a.closed && <FinishedMark agentId={a.id} compact />}
    <QuietNote agent={a} className="text-xs text-muted" />
    {logo === 'none' && <StatusMark state={shownState(a).state} label={shownState(a).word} failed={endedWithError(a)} />}
  </>;
}
