import { Suspense } from 'react';
import { lazyPart, PartBoundary } from './UpdatedNotice';
import { RoleBrief, type BriefSource } from './RoleBrief';
import { roleIcons } from './kit/RoleBadge';
import * as Dialog from '@radix-ui/react-dialog';
import { createContext, useContext, useEffect, useId, useRef, useState } from 'react';
import { refusedByMachines, type TeamRefusals } from '../net/teamRefused';
import { TeamKeptNotices } from './KeptTeam';
import { noMailWhy, reachWords, showsNoMail, showsWakesOnMail } from './NoMailChip';
import { t } from '../i18n';
import type { agora } from '../gen/agora.js';
import type { AgentTileModel } from '../model';
import { visible } from '../net/hidden';
import { sameProject } from '../terminal/typingGrant';
import { agentsWithoutGuide, guideItem, guideState } from '../net/guide';
import type { CommandBody } from '../net/live';
import { publishErrorKey, type SharedItem, type SharedSource } from '../net/share';
import type { BoardModel } from '../net/view';
import { TEAM_ROLES, ownListWaitsForRoles, runsAgain, teamBoard, teamKey, teamRows, type TeamGrantV, type TeamRoleName, type TeamRow, type TeamV } from '../net/team';
import { candidateOf, teamCandidates, teamIneligible, teamRefused, teamRequest, teamTitle, teamWords, type IneligibleCandidate, type TeamCandidate, type TeamChange, type TeamError } from '../net/teamActions';
import { TeamRefusalNote } from './TeamRefusalNote';
import { forgetRoleStart, roleStartRows, useRoleStarts, type RoleStartRow } from '../net/teamStart';
import { resetAtText } from '../net/quota';
import { endGrant, LEADER_GIVE_CAPABILITY, permissionState, type GrantRequest, type PermissionState } from '../net/teamGrant';
import { startGrantOffered, useStartGrantAccess, useStartsOn } from '../net/startGrant';
import { CoordinatorGrantDialog } from './StartGrants';
import { GiveContext } from './GiveTask';
import { Icon } from './Icon';
import { RoleStart, roleStartChoices } from './roleStart';
import { PermissionDialog, type PermissionChoice } from './TeamPermission';
import { Button, Callout, EmptyState, Pill, StatusPill, Tag } from './kit';
import { StateAvatar } from './StateAvatar';
import { shownState } from './StateBadge';
const Specialists = lazyPart(() => import('./Specialists'));

// ADR-0155 slice 1: the project's team, next to its board. What the window holds of each board's team, the agents it shows, and which
// boards' writers speak the team protocol (`team.v1`); without a provider the Team tab is not offered.
export interface TeamSource {
  teams?: ReadonlyMap<string, TeamV>;
  specialists?: boolean;
  agents: readonly AgentTileModel[];
  online: ReadonlySet<string>;
  /** Whether the team protocol (`team.v1`) is offered for this board; the hub's `Welcome` says it for every board. */
  speaks: (board: Pick<BoardModel, 'writer'>) => boolean;
  /** The owner's window on a live link: sends one team change to the board's writer (rejects with the writer's refusal). */
  send?: (request: { node: string; body: CommandBody }) => Promise<unknown>;
  /** The owner's items shared with agents (ADR-0122), where the Team tab offers the Agora guide (ADR-0155 point 11). */
  shared?: SharedSource;
  /**
   * ADR-0155 slice 2 (t-2128): the owner's permission for the leader, where this window can sign it (a device key) and the board's writer
   * keeps it (`team.leader_give.v1`). `sign` gives the `TeamGrantSet`, or `undefined` for one the writer would refuse.
   */
  grants?: {
    offered: (board: { writer?: { id: string } }) => boolean;
    /** ADR-0156 decision 10 (t-2156): whether the board's writer acts on `move_on_quota` (`team.move_on_quota.v1`). */
    movesOnQuota?: (board: { writer?: { id: string } }) => boolean;
    sign: (request: GrantRequest) => Promise<agora.v1.TeamGrantSet.$Properties | undefined>;
  };
  /** ADR-0061: the devices each machine said it trusts (`NodeTrustedDevices`), by machine id; a machine that has not said is absent. */
  trusted?: ReadonlyMap<string, readonly string[]>;
  /** ADR-0174: the machines that keep a newer team of a shared project than the hub's, by project id (the owner's full window only). */
  refusals?: TeamRefusals;
  /** F518996: the window's link is away: the last live source, every change refused unsent; the tab and an open Start stay as they were. */
  away?: true;
}

export const TeamContext = createContext<TeamSource | undefined>(undefined);

/** F518996: `source` while the window's link is away: what it shows, with every change refused unsent (the window's offline words). */
export function awayTeamSource(source: TeamSource): TeamSource {
  return { ...source, away: true, ...(source.send ? { send: () => Promise.reject({ code: 'link.away' }) } : {}) };
}

/** Whether the project dialog offers the Team tab for this board. */
export function useTeamTab(board: Pick<BoardModel, 'writer' | 'teamWriter'>): boolean {
  const source = useContext(TeamContext);
  // t-2981: a copy of a project's board that is not where its team is shown offers no Team tab.
  return board.teamWriter !== null && !!source?.speaks(board);
}


