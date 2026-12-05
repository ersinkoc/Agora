import { createContext, useContext } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { visible } from '../net/hidden';
import type { BoardModel } from '../net/view';
import { TEAM_ROLES, teamKey, teamRows, type TeamRoleName, type TeamRow, type TeamV } from '../net/team';
import { Icon } from './Icon';
import { AgentAvatar, Callout, EmptyState, Pill, StatusPill, Tag } from './kit';

// ADR-0155 slice 1: the project's team, next to its board. What the window holds of each board's team, the agents it shows, and which
// boards' writers speak the team protocol (`team.v1`); without a provider the Team tab is not offered.
export interface TeamSource {
  teams?: ReadonlyMap<string, TeamV>;
  agents: readonly AgentTileModel[];
  online: ReadonlySet<string>;
  /** Whether this board's writer (the hub, or the node of a local board) speaks `team.v1`. */
  speaks: (board: Pick<BoardModel, 'writer'>) => boolean;
}

export const TeamContext = createContext<TeamSource | undefined>(undefined);

/** Whether the project dialog offers the Team tab for this board. */
export function useTeamTab(board: Pick<BoardModel, 'writer'>): boolean {
  const source = useContext(TeamContext);
  return !!source?.speaks(board);
}


function stateWords(row: TeamRow<AgentTileModel>): string {
  if (row.member.role === 'leader' && row.state === 'not-running') return t('team-leader-not-running');
  if (row.member.role === 'leader' && row.state === 'offline') return t('team-leader-offline');
  return t(`team-state-${row.state}`);
}

function Member({ row, machines }: { row: TeamRow<AgentTileModel>; machines: ReadonlyMap<string, string> }) {
  const { member, agent } = row;
  const machine = agent?.machine ?? visible(machines.get(member.identity.node) ?? member.identity.node);
  return <li className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 border-t border-line pt-2 first:border-t-0 first:pt-0"
    data-team-member={`${member.identity.node}/${member.identity.agent}`} data-team-state={row.state}>
    {agent ? <AgentAvatar accent={agent.accent} kind={agent.kind ?? ''} size="s" /> : <Icon name="terminal" className="size-4 shrink-0 text-muted" />}
    <span className="grid min-w-32 flex-1 basis-32 gap-0.5">
      <span dir="auto" className="truncate text-sm font-medium text-ink" title={agent ? visible(agent.name) : undefined}>
        {agent ? visible(agent.name) : t('team-member-unseen', { agent: visible(member.identity.agent), machine })}
      </span>
      {agent && <span dir="auto" className="truncate text-caption text-muted">{machine}</span>}
    </span>
    <span className="flex flex-wrap items-center gap-1">
      {member.role !== 'leader' && <Tag>{t(`team-role-${member.role}`)}</Tag>}
      {/* A live run shows the agent's own state; the rest is a neutral fact (amber and blue stay with their states, ADR-0102). */}
      {row.state === 'live' && agent ? <StatusPill state={agent.state} /> : <Pill>{stateWords(row)}</Pill>}
    </span>
  </li>;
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
  const team = source?.teams?.get(teamKey(board.projectId, board.writer?.id));
  const rows = teamRows(team, source?.agents ?? [], source?.online ?? new Set());
  const leader = rows.find((r) => r.member.role === 'leader');
  const others = rows.filter((r) => r !== leader);
  const names = new Map(machines.map((m) => [m.id, m.name]));
  return <div className="mx-auto grid w-full max-w-3xl content-start gap-4 p-4" data-project-team={board.projectId}>
    <p className="m-0 text-xs text-muted">{t('team-intro')}</p>
    {team?.stale && <Callout icon="warn" title={t('team-stale-title')}>{t('team-stale-line')}</Callout>}
    <section className="kit-card min-w-0 gap-2" aria-labelledby={`team-leader-${board.projectId}`}>
      <h3 id={`team-leader-${board.projectId}`} className="m-0 text-sm font-semibold normal-case tracking-normal">{t('team-leader-heading')}</h3>
      {leader ? <ul className="m-0 grid list-none gap-2 p-0"><Member row={leader} machines={names} /></ul>
        : <EmptyState icon="shared" title={t('team-no-leader-title')} line={t('team-no-leader-line')} />}
    </section>
    <section className="kit-card min-w-0 gap-2" aria-labelledby={`team-roles-${board.projectId}`}>
      <h3 id={`team-roles-${board.projectId}`} className="m-0 text-sm font-semibold normal-case tracking-normal">{t('team-roles-heading')}</h3>
      {others.length === 0 ? <p className="m-0 text-xs text-muted">{t('team-no-roles')}</p>
        : <ul className="m-0 grid list-none gap-2 p-0">{others.map((row) => <Member key={JSON.stringify(row.member.identity)} row={row} machines={names} />)}</ul>}
    </section>
    <section className="grid min-w-0 gap-2 px-1">
      <h3 className="m-0 text-xs font-medium normal-case tracking-normal text-muted">{t('team-role-about')}</h3>
      {TEAM_ROLES.map((role) => <RoleAbout key={role} role={role} />)}
    </section>
  </div>;
}
