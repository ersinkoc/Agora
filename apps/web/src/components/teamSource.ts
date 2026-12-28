import { createContext, useContext } from 'react';
import type { agora } from '../gen/agora.js';
import type { AgentTileModel } from '../model';
import type { CommandBody } from '../net/live';
import type { SharedSource } from '../net/share';
import type { TeamV } from '../net/team';
import type { GrantRequest } from '../net/teamGrant';
import type { TeamRefusals } from '../net/teamRefused';
import type { BoardModel } from '../net/view';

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
