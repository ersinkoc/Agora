// t-6063: Team chat on a phone is the window's mailbox (t-5993) as a stack. `#/messages` lists the folders, rooms and direct threads
// (the window's second area); `#/messages/<folder>` is that folder's mailbox, whose list stacks to one message as the window's does
// when it is narrow; `#/messages/<folder>/<message>` is that message, so the phone's back returns to the list. The phone's top bar names
// the screen and goes back, so the mailbox leaves out its own title and Back.
import { useContext, useEffect, useMemo } from 'react';
import type { AgentTileModel } from '../model';
import { HELD_MESSAGES, type MessageModel } from '../net/view';
import { writeAddress } from '../shell/nav';
import { chatHash, phoneScreen } from './nav';
import { messageKeys, TeamChatMailbox, upgradeMessageKey } from '../components/TeamChatMailbox';
import { ChannelNotices, fromLabel } from '../components/TeamChat';
import { ChatFolders, chatFolderView } from '../shell/ChatPlace';
import { useMineVersion } from '../net/teamChatPost';
import { Everyone, EveryoneRoom } from '../components/EveryoneRoom';
import { t } from '../i18n';

/** The phone's Team chat screen title: Team chat on the folders, the folder's own name on a folder, and on a message its sender with the
 * folder as a small line under it (agent-224's review, so the screen says where it is). */
export function usePhoneChatTitle(item: string | undefined, message: string | undefined, fleet: readonly AgentTileModel[], messages: readonly MessageModel[]): { title: string; under?: string } {
  const notices = useContext(ChannelNotices);
  const mineV = useMineVersion();
  return useMemo(() => {
    if (item === 'everyone') return { title: t('everyone-room') };
    if (item === undefined) return { title: t('ide-tab-messages') };
    const view = chatFolderView(item, fleet, messages, notices);
    const keys = messageKeys(view.shown);
    const open = message === undefined ? undefined : view.shown.find((m) => keys.get(m) === message);
    return open ? { title: fromLabel(open), under: view.title } : { title: view.title };
  }, [item, message, fleet, messages, notices, mineV]); // eslint-disable-line react-hooks/exhaustive-deps
}

export function PhoneChat({ item, message, fleet, messages, onFolder, onBack, onOpen }: {
  item: string | undefined;
  /** The open message's key (`#/messages/<folder>/<message>`), or none: the folder's list. */
  message?: string;
  fleet: readonly AgentTileModel[];
  messages: readonly MessageModel[];
  /** Opens a folder, or a message in it. */
  onFolder: (item: string, message?: string) => void;
  /** Leaves the open message for its folder's list (the mailbox's Archive), as the bar's Back does. */
  onBack: () => void;
  onOpen: (id: string) => void;
}) {
  const notices = useContext(ChannelNotices);
  const now = Date.now();
  // t-6367: "To me" and "From me" follow who this window learns it is.
  const mineV = useMineVersion();
  const view = useMemo(() => (item === undefined ? undefined : chatFolderView(item, fleet, messages, notices)), [item, fleet, messages, notices, mineV]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (!view || !item || !message) return;
    const key = upgradeMessageKey(view.shown, message);
    if (!key) return;
    // The folder may have loaded after the person already navigated away.
    const current = phoneScreen(window.location.hash);
    if (current.kind === 'details' && current.tab === 'messages' && current.item === item && current.message === message) {
      writeAddress(chatHash(item, key), true);
    }
  }, [view, item, message]);
  const everyone = useContext(Everyone);
  if (item === 'everyone') return everyone ? <EveryoneRoom access={everyone} phone /> : <p className="p-3 text-muted">{t('everyone-unavailable')}</p>;
  if (!view) {
    return <div className="phone-chat phone-chat--folders" data-phone-chat="folders">
      <ChatFolders fleet={fleet} messages={messages} now={now} marked={false} explainEmpty={!messages.length && !notices.length} pick={(key) => onFolder(key ?? 'all')} />
    </div>;
  }
  return <div className="phone-chat" data-phone-chat="folder">
    <TeamChatMailbox messages={view.shown} notices={view.shownNotices} fleet={fleet} now={now} title={view.title} facts={view.facts}
      folderKey={view.folderKey} {...(view.roomProjectId ? { roomProjectId: view.roomProjectId } : {})} machineTags={view.machineTags}
      hideComposer={view.hideComposer} titled={false} foldComposer {...(messages.length >= HELD_MESSAGES ? { oldest: HELD_MESSAGES } : {})} onOpenAgent={onOpen}
      open={{ key: message, onOpen: (key) => (key === undefined ? onBack() : onFolder(item as string, key)) }} />
  </div>;
}
