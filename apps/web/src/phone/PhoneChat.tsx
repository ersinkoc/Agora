// t-6063: Team chat on a phone is the window's mailbox (t-5993) as a stack. `#/messages` lists the folders, rooms and direct threads
// (the window's second area); `#/messages/<folder>` is that folder's mailbox, whose list stacks to one message as the window's does
// when it is narrow. The phone's top bar names the screen, so the mailbox leaves out its own title.
import { useContext, useMemo } from 'react';
import type { AgentTileModel } from '../model';
import type { MessageModel } from '../net/view';
import { ChannelNotices } from '../components/TeamChat';
import { TeamChatMailbox } from '../components/TeamChatMailbox';
import { ChatFolders, chatFolderView } from '../shell/ChatPlace';
import { t } from '../i18n';

/** The phone's Team chat screen title: Team chat on the folders, else the folder's own name. */
export function usePhoneChatTitle(item: string | undefined, fleet: readonly AgentTileModel[], messages: readonly MessageModel[]): string {
  const notices = useContext(ChannelNotices);
  return useMemo(() => (item === undefined ? t('ide-tab-messages') : chatFolderView(item, fleet, messages, notices).title), [item, fleet, messages, notices]);
}

export function PhoneChat({ item, fleet, messages, onFolder, onOpen }: {
  item: string | undefined;
  fleet: readonly AgentTileModel[];
  messages: readonly MessageModel[];
  /** Opens a folder (`undefined`: All messages). */
  onFolder: (item: string) => void;
  onOpen: (id: string) => void;
}) {
  const notices = useContext(ChannelNotices);
  const now = Date.now();
  const view = useMemo(() => (item === undefined ? undefined : chatFolderView(item, fleet, messages, notices)), [item, fleet, messages, notices]);
  if (!view) {
    return <div className="phone-chat phone-chat--folders" data-phone-chat="folders">
      <ChatFolders fleet={fleet} messages={messages} now={now} marked={false} pick={(key) => onFolder(key ?? 'all')} />
    </div>;
  }
  return <div className="phone-chat" data-phone-chat="folder">
    <TeamChatMailbox messages={view.shown} notices={view.shownNotices} fleet={fleet} now={now} title={view.title} facts={view.facts}
      folderKey={view.folderKey} {...(view.roomProjectId ? { roomProjectId: view.roomProjectId } : {})} machineTags={view.machineTags}
      hideComposer={view.hideComposer} titled={false} onOpenAgent={onOpen} />
  </div>;
}
