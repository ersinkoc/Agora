// An agent's right-click menu (t-3729), the same on its row in the agent list, its tile on Home and its pane's header: Open, Open in new
// pane, Rename, Copy last reply, Resume or Start again (an agent that ended), Close agent (which asks first, as today), Show on board,
// Show machine. Each is also elsewhere: the row's own buttons and ⋯ menu, the palette, the board and the machines in the title bar. The
// window gives what it can do through `AgentMenuContext`; an action it does not give is left out of the menu.
import { createContext, useContext, type ReactNode } from 'react';
import { t } from '../i18n';
import type { AgentTileModel, ResumeAction } from '../model';
import { closeAsk, type CloseAsk } from '../net/closeAgent';
import { visible } from '../net/hidden';
import { lastReplyAsk } from '../net/lastReply';
import { contextMenu, openContextMenu } from '../layout/ContextMenu';
import type { MenuItem } from '../layout/Menu';
import { CloseAgentContext, LeaderActionContext } from './CloseAgent';
import { Mark } from './StateBadge';
import { LastReplyContext } from './LastReply';
import { askAgentLook } from './AgentLookChoice';

export interface AgentMenuActions {
  /** Shows the agent (as selecting it does). */
  open?: (id: string) => void;
  /** Shows the agent where what it asks can be answered: its conversation or its terminal, whatever view its pane was left on. */
  answer?: (id: string) => void;
  /** Shows the agent in a pane of its own beside the pane in focus. */
  openInNewPane?: (id: string) => void;
  /** Resumes or starts again an agent that ended. */
  restart?: (agent: AgentTileModel, action: ResumeAction) => void;
  /** Shows the task board. */
  showBoard?: () => void;
  /** Shows the agent's machine. */
  showMachine?: (agent: AgentTileModel) => void;
}
export const AgentMenuContext = createContext<AgentMenuActions>({});

export interface AgentMenuFacts {
  actions: AgentMenuActions;
  leader?: MenuItem;
  canClose: boolean; // the window can close agents (a hub and the right to)
  lastReply: boolean; // this agent's last reply can be read
  rename?: () => void;
  where: CloseAsk['where'];
  /** t-5511: the menu names its agent above its first row (its state dot and name), where the click that opened it may have been near
   *  another agent's (the 3D Office's scene and floor tags). */
  named?: boolean;
  /** The card's back (t-11470): the same actions as a panel. It leaves out Show on board and Show machine (a click away in the list's group
   *  head and the title bar) and takes no heading. */
  panel?: boolean;
}

/** What ended the agent offers to do again: resume it, start it again, or stop its old process first (as its row's button). */
export const restartOf = (a: AgentTileModel): ResumeAction | undefined =>
  a.interrupted ? (a.interrupted.stillRunning ? 'stop' : a.interrupted.resumable ? 'resume' : 'again') : a.closed && a.restartable?.resumable ? 'resume' : undefined;
const RESTART_LABEL: Record<ResumeAction, string> = { stop: 'action-stop-old', resume: 'action-resume', again: 'action-start-again' };

export function agentMenuItems(a: AgentTileModel, f: AgentMenuFacts): MenuItem[] {
  const { actions } = f;
  const restart = actions.restart && restartOf(a);
  const items: (MenuItem | false | undefined)[] = [
    actions.open && { label: t('agent-menu-open'), run: () => actions.open?.(a.id) },
    actions.openInNewPane && !a.closed && { label: t('agent-menu-open-new-pane'), run: () => actions.openInNewPane?.(a.id) },
    f.rename && { label: t('agent-rename-short'), icon: 'pencil', hint: 'F2', run: f.rename },
    { label: t('agent-look-choose'), icon: 'palette', run: () => askAgentLook(a) },
    f.lastReply && { label: t('last-reply-copy'), icon: 'copy', divider: true, run: () => lastReplyAsk.ask(a.id) },
    f.leader,
    restart && { label: t(RESTART_LABEL[restart]), divider: !f.lastReply, run: () => actions.restart?.(a, restart) },
    f.canClose && !a.closed && { label: t('close-agent'), icon: 'close', danger: true, hint: t('agent-menu-asks-first'), run: () => closeAsk.ask(a.id, f.where) },
    !f.panel && actions.showBoard && { label: t('agent-menu-show-board'), divider: true, run: () => actions.showBoard?.() },
    !f.panel && actions.showMachine && !!a.machineId && { label: t('agent-menu-show-machine', { machine: visible(a.machine) }), run: () => actions.showMachine?.(a) },
  ];
  const out = items.filter((x): x is MenuItem => !!x);
  // A divider never opens the list.
  if (out[0]?.divider) out[0] = { ...out[0], divider: false };
  if (f.named && out[0]) out[0] = { ...out[0], heading: a.name, headingLead: <span className={`state state--${a.state}`}><Mark state={a.state} /></span> };
  return out;
}

/** The right-click handlers for an agent in this part of the window: `menuFor(agent, rename?)` gives an element's handlers. */
export function useAgentMenu(where: CloseAsk['where'], named = false) {
  const leader = useContext(LeaderActionContext);
  const actions = useContext(AgentMenuContext);
  const canClose = !!useContext(CloseAgentContext);
  const lastReply = useContext(LastReplyContext);
  return (a: AgentTileModel, rename?: () => void) => contextMenu(t('agent-actions', { name: visible(a.name) }),
    () => agentMenuItems(a, { actions, leader: leader?.(a), canClose, lastReply: !!lastReply?.offered(a), where, named, ...(rename ? { rename } : {}) }));
}

/** The items of an agent's menu as a list, for the card's back: `itemsFor(agent, rename?)`. */
export function useAgentPanel(where: CloseAsk['where']) {
  const leader = useContext(LeaderActionContext);
  const actions = useContext(AgentMenuContext);
  const canClose = !!useContext(CloseAgentContext);
  const lastReply = useContext(LastReplyContext);
  return (a: AgentTileModel, rename?: () => void) =>
    agentMenuItems(a, { actions, leader: leader?.(a), canClose, lastReply: !!lastReply?.offered(a), where, panel: true, ...(rename ? { rename } : {}) });
}

/** Opens an agent's menu at a viewport point, for a part of the window that draws no element of its own for each agent: the 3D Office's
 *  canvas, where a right click on an agent's avatar opens it (t-5511). */
export function useAgentMenuAt(where: CloseAsk['where']) {
  const leader = useContext(LeaderActionContext);
  const actions = useContext(AgentMenuContext);
  const canClose = !!useContext(CloseAgentContext);
  const lastReply = useContext(LastReplyContext);
  return (a: AgentTileModel, x: number, y: number, opener: HTMLElement | null) => openContextMenu(t('agent-actions', { name: visible(a.name) }),
    agentMenuItems(a, { actions, leader: leader?.(a), canClose, lastReply: !!lastReply?.offered(a), where, named: true }), x, y, opener);
}

/** An area (a pane's header) whose right-click menu is its agent's. */
export function AgentMenuArea({ agent, where, className, title, children }: { agent: AgentTileModel; where: CloseAsk['where']; className?: string; title?: string; children: ReactNode }) {
  const menu = useAgentMenu(where)(agent);
  return <div className={className} title={title} {...menu}>{children}</div>;
}