function stateWords(row: TeamRow<AgentTileModel>): string {
  // t-9208: the agent runs again under a run the role is not given to yet; the member's actions offer the role to that run.
  if (runsAgain(row)) return t(row.member.role === 'leader' ? 'team-leader-restarted' : 'team-state-restarted');
  if (row.member.role === 'leader' && row.state === 'not-running') return t('team-leader-not-running');
  if (row.member.role === 'leader' && row.state === 'offline') return t('team-leader-offline');
  return t(`team-state-${row.state}`);
}

function Member({ row, machines, act }: { row: TeamRow<AgentTileModel>; machines: ReadonlyMap<string, string>; act?: (change: TeamChange) => void }) {
  const { member, agent } = row;
  const [open, setOpen] = useState(false);
  const actionsId = useId();
  const machine = agent?.machine ?? visible(machines.get(member.identity.node) ?? member.identity.node);
  return <li className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 border-t border-line pt-2 first:border-t-0 first:pt-0"
    data-team-member={`${member.identity.node}/${member.identity.agent}`} data-team-state={row.state}>
    {agent ? <StateAvatar agent={agent} /> : <Icon name="terminal" className="size-4 shrink-0 text-muted" />}
    <span className="grid min-w-32 flex-1 basis-32 gap-0.5">
      <span dir="auto" className="truncate text-sm font-medium text-ink" title={agent ? visible(agent.name) : undefined}>
        {agent ? visible(agent.name) : t('team-member-unseen', { agent: visible(member.identity.agent), machine })}
      </span>
      {agent && <span dir="auto" className="truncate text-caption text-muted">{machine}</span>}
    </span>
    <span className="flex flex-wrap items-center gap-1">
      {member.role !== 'leader' && <Tag>{t(`team-role-${member.role}`)}</Tag>}
      {/* A live run shows the agent's own state; the rest is a neutral fact (amber and blue stay with their states, ADR-0102). */}
      {row.state === 'live' && agent ? <StatusPill state={shownState(agent).state} label={shownState(agent).short} /> : <Pill>{stateWords(row)}</Pill>}
      {/* ADR-0175 decision 6: how mail reaches its live run, as its machine says it; why, when it cannot. */}
      {row.state === 'live' && reachWords(agent) &&
        <span data-team-reach={agent?.meshReach?.reach} title={showsNoMail(agent ?? {}) ? noMailWhy(agent ?? {}) : undefined}><Tag>{reachWords(agent)}</Tag></span>}
      {/* t-6402: a member whose run ended by itself and a message may start again (not while its machine is offline). */}
      {row.state === 'not-running' && agent && showsWakesOnMail(agent) &&
        <span data-team-reach="resume" title={t('agent-wakes-on-mail-explain')}><Tag>{t('agent-wakes-on-mail')}</Tag></span>}
    </span>
    {/* Inline, not a pop-up menu: the Team tab is inside the project dialog, which keeps the pointer and focus within itself. */}
    {act && <button type="button" className="ide-iconbtn pointer-coarse:size-11" aria-expanded={open} aria-controls={actionsId} data-team-actions=""
      aria-label={t('team-member-actions', { agent: agent ? visible(agent.name) : visible(member.identity.agent) })}
      title={t('team-member-actions', { agent: agent ? visible(agent.name) : visible(member.identity.agent) })} onClick={() => setOpen(!open)}>
      <Icon name="more" />
    </button>}
    {act && open && <div id={actionsId} className="flex basis-full flex-wrap items-center gap-1 ps-7">{memberActions(row, (change) => { setOpen(false); act(change); })}</div>}
  </li>;
}

/** What the owner can do with a member: give the role to the agent's new run, change a role other than leader, take the role away. */
function memberActions(row: TeamRow<AgentTileModel>, act: (change: TeamChange) => void) {
  const { member, agent } = row;
  const identity = member.identity;
  const now = agent && candidateOf(agent);
  const run = row.state === 'live' ? member.boundRun : undefined;
  return <>
    {row.state === 'not-running' && now && now.run !== member.boundRun &&
      <Button size="sm" data-team-action="current-run" onClick={() => act({ kind: 'role', role: member.role, identity, run: now.run })}>{t('team-use-current-run')}</Button>}
    {member.role !== 'leader' && TEAM_ROLES.filter((r) => r !== 'leader' && r !== member.role).map((role) =>
      <Button key={role} size="sm" variant="ghost" data-team-action={`role-${role}`} onClick={() => act({ kind: 'role', role, identity, ...(run ? { run } : {}) })}>
        {t('team-make-role', { role: t(`team-role-${role}`) })}
      </Button>)}
    <Button size="sm" variant="ghost" data-team-action="clear" onClick={() => act({ kind: 'clear', identity })}>{t(member.role === 'leader' ? 'team-remove-leader' : 'team-remove-role')}</Button>
  </>;
}

/** Choose an agent (and, for Give a role, the role), then confirm. Only the confirm button sends. */
function reasonText(reason: IneligibleCandidate['reason']): string {
  if (reason.key === 'team-reason-other-project') return t(reason.key, { project: visible(reason.project) });
  if (reason.key === 'team-reason-other-machine') return t(reason.key, { machine: visible(reason.machine) });
  return t(reason.key);
}

