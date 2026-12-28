// What the window hands to the projects' pages (the board, its tasks, settings and GitHub), apart from the pages themselves: those are a
// part of their own (`shell/DeferredBoard.tsx`, t-15604), so the window must not load them to offer it.
import { createContext } from 'react';
import type { agora } from '../gen/agora.js';
import type { Device } from '../net/approval';
import type { BoardEditApi } from '../net/boardEdit';
import type { BoardNoticeApi, BoardRecoverApi } from '../net/boardRecover';
import type { CommandBody } from '../net/live';
import type { NoticeSettings } from '../net/notices';
import type { PickupSettings } from '../net/pickup';
import type { BoardModel, MachineModel } from '../net/view';

export const BoardEditContext = createContext<BoardEditApi | undefined>(undefined);

/** t-16175: the boards the window holds, for a place deep in it that offers their cards (an empty conversation). */
export const WindowBoardsContext = createContext<readonly BoardModel[] | undefined>(undefined);

/** F518994: while the window's link is away, the last live edits in their away form (`awayBoardEdit`), for an open dialog alone: the
 *  board's buttons read BoardEditContext and stay as they are while away. */
export const BoardEditAwayContext = createContext<BoardEditApi | undefined>(undefined);

/** ADR-0039 Amendment E: given only to the window of the owner of the whole hub, while the hub offers `board.recover.v1`. */
export const BoardRecoverContext = createContext<BoardRecoverApi | undefined>(undefined);

/** ADR-0039 Amendment F: given to the window of a member, a viewer or a scoped owner, while the hub offers `board.recover.notice.v1`. */
export const BoardNoticeContext = createContext<BoardNoticeApi | undefined>(undefined);

/**
 * ADR-0131: what the owner's window offers for automatic pickup. `machines` are the machines that have the project, `kinds` the agent
 * kinds the window has seen in it; `save` and `mark` are left out while the link is not live. Given only to the owner's window.
 */
export interface BoardPickupApi {
  machines: (projectId: string) => readonly { id: string; name: string }[];
  kinds: (projectId: string) => readonly string[];
  read: (projectId: string) => Promise<PickupSettings>;
  save?: (projectId: string, next: Pick<PickupSettings, 'enabled' | 'nodeIds' | 'agentKinds'>) => Promise<PickupSettings>;
  mark?: (projectId: string, taskId: string, eligible: boolean) => Promise<void>;
}
export const BoardPickupContext = createContext<BoardPickupApi | undefined>(undefined);

/**
 * ADR-0130 Amendment A: what the owner's window offers for a project's channel notices. `channels` are the project's existing channels
 * (the `#name`s its agents wrote to in recent Team chat); `save` is left out while the link is not live. Given only to the owner's
 * window (the hub answers these commands to the owner alone in this step).
 */
export interface BoardNoticesApi {
  channels: (projectId: string) => readonly string[];
  read: (projectId: string) => Promise<NoticeSettings>;
  save?: (projectId: string, read: NoticeSettings, channel: string, dispatcher?: boolean) => Promise<NoticeSettings>;
}
export const BoardNoticesContext = createContext<BoardNoticesApi | undefined>(undefined);

export interface BoardReviewSwitchApi {
  /** Turns the project's Review on or off; rejects with the hub's refusal. Left out while the link is not live. */
  set?: (projectId: string, enabled: boolean) => Promise<void>;
}
export const BoardReviewSwitchContext = createContext<BoardReviewSwitchApi | undefined>(undefined);

export const AcknowledgeHandoffContext = createContext<((id: string) => Promise<void>) | undefined>(undefined);

export const ProjectGitHubContext = createContext<{
  command: (node: string, body: CommandBody) => Promise<agora.v1.CommandOk.$Properties>;
  live: boolean;
  device?: Device;
  /** ADR-0172 (t-6009): the window's machines, for the binding's machine name and the owner's connect. */
  machines?: readonly MachineModel[];
  /** The window may offer the connect (the owner's; the hub still checks it is the owner of the whole hub). */
  owner?: boolean;
} | undefined>(undefined);
