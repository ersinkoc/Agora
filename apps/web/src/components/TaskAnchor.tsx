import { createContext, useContext, useState } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { EarlierChatPage } from '../net/chat';
import type { WorkspaceFiles } from '../net/files';
import type { CommitItem } from '../net/history';
import type { BoardTaskModel } from '../net/view';
import { plain } from './boardColumns';
import { EarlierChat } from './EarlierChat';
import { FilesDialog } from './FilesDialog';
import { HistoryDialog } from './HistoryDialog';
import { Button } from './kit';

export const TaskAnchorAccess = createContext<{
  conversation: (node: string, agent: string, id: Uint8Array, before: number) => Promise<EarlierChatPage>;
  files: (agent: AgentTileModel) => WorkspaceFiles | undefined;
  history: (agent: AgentTileModel, head: string) => Promise<CommitItem[]>;
} | undefined>(undefined);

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
  return <div className="grid min-w-0 gap-1 text-xs text-muted">
    <dl className="m-0 grid min-w-0 gap-0.5">
      <dt>{t('board-anchor-machine')}</dt>
      <dd dir="auto" className="m-0 wrap-anywhere">{plain(anchor.machine, 120)}</dd>
      <dt>{t('board-card-workspace')}</dt>
      <dd dir="auto" className="m-0 font-mono wrap-anywhere">{context.path ? plain(context.path, 240) : unavailable}</dd>
      {context.branch && <>
        <dt>{t('board-card-branch')}</dt>
        <dd dir="auto" className="m-0 font-mono wrap-anywhere">{plain(context.branch, 120)}</dd>
      </>}
    </dl>
    {access && context.online ? <div className="flex flex-wrap gap-1">
      {context.conversation && anchor.conversationId && <Button variant="ghost" size="sm" className="min-h-11" onClick={event => {
        const id = anchor.conversationId;
        if (!id) return;
        const local = context.agentId.slice(anchor.node.length + 1);
        setDetail({ action: 'conversation', trigger: event.currentTarget, load: before => access.conversation(anchor.node, local, id, before) });
      }}>{t('chat-log')}</Button>}
      {anchor.workspaceRef && <Button variant="ghost" size="sm" className="min-h-11" onClick={event => {
        const files = access.files(agent);
        if (files) setDetail({ action: 'files', files, agent, trigger: event.currentTarget });
      }}>{t('console-files')}</Button>}
      {anchor.workspaceRef && anchor.head && <Button variant="ghost" size="sm" className="min-h-11" onClick={event => {
        setDetail({ action: 'history', agent, trigger: event.currentTarget, load: () => access.history(agent, anchor.head) });
      }}>{t('console-history')}</Button>}
    </div> : <span>{unavailable}</span>}
    {detail?.action === 'conversation' && <EarlierChat title={t('board-anchor-conversation')} load={detail.load} trigger={detail.trigger} close={close} />}
    {detail?.action === 'files' && <FilesDialog agent={detail.agent} files={detail.files} onClose={close} returnFocus={detail.trigger} />}
    {detail?.action === 'history' && <HistoryDialog agent={detail.agent} load={detail.load} onClose={close} returnFocus={detail.trigger} unavailable={unavailable} />}
  </div>;
}