function ChooseDialog({ leader, candidates, ineligible = [], current, busy, error, endsPermission, canStartHere, onStartHere, onPick, onClose }: {
  leader: boolean; candidates: readonly TeamCandidate[]; ineligible?: readonly IneligibleCandidate[]; current?: string; busy: boolean; error?: TeamError; endsPermission?: boolean;
  canStartHere?: (agent: AgentTileModel) => boolean; onStartHere?: (agent: AgentTileModel) => void;
  onPick: (candidate: TeamCandidate, role: TeamRoleName) => void; onClose: () => void;
}) {
  const [chosen, setChosen] = useState<string>();
  const [role, setRole] = useState<TeamRoleName>('developer');
  const pick = candidates.find((c) => c.agent.id === chosen);
  return <Dialog.Root open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-50 bg-surface-0/70 backdrop-blur-sm" />
      <Dialog.Content aria-describedby={undefined} data-team-dialog={leader ? 'leader' : 'role'} aria-busy={busy || undefined}
        onEscapeKeyDown={(e) => { if (busy) e.preventDefault(); }} onPointerDownOutside={(e) => { if (busy) e.preventDefault(); }}
        className="kit-dialog z-[60] w-[min(30rem,calc(100vw-1rem))] max-h-[calc(100dvh-2rem)]">
        <div className="col-span-2 grid min-w-0 gap-3">
          <div className="flex items-start gap-3">
            <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="shared" /></span>
            <Dialog.Title className="kit-dialog__title">{t(leader ? (current ? 'team-change-leader' : 'team-choose-leader') : 'team-give-role')}</Dialog.Title>
          </div>
          {!leader && <div role="radiogroup" aria-label={t('team-role-label')} className="flex flex-wrap gap-1">
            {TEAM_ROLES.filter((r) => r !== 'leader').map((r) => <button key={r} type="button" role="radio" aria-checked={r === role} data-team-role={r}
              className={`kit-tag cursor-pointer pointer-coarse:min-h-11 ${r === role ? 'ring-2 ring-accent text-ink' : ''}`} onClick={() => setRole(r)}><Icon name={roleIcons[r]} className="size-3.5" />{t(`team-role-${r}`)}</button>)}
          </div>}
          {candidates.length === 0 && <p className="m-0 text-sm text-muted">{t('team-no-candidates')}</p>}
          {(candidates.length > 0 || ineligible.length > 0) && (
            <div role="radiogroup" aria-label={t('team-agent-label')} className="grid max-h-72 gap-1 overflow-auto">
              {candidates.map((c) => <button key={c.agent.id} type="button" role="radio" aria-checked={c.agent.id === chosen} data-team-candidate={c.agent.id}
                className={`kit-row min-h-11 w-full text-start ${c.agent.id === chosen ? 'ring-2 ring-inset ring-accent' : ''}`} onClick={() => setChosen(c.agent.id)}>
                <StateAvatar agent={c.agent} say />
                <span className="kit-row__label" dir="auto">{visible(c.agent.name)}</span>
                <span className="kit-row__meta" dir="auto">{c.agent.machine}</span>
              </button>)}
              {ineligible.length > 0 && <p className="m-0 pt-2 text-caption font-medium text-muted" data-team-ineligible-heading="">{t('team-ineligible-heading')}</p>}
              {ineligible.map((item) => {
                const startable = item.reason.key === 'team-reason-other-project' && canStartHere?.(item.agent);
                return (
                  <div key={item.agent.id} aria-disabled="true" data-team-ineligible={item.agent.id}
                    className="kit-row min-h-11 w-full flex-wrap items-center gap-x-2 gap-y-1 opacity-60">
                    <StateAvatar agent={item.agent} say />
                    <span className="grid min-w-0 flex-1 basis-32">
                      <span className="kit-row__label" dir="auto">{visible(item.agent.name)}</span>
                      <span className="truncate text-caption text-muted" dir="auto" data-team-reason="">{reasonText(item.reason)}</span>
                    </span>
                    <span className="kit-row__meta" dir="auto">{item.agent.machine}</span>
                    {startable && (
                      <Button size="sm" disabled={busy} data-team-start-here={item.agent.id} onClick={() => onStartHere?.(item.agent)}>
                        {t('team-start-here')}
                      </Button>
                    )}
                  </div>
                );
              })}
            </div>
          )}
          {leader && pick && <p className="m-0 text-sm" data-team-confirm="">{current
            ? t('team-leader-confirm-change', { agent: visible(pick.agent.name), old: current })
            : t('team-leader-confirm', { agent: visible(pick.agent.name) })}</p>}
          {leader && pick && endsPermission && <p className="m-0 text-xs text-muted" data-team-confirm-permission="">{t('team-permission-ends-on-change')}</p>}
          {error && <TeamRefusalNote error={error} className="m-0 text-sm text-danger" />}
          <div className="flex flex-wrap justify-end gap-2">
            <Button disabled={busy} onClick={onClose}>{t('team-cancel')}</Button>
            <Button variant="primary" disabled={busy || !pick} onClick={() => { if (pick) onPick(pick, leader ? 'leader' : role); }}>
              {t(leader ? 'team-make-leader' : 'team-give-role-confirm')}
            </Button>
          </div>
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

/** An agent started from a role preset that has no role yet: "Starting", "Waiting to connect", then the owner's "Give it the role". */
function StartedMember({ row, machines, busy, give, forget }: { row: RoleStartRow; machines: ReadonlyMap<string, string>; busy: boolean; give: () => void; forget: () => void }) {
  const { start, agent, state } = row;
  const role = t(`team-role-${start.role}`);
  const node = start.agentKey.slice(0, Math.max(0, start.agentKey.indexOf('/')));
  const machine = agent?.machine ?? visible(machines.get(node) ?? node);
  return <li className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 border-t border-line pt-2 first:border-t-0 first:pt-0"
    data-team-start={start.agentKey} data-team-start-state={state}>
    {agent ? <StateAvatar agent={agent} /> : <Icon name="plus" className="size-4 shrink-0 text-muted" />}
    <span className="grid min-w-32 flex-1 basis-32 gap-0.5">
      <span dir="auto" className="truncate text-sm font-medium text-ink">{agent ? visible(agent.name) : t('team-start-new', { role })}</span>
      <span dir="auto" className="truncate text-caption text-muted">{machine}</span>
    </span>
    <span className="flex flex-wrap items-center gap-1">
      <Tag>{role}</Tag>
      {state !== 'ready' && <Pill>{t(state === 'starting' ? 'team-start-starting' : 'team-start-waiting')}</Pill>}
    </span>
    {/* The owner's two answers stay together when the row wraps on a phone. */}
    <span className="flex items-center gap-1">
      {state === 'ready' && <Button size="sm" variant="primary" disabled={busy} data-team-action="give-started" onClick={give}>
        {t(start.role === 'leader' ? 'team-make-leader' : 'team-start-give')}
      </Button>}
      <button type="button" className="ide-iconbtn pointer-coarse:size-11" disabled={busy} data-team-action="forget-start"
        aria-label={t('team-start-forget')} title={t('team-start-forget')} onClick={forget}>
        <Icon name="close" />
      </button>
    </span>
  </li>;
}

/** Choose the role a new agent is started for; Continue opens the ordinary start window with that role's preset. */
function StartRoleDialog({ onPick, onClose, source, away }: { source?: BriefSource; onPick: (role: TeamRoleName, brief: string) => void; onClose: () => void; away?: boolean }) {
  const [briefs, setBriefs] = useState<Partial<Record<TeamRoleName, string>>>({});
  const [role, setRole] = useState<TeamRoleName>('developer');
  return <Dialog.Root open onOpenChange={(open) => { if (!open) onClose(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-50 bg-surface-0/70 backdrop-blur-sm" />
      <Dialog.Content aria-describedby={undefined} data-team-dialog="start" className="kit-dialog z-[60] w-[min(30rem,calc(100vw-1rem))] max-h-[calc(100dvh-2rem)]">
        <div className="col-span-2 grid min-w-0 gap-3">
          <div className="flex items-start gap-3">
            <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="plus" /></span>
            <Dialog.Title className="kit-dialog__title">{t('team-start')}</Dialog.Title>
          </div>
          <p className="m-0 text-sm text-muted">{t('team-start-line')}</p>
          <div role="radiogroup" aria-label={t('team-role-label')} className="flex flex-wrap gap-1">
            {TEAM_ROLES.map((r) => <button key={r} type="button" role="radio" aria-checked={r === role} data-team-role={r}
              className={`kit-tag cursor-pointer pointer-coarse:min-h-11 ${r === role ? 'ring-2 ring-accent text-ink' : ''}`} onClick={() => setRole(r)}><Icon name={roleIcons[r]} className="size-3.5" />{t(`team-role-${r}`)}</button>)}
          </div>
          <RoleBrief source={source} role={role} value={briefs[role] ?? ''} change={value => setBriefs({ ...briefs, [role]: value })} />
          <div className="flex flex-wrap justify-end gap-2">
            <Button onClick={onClose}>{t('team-cancel')}</Button>
            {away && <span className="text-caption text-muted" role="status" data-team-start-away="">{t('link-offline')}</span>}
            <Button variant="primary" data-team-start-continue="" disabled={away} onClick={() => { if (!away) onPick(role, briefs[role] ?? ''); }}>{t('team-start-continue')}</Button>
          </div>
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

/** ADR-0155 point 11 (t-2126): whether this project's agents get the Agora guide, and sharing it (or this release's text of it) when not.
 * t-2983: the agents whose kind takes no shared skills never get it; they are named, with the line for the project's instruction file. */
export function GuideSection({ source, projectId, agents }: { source: SharedSource; projectId: string; agents: readonly AgentTileModel[] }) {
  const [items, setItems] = useState<SharedItem[] | 'failed'>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const [gen, setGen] = useState(0);
  const busyRef = useRef(false);
  const shareGen = useRef(0);
  useEffect(() => {
    shareGen.current++;
    busyRef.current = false;
    setBusy(false);
    setError(undefined);
    return () => { shareGen.current++; busyRef.current = false; };
  }, [source, projectId]);
  useEffect(() => {
    let live = true;
    source.list().then((next) => { if (live) setItems(next); }, () => { if (live) setItems('failed'); });
    return () => { live = false; };
  }, [source, gen]);
  if (!Array.isArray(items)) return null;
  const { state, item } = guideState(items);
  // Shared with one other project only: this project's agents do not get it.
  const elsewhere = !!item && !!item.scope.projectId && !sameProject(item.scope.projectId, projectId);
  const share = async () => {
    if (busyRef.current) return;
    busyRef.current = true;
    const cur = ++shareGen.current;
    setBusy(true);
    setError(undefined);
    try {
      const r = await source.publish(guideItem(), { projectId: elsewhere ? '' : item?.scope.projectId ?? '', kinds: [] }, item?.issuedMs);
      if (shareGen.current !== cur) return;
      if (!r.ok) setError(publishErrorKey(r)); else setGen((g) => g + 1);
    } catch {
      if (shareGen.current === cur) setError(publishErrorKey({ code: 'hub.unreachable' }));
    } finally {
      if (shareGen.current === cur) {
        busyRef.current = false;
        setBusy(false);
      }
    }
  };
  const line = state === 'none' || elsewhere ? 'team-guide-none' : state === 'other' ? 'team-guide-other' : 'team-guide-current';
  const without = agentsWithoutGuide(agents, projectId);
  return <section className="kit-card min-w-0 gap-2" data-team-guide={elsewhere ? 'elsewhere' : state} aria-labelledby={`team-guide-${projectId}`}>
    <h3 id={`team-guide-${projectId}`} className="m-0 text-sm font-semibold normal-case tracking-normal">{t('team-guide-heading')}</h3>
    <p className="m-0 text-xs text-muted">{t(line)}</p>
    {without.length > 0 && <div className="grid min-w-0 gap-1.5" data-team-guide-no-skills="">
      <p className="m-0 text-xs text-ink">{t('team-guide-no-skills', { count: without.length, names: without.map((a) => visible(a.name)).join(', ') })}</p>
      <p className="m-0 text-xs text-muted">{t('team-guide-no-skills-route')}</p>
      <code className="block select-all break-words rounded-s border border-line bg-surface-0 px-3 py-2 font-mono text-caption">{t('team-guide-no-skills-line')}</code>
    </div>}
    {error && <p role="alert" className="m-0 text-sm text-danger">{t(error)}</p>}
    {(state !== 'current' || elsewhere) && <div className="flex flex-wrap justify-end gap-2">
      <Button size="sm" disabled={busy} data-team-guide-share="" onClick={() => { void share(); }}>
        {t(state === 'other' && !elsewhere ? 'shared-guide-update' : 'shared-guide-share')}
      </Button>
    </div>}
  </section>;
}

/** Re-renders at a deadline even when the team receives no changes. */
function useRenderAt(atMs: number | undefined): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (atMs === undefined || atMs <= now) return undefined;
    // setTimeout holds at most 2^31 - 1 ms; a later end re-arms when that one fires.
    const delay = Math.max(0, atMs - Date.now());
    const id = setTimeout(() => setNow(Date.now()), Math.min(delay + 50, 2_147_483_647));
    return () => clearTimeout(id);
  }, [atMs, now]);
  return now;
}

/** t-2128 follow-up: the project's machines (its folders' and its team's) that keep the permission out because they do not trust the
 *  device that signed it (S7b: each machine checks the signature against the devices it trusts). Only machines that said whom they
 *  trust are named; display only, the machine's own check decides. */
export function keptOutOn(grant: Pick<TeamGrantV, 'signerDeviceId'> | undefined, board: Pick<BoardModel, 'folders'>,
  team: Pick<TeamV, 'members'> | undefined, trusted: ReadonlyMap<string, readonly string[]> | undefined): string[] {
  const signer = grant?.signerDeviceId;
  if (!signer || !trusted) return [];
  const machines = new Set([...board.folders.map((f) => f.nodeId), ...(team?.members ?? []).map((m) => m.identity.node)]);
  return [...machines].filter((m) => { const ids = trusted.get(m); return !!ids && !ids.includes(signer); }).sort();
}

/** t-2128: what the leader may do, as the owner sees it under the leader, with Allow, Renew and Remove where they apply. */
function LeaderPermission({ state, grant, now, busy, canAllow, onAllow, onRemove, keptOut, startsOn = [] }: {
  state: PermissionState; grant?: TeamGrantV; now: number; busy: boolean; canAllow: boolean; onAllow: () => void; onRemove?: () => void;
  /** The names of the machines that keep it out (`keptOutOn`). */
  keptOut: readonly string[];
  /** ADR-0170 (t-5861 step 4): the machines where agents of the project may start agents now (the owner's window only), each a link to
   *  its card, where it is given and ended. */
  startsOn?: readonly { id: string; name: string }[];
}) {
  const kept = state === 'in-force' || state === 'expired';
  return <div className="grid min-w-0 gap-1.5 border-t border-line pt-2" data-team-permission={state}>
    <h4 className="m-0 text-xs font-medium text-muted">{t('team-permission-heading')}</h4>
    {state === 'none' && <p className="m-0 text-xs text-muted">{t('team-permission-none')}</p>}
    {state === 'other-run' && <p className="m-0 text-xs text-muted">{t('team-permission-other-run')}</p>}
    {state === 'expired' && <p className="m-0 text-xs text-ink">{t('team-permission-expired')}</p>}
    {state === 'in-force' && grant && <>
      <ul className="m-0 flex list-none flex-wrap gap-1 p-0">
        {grant.actions.map((a) => <li key={a}><Tag>{t(`team-permission-action-${a}`)}</Tag></li>)}
        {grant.includeSkipPermissions && <li><Tag>{t('team-permission-skip-on')}</Tag></li>}
      </ul>
      <p className="m-0 text-xs text-muted" data-team-permission-until="">{t('team-permission-until', { time: resetAtText(grant.expiresAtMs, now) })}</p>
      {keptOut.length > 0 && <p className="m-0 text-xs text-ink" data-team-permission-kept-out="">{t('team-permission-kept-out', { machines: keptOut.join(', '), count: keptOut.length })}</p>}
    </>}
    {startsOn.length > 0 && <p className="m-0 text-xs text-muted" data-team-start-grants="">
      {t('team-start-grants-on', { count: startsOn.length })}{' '}
      {startsOn.map((m, i) => <span key={m.id}>{i > 0 && ', '}<a className="link" href={`#/machines/${encodeURIComponent(m.id)}`}>{visible(m.name)}</a></span>)}
    </p>}
    <div className="flex flex-wrap justify-end gap-2">
      {kept && onRemove && <Button size="sm" variant="ghost" disabled={busy} data-team-permission-remove="" onClick={onRemove}>{t('team-permission-remove')}</Button>}
      {canAllow && <Button size="sm" disabled={busy} data-team-permission-open="" onClick={onAllow}>{t(kept ? 'team-permission-renew' : 'team-permission-give')}</Button>}
    </div>
  </div>;
}

function RoleAbout({ role }: { role: TeamRoleName }) {
  return <details className="group min-w-0 text-xs">
    <summary className="flex cursor-pointer list-none items-center gap-1 rounded-xs text-muted pointer-coarse:min-h-11 [&::-webkit-details-marker]:hidden">
      <Icon name="chevron" className="size-3 shrink-0 group-open:rotate-90 rtl:rotate-180" />
      <span className="font-medium text-ink">{t(`team-role-${role}`)}</span>
    </summary>
    <p className="m-0 mt-1 ps-4 text-muted">{t(`team-role-${role}-about`)}</p>
  </details>;
}

/** The Team tab: the leader on top, then every agent with a role, each with its machine and whether its role's run is live. */
export function ProjectTeam({ board, machines }: { board: BoardModel; machines: readonly { id: string; name: string }[] }) {
  const source = useContext(TeamContext);
  // t-2981: the board whose writer keeps this team, which for the hub's copy of a project can be its machine's (`teamBoard`).
  const target = teamBoard(board) ?? { projectId: board.projectId };
  const team = source?.teams?.get(teamKey(target.projectId, target.writer?.id));
  const rows = teamRows(team, source?.agents ?? [], source?.online ?? new Set());
  const leader = rows.find((r) => r.member.role === 'leader');
  const others = rows.filter((r) => r !== leader);
  const names = new Map(machines.map((m) => [m.id, m.name]));
  const starter = useContext(GiveContext)?.start;
  const startGrant = useStartGrantAccess();
  const coordinatorProject = team?.projectId ?? target.projectId;
  // A remote node only receives the hub's bound leader statement for a project it keeps.
  const coordinatorMachines = (starter?.machines ?? []).filter((machine) =>
    (target.writer ? target.writer.id === machine.id : machine.capabilities?.includes(LEADER_GIVE_CAPABILITY))
    && startGrant?.projects(machine.id).some((project) => project.checkout && project.path
      && sameProject(project.projectId, coordinatorProject)));
  const [coordinating, setCoordinating] = useState<string>();
  const [grantsRefresh, setGrantsRefresh] = useState(0);
  const grantMachines = [...board.folders.map((f) => f.nodeId), ...coordinatorMachines.filter(startGrantOffered).map((m) => m.id)];
  const startsOn = useStartsOn(board.projectId, grantMachines, grantsRefresh);
  const [ask, setAsk] = useState<'leader' | 'role'>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<TeamError>();
  const busyRef = useRef(false);
  const teamGen = useRef(0);
  const send = source?.send;
  const writerId = target.writer?.id ?? '';
  // An empty target addresses a shared board. On a new single-machine project the first
  // built-in role creates the local team writer. Until then there is no catalogue to read.
  const specialists = source?.specialists && board.teamWriter !== null && !!(writerId || board.shared || team);
  const canAct = !!(send && !team?.stale);
  useEffect(() => {
    teamGen.current++;
    busyRef.current = false;
    setBusy(false);
    setError(undefined);
    setAsk(undefined);
    setAllowing(false);
    setCoordinating(undefined);
    setStarting(undefined);
    setStartFromAgent(undefined);
    setBrief('');
    return () => { teamGen.current++; busyRef.current = false; };
  }, [board.projectId, writerId, canAct]);
  // A stale team's members are not known here: no change is offered until the window has the whole team again.
  const act = canAct ? async (change: TeamChange): Promise<boolean> => {
    if (busyRef.current) return false;
    busyRef.current = true;
    const cur = ++teamGen.current;
    setBusy(true);
    setError(undefined);
    try {
      await send(teamRequest(target, team, change));
      if (teamGen.current === cur) setAsk(undefined);
      return teamGen.current === cur;
    } catch (e) {
      if (teamGen.current === cur) setError(teamRefused(e));
      return false;
    } finally {
      if (teamGen.current === cur) {
        busyRef.current = false;
        setBusy(false);
      }
    }
  } : undefined;
  // t-2128: the leader's permission, for its current run, only where the writer keeps one and the leader runs now.
  const [allowing, setAllowing] = useState(false);
  const grants = act ? source?.grants : undefined;
  const offered = !!grants && !!send && !team?.stale && grants.offered(target);
  const allowable = offered && leader?.state === 'live' && !!leader.member.boundRun;
  const onQuota = offered && !!grants?.movesOnQuota?.(target);
  const grant = team?.grant;
  const now = useRenderAt(grant?.expiresAtMs);
  const permission = permissionState(grant, leader?.member, now);
  const renewing = permission === 'in-force' || permission === 'expired';
  const removePermission = async () => {
    if (!send || busyRef.current) return;
    busyRef.current = true;
    const cur = ++teamGen.current;
    setBusy(true);
    setError(undefined);
    try {
      await send({ node: target.writer?.id ?? '', body: { teamGrantSet: endGrant(team?.projectId ?? target.projectId, team?.version ?? '0') } });
    } catch (e) {
      if (teamGen.current === cur) setError(teamRefused(e));
    } finally {
      if (teamGen.current === cur) {
        busyRef.current = false;
        setBusy(false);
      }
    }
  };
  const allow = async (choice: PermissionChoice) => {
    const boundRun = leader?.member.boundRun;
    if (!grants || !send || !leader || !boundRun || busyRef.current) return;
    busyRef.current = true;
    const cur = ++teamGen.current;
    setBusy(true);
    setError(undefined);
    try {
      // The writer keeps the team under the folded project id it sent (the team's own); the leader is its local agent id.
      const set = await grants.sign({ projectId: team?.projectId ?? target.projectId, leader: leader.member.identity, boundRun,
        heldVersion: team?.version ?? '0', actions: choice.actions, hours: choice.hours, includeSkipPermissions: choice.includeSkipPermissions });
      if (teamGen.current !== cur) return;
      if (!set) { setError('team-refused'); return; }
      await send({ node: target.writer?.id ?? '', body: { teamGrantSet: set } });
      if (teamGen.current === cur) setAllowing(false);
    } catch (e) {
      if (teamGen.current === cur) setError(teamRefused(e));
    } finally {
      if (teamGen.current === cur) {
        busyRef.current = false;
        setBusy(false);
      }
    }
  };
  const held = new Set(rows.map((r) => JSON.stringify(r.member.identity)));
  // t-2126: Start from preset, in a window that can start agents, where a connected machine has a folder of this project.
  useRoleStarts();
  const [brief, setBrief] = useState('');
  const [starting, setStarting] = useState<'choose' | TeamRoleName>();
  const [startFromAgent, setStartFromAgent] = useState<{ node?: string; kind?: string }>();
  const startChoices = roleStartChoices(starter, target);
  const canStart = !!act && !!startChoices;
  const started = act ? roleStartRows(target, source?.agents ?? [], source?.online ?? new Set(), held) : [];
  useRenderAt(started.length ? Math.min(...started.map(({ start }) => start.untilMs)) : undefined);
  const projectNamesMap = new Map((starter?.projects ?? []).map((p) => [p.projectId, p.label]));
  const candidates = act ? teamCandidates(source?.agents ?? [], target, source?.online ?? new Set())
    .filter((c) => ask === 'leader' ? c.agent.id !== leader?.agent?.id || JSON.stringify(c.identity) !== JSON.stringify(leader.member.identity) : !held.has(JSON.stringify(c.identity))) : [];
  const eligibleIds = new Set(candidates.map((c) => c.agent.id));
  const ineligible = act && ask ? teamIneligible(source?.agents ?? [], target, source?.online ?? new Set(), projectNamesMap)
    .filter((item) => !eligibleIds.has(item.agent.id) && (ask === 'leader' ? item.agent.id !== leader?.agent?.id : true)) : [];
  const canStartHere = (agent: AgentTileModel) => !!(canStart && startChoices && agent.kind && agent.machineId && startChoices.machines.some((m) => m.id === agent.machineId));
  const leaderName = leader ? (leader.agent ? visible(leader.agent.name) : visible(leader.member.identity.agent)) : undefined;
  const coordinatorRun = leader?.state === 'live' && !team?.stale ? leader.member.boundRun : undefined;
  const canCoordinate = !!startGrant && !!coordinatorRun && coordinatorMachines.some(startGrantOffered);
  // `data-team-version`: the team's version this window holds, which a change it sends expects (e2e-team waits for the writer's).
  return <div className="mx-auto grid w-full max-w-3xl content-start gap-4 p-4" data-project-team={board.projectId} data-team-version={team?.version ?? ''}>
    {/* F518996: while the link is away the tab is shown as it was, its changes off; dialogs (portals) keep what was typed in them. */}
    {source?.away && <p className="m-0 text-sm text-muted" role="status" data-team-away="">{t('link-offline')}</p>}
    <fieldset disabled={!!source?.away} className="contents">
    <p className="m-0 text-xs text-muted">{t('team-intro')}</p>
    {act && send && specialists && <PartBoundary><Suspense fallback={null}>
      <Specialists key={teamKey(target.projectId, target.writer?.id)} project={target.projectId} node={target.writer?.id ?? ''}
        send={send} rows={rows} version={team?.version ?? '0'} />
    </Suspense></PartBoundary>}
    {team?.stale && <Callout icon="warn" title={t('team-stale-title')}>{t('team-stale-line')}</Callout>}
    {!target.writer && <TeamKeptNotices refusals={refusedByMachines(source?.refusals, target.projectId)} names={names} />}
    {/* t-13635: a machine's own list that stays apart for its roles; clearing them here lets the hub take it in. */}
    {board.writer && ownListWaitsForRoles(board, source?.teams) && <p className="m-0 text-sm text-muted" data-team-own-list-waits="">
      {t('team-own-list-waits', { machine: visible(board.writer.name) })}</p>}
    {error && !ask && !allowing && <Callout tone="danger" icon="warn" title={teamTitle(error)} alert>{teamWords(error)}</Callout>}
    <section className="kit-card min-w-0 gap-2" aria-labelledby={`team-leader-${board.projectId}`}>
      <h3 id={`team-leader-${board.projectId}`} className="m-0 text-sm font-semibold normal-case tracking-normal">{t('team-leader-heading')}</h3>
      {leader ? <ul className="m-0 grid list-none gap-2 p-0"><Member row={leader} machines={names} act={act && ((c) => { void act(c); })} /></ul>
        : <EmptyState icon="shared" title={t('team-no-leader-title')} line={t('team-no-leader-line')} />}
      {act && <div className="flex flex-wrap justify-end gap-2"><Button size="sm" disabled={busy} onClick={() => { setError(undefined); setAsk('leader'); }}>{t(leader ? 'team-change-leader' : 'team-choose-leader')}</Button></div>}
      {offered && leader && <LeaderPermission state={permission} grant={grant} now={now} busy={busy} canAllow={allowable}
        keptOut={keptOutOn(grant, board, team, source?.trusted).map((m) => visible(names.get(m) ?? m))}
        startsOn={startsOn.map((id) => ({ id, name: names.get(id) ?? id }))}
        onAllow={() => { setError(undefined); setAllowing(true); }} onRemove={() => { void removePermission(); }} />}
      {canCoordinate && <div className="flex justify-end">
        <Button size="sm" disabled={busy} onClick={() => setCoordinating(coordinatorRun)}>{t('coordinator-grant-open')}</Button>
      </div>}
    </section>
    <section className="kit-card min-w-0 gap-2" aria-labelledby={`team-roles-${board.projectId}`}>
      <h3 id={`team-roles-${board.projectId}`} className="m-0 text-sm font-semibold normal-case tracking-normal">{t('team-roles-heading')}</h3>
      {others.length === 0 && started.length === 0 ? <p className="m-0 text-xs text-muted">{t('team-no-roles')}</p>
        : <ul className="m-0 grid list-none gap-2 p-0">
          {others.map((row) => <Member key={JSON.stringify(row.member.identity)} row={row} machines={names} act={act && ((c) => { void act(c); })} />)}
          {act && started.map((row) => <StartedMember key={row.start.agentKey} row={row} machines={names} busy={busy}
            give={() => { const c = row.candidate; if (c) void act({ kind: 'role', role: row.start.role, identity: c.identity, run: c.run }).then((ok) => { if (ok) forgetRoleStart(row.start.agentKey); }); }}
            forget={() => forgetRoleStart(row.start.agentKey)} />)}
        </ul>}
      {act && <div className="flex flex-wrap justify-end gap-2">
        {canStart && <Button size="sm" disabled={busy} data-team-start-open="" onClick={() => { setError(undefined); setStarting('choose'); }}><Icon name="plus" className="size-3.5" />{t('team-start')}</Button>}
        <Button size="sm" disabled={busy} onClick={() => { setError(undefined); setAsk('role'); }}>{t('team-give-role')}</Button>
      </div>}
    </section>
    {act && source?.shared && <GuideSection source={source.shared} projectId={board.projectId} agents={source.agents ?? []} />}
    <section className="grid min-w-0 gap-2 px-1">
      <h3 className="m-0 text-xs font-medium normal-case tracking-normal text-muted">{t('team-role-about')}</h3>
      {TEAM_ROLES.map((role) => <RoleAbout key={role} role={role} />)}
    </section>
    {act && ask && <ChooseDialog leader={ask === 'leader'} candidates={candidates} ineligible={ineligible} current={ask === 'leader' ? leaderName : undefined} busy={busy} error={error}
      endsPermission={ask === 'leader' && permission === 'in-force'}
      canStartHere={canStartHere}
      onStartHere={(agent) => {
        const nextRole: TeamRoleName = ask === 'leader' ? 'leader' : 'developer';
        setAsk(undefined);
        setError(undefined);
        setStartFromAgent({ node: agent.machineId, kind: agent.kind });
        setBrief(''); setStarting(nextRole);
      }}
      onClose={() => { setAsk(undefined); setError(undefined); }}
      onPick={(c, role) => { void act({ kind: 'role', role, identity: c.identity, run: c.run }); }} />}
    {allowable && allowing && leaderName && <PermissionDialog leader={leaderName} busy={busy} error={error} moveOnQuota={onQuota}
      initial={renewing && grant ? { actions: grant.actions, includeSkipPermissions: grant.includeSkipPermissions } : undefined}
      onClose={() => { setAllowing(false); setError(undefined); }} onConfirm={(c) => { void allow(c); }} />}
    {canCoordinate && coordinating && coordinating === coordinatorRun && leaderName && <CoordinatorGrantDialog projectId={coordinatorProject}
      leader={leaderName} machines={coordinatorMachines} onClose={() => setCoordinating(undefined)}
      onDone={() => setGrantsRefresh((n) => n + 1)} />}
    {canStart && starting === 'choose' && <StartRoleDialog
      source={send && specialists ? { project: target.projectId, node: target.writer?.id ?? '', version: team?.version ?? '0', send } : undefined}
      away={!!source?.away} onClose={() => { setStarting(undefined); setStartFromAgent(undefined); }} onPick={(role, text) => { setBrief(text); setStarting(role); }} />}
    {canStart && starter && startChoices && starting && starting !== 'choose' && <RoleStart starter={starter} choices={startChoices} target={target}
      projectId={board.projectId} role={starting} brief={brief} initialNode={startFromAgent?.node} initialKind={startFromAgent?.kind}
      onClose={() => { setStarting(undefined); setStartFromAgent(undefined); }} />}
    </fieldset>
  </div>;
}
