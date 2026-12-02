import { createContext, useContext, useState, type MouseEventHandler } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { EarlierChatPage } from '../net/chat';
import type { WorkspaceFiles } from '../net/files';
import type { CommitItem } from '../net/history';
import type { BoardTaskModel } from '../net/view';
import { EarlierChat } from './EarlierChat';
import { FilesDialog } from './FilesDialog';
import { HistoryDialog } from './HistoryDialog';
import { Button } from './kit';
import { Icon } from './Icon';
import type { TaskContextAction } from './boardTaskNavigation';

export const TaskAnchorAccess = createContext<{
  conversation: (node: string, agent: string, id: Uint8Array, before: number) => Promise<EarlierChatPage>;
  files: (agent: AgentTileModel) => WorkspaceFiles | undefined;
  history: (agent: AgentTileModel, head: string) => Promise<CommitItem[]>;
} | undefined>(undefined);

const ACTION_ICON = { conversation: 'chat', files: 'folder', history: 'history' } as const;
const ACTION_LABEL = { conversation: 'chat-log', files: 'console-files', history: 'console-history' } as const;

export function TaskContextButton({ action, onClick }: { action: TaskContextAction; onClick: MouseEventHandler<HTMLButtonElement> }) {
  const label = t(ACTION_LABEL[action]);
  return <Button variant="ghost" size="sm" className="size-8 p-0! pointer-coarse:size-11" aria-label={label} title={label} onClick={onClick}>
    <Icon name={ACTION_ICON[action]} className="size-4" />
  </Button>;
}

export function TaskAnchor({ context, task }: {
  context: NonNullable<BoardTaskModel['context']>;
  task: BoardTaskModel;
}) {
  const access = useContext(TaskAnchorAccess);
  const [detail, setDetail] = useState<{ action: 'conversation'; load: (before: number) => Promise<EarlierChatPage>; trigger: HTMLElement }
    | { action: 'files'; files: WorkspaceFiles; agent: AgentTileModel; trigger: HTMLElement }
    | { action: 'history'; load: () => Promise<CommitItem[]>; agent: AgentTileModel; trigger: HTMLElement }>();
  const anchor = context.anchor;
  if (!anchor) return null;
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
  return <>
    {access && context.online ? <>
      {context.conversation && anchor.conversationId && <TaskContextButton action="conversation" onClick={event => {
        const id = anchor.conversationId;
        if (!id) return;
        const local = context.agentId.slice(anchor.node.length + 1);
        setDetail({ action: 'conversation', trigger: event.currentTarget, load: before => access.conversation(anchor.node, local, id, before) });
      }} />}
      {anchor.workspaceRef && <TaskContextButton action="files" onClick={event => {
        const files = access.files(agent);
        if (files) setDetail({ action: 'files', files, agent, trigger: event.currentTarget });
      }} />}
      {anchor.workspaceRef && anchor.head && <TaskContextButton action="history" onClick={event => {
        setDetail({ action: 'history', agent, trigger: event.currentTarget, load: () => access.history(agent, anchor.head) });
      }} />}
    </> : <span className="text-caption text-muted">{unavailable}</span>}
    {detail?.action === 'conversation' && <EarlierChat title={t('board-anchor-conversation')} load={detail.load} trigger={detail.trigger} close={close} />}
    {detail?.action === 'files' && <FilesDialog agent={detail.agent} files={detail.files} onClose={close} returnFocus={detail.trigger} />}
    {detail?.action === 'history' && <HistoryDialog agent={detail.agent} load={detail.load} onClose={close} returnFocus={detail.trigger} unavailable={unavailable} />}
  </>;
}
