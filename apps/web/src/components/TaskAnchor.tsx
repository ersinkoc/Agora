import { createContext, useContext, useState, type ReactNode } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { EarlierChatPage } from '../net/chat';
import type { WorkspaceFiles } from '../net/files';
import type { CommitItem } from '../net/history';
import type { BoardTaskModel } from '../net/view';
import { EarlierChat } from './EarlierChat';
import { FilesDialog } from './FilesDialog';
import { HistoryDialog } from './HistoryDialog';
import type { MenuItem } from '../layout/Menu';
import type { TaskContextAction } from './boardTaskNavigation';

export const TaskAnchorAccess = createContext<{
  conversation: (node: string, agent: string, id: Uint8Array, before: number) => Promise<EarlierChatPage>;
  files: (agent: AgentTileModel) => WorkspaceFiles | undefined;
  history: (agent: AgentTileModel, head: string) => Promise<CommitItem[]>;
} | undefined>(undefined);

const ACTION_LABEL = { conversation: 'chat-log', files: 'console-files', history: 'console-history' } as const;

/** A recorded assignment's Conversation, Files and History (t-16326: in the card's ⋯, no longer a row of icons on it): the menu's items, and
 *  what the card draws for them: the dialog that is open, or that the recorded place cannot be reached. `trigger` gets the focus back. */
export function useTaskAnchor(task: BoardTaskModel, trigger: () => HTMLElement | null): { items: MenuItem[]; view: ReactNode } {

  const access = useContext(TaskAnchorAccess);
  const [detail, setDetail] = useState<{ action: 'conversation'; load: (before: number) => Promise<EarlierChatPage>; trigger: HTMLElement }
    | { action: 'files'; files: WorkspaceFiles; agent: AgentTileModel; trigger: HTMLElement }
    | { action: 'history'; load: () => Promise<CommitItem[]>; agent: AgentTileModel; trigger: HTMLElement }>();
  const context = task.context;
  const anchor = context?.anchor;
  if (!context || !anchor) return { items: [], view: null };
  const close = () => setDetail(undefined);
  const unavailable = t('board-anchor-unavailable');
  const agent: AgentTileModel = {
    id: context.agentId,
    name: task.title,
    machine: anchor.machine,
    workspace: context.path,
    branch: context.branch,
    workspaceRef: anchor.workspaceRef,
    accent: '',
    state: 'unknown',
    preview: '',
  };
  const reachable = !!access && context.online;
  const item = (action: TaskContextAction, open: (from: HTMLElement) => void): MenuItem => ({ label: t(ACTION_LABEL[action]), run: () => { const from = trigger(); if (from) open(from); } });
  const id = anchor.conversationId;
  const items = !reachable ? [] : [
    ...(context.conversation && id ? [item('conversation', from => {
      const local = context.agentId.slice(anchor.node.length + 1);
      setDetail({ action: 'conversation', trigger: from, load: before => access.conversation(anchor.node, local, id, before) });
    })] : []),
    ...(anchor.workspaceRef ? [item('files', from => {
      const files = access.files(agent);
      if (files) setDetail({ action: 'files', files, agent, trigger: from });
    })] : []),
    ...(anchor.workspaceRef && anchor.head ? [item('history', from => setDetail({ action: 'history', agent, trigger: from, load: () => access.history(agent, anchor.head) }))] : []),
  ];
  return { items, view: <>
    {!reachable && <span className="text-caption text-muted">{unavailable}</span>}
    {detail?.action === 'conversation' && <EarlierChat title={t('board-anchor-conversation')} load={detail.load} trigger={detail.trigger} close={close} />}
    {detail?.action === 'files' && <FilesDialog agent={detail.agent} files={detail.files} onClose={close} returnFocus={detail.trigger} />}
    {detail?.action === 'history' && <HistoryDialog agent={detail.agent} load={detail.load} onClose={close} returnFocus={detail.trigger} unavailable={unavailable} />}
  </> };
}
