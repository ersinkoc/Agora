import { BoardTaskNavigation, currentTaskTarget, type TaskContextActions } from '../components/boardTaskNavigation';
import { useState, type ReactNode } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ApprovalModel, MachineModel } from '../net/view';
import { Icon } from '../components/Icon';
import { ThemePicker } from '../components/ThemePicker';
import { sameProject } from '../terminal/typingGrant';
import { PhoneMoreLink } from './PhoneFrame';
import type { PhoneDetailsTab } from './nav';
import { Details } from '../components/Inspector';
import { PhoneChat, usePhoneChatTitle } from './PhoneChat';
import { changedFolders } from '../net/paneTools';
import { PhoneUsage } from '../shell/places/usage';
import type { BoardModel, MessageModel } from '../net/view';
import type { BoardPage } from '../shell/projectPage';
import { PhoneShell } from './PhoneScreen';
import { PhoneBoard, PhoneProjectList } from './PhoneProjects';
import { ALL_BOARDS } from '../shell/place';

// The side panel's deep subjects as screens: Projects and Team chat from the bottom bar; Changes and Usage from More; the Clipboard from an
// agent's screen (S7a).
const DETAILS_LABEL: Record<PhoneDetailsTab, string> = { board: 'board-title', messages: 'ide-tab-messages', changes: 'ide-tab-changes', clipboard: 'clipboard-tab', usage: 'ide-tab-usage' };

// One of them on a phone: a screen with Back, as the theme editor. It draws what the side panel draws for that subject.
export function PhoneDetails({ tab, item, message, project, page, approvals = [], agents, machines, boards, messages, heldMessages, onOpen, onBack, onChat, onCommand, conversationAvailable, bottom }: {
  tab: PhoneDetailsTab;
  // t-6063: Team chat's folder (`#/messages/<folder>`), or none for its folders; `onChat` opens one; `heldMessages`: the longer history
  // the window's mailbox reads.
  item?: string;
  message?: string;
  // S7b (t-11055): the project and its tab the address names (`#/projects/<id>[/<tab>]`); none on `#/board`, which opens Tasks.
  project?: string;
  page?: BoardPage;
  // For a project's Overview: what waits for the person there.
  approvals?: readonly ApprovalModel[];
  heldMessages?: readonly MessageModel[];
  onChat?: (item: string, message?: string) => void;
  // t-4269, S7a: Projects and Team chat's folders are places of the bottom bar, so their screens keep it (PhoneBar); the others do not.
  bottom?: ReactNode;
  agents: readonly AgentTileModel[];
  // For Usage's glance at each machine's CPU, memory and disk.
  machines?: readonly MachineModel[];
  boards: readonly BoardModel[];
  messages: readonly MessageModel[];
  onOpen: (id: string) => void;
  onBack: () => void;
  // t-4501: Search (the command palette), in the Board tab's top bar as on the other tabs'.
  onCommand?: () => void;
  conversationAvailable?: boolean;
}) {
  // t-4361: the bottom bar's Board is a place, named as the bar names it, with no Back. t-4501 (R7-3, the round 6 close audit's gap 3):
  // its top bar is the other tabs' bar: the title, Search and the theme button.
  const chatMessages = heldMessages ?? messages;
  const chatTitle = usePhoneChatTitle(tab === 'messages' ? item : undefined, tab === 'messages' ? message : undefined, agents, chatMessages);
  const title = tab === 'messages' ? chatTitle.title : t(tab === 'board' ? 'shell-place-board' : DETAILS_LABEL[tab]);
  // S7a: Projects and Team chat's folders are places of the bottom bar (no Back); a folder and a message go back in Team chat, the
  // Clipboard to the agent it was opened from, Changes and Usage to More.
  // A project's head (t-16326): its board draws the list's arrow, its name and + into the bar.
  const [head, setHead] = useState<HTMLElement | null>(null);
  const projectPage = tab === 'board' && boards.length > 0 && project !== ALL_BOARDS;
  const place = (tab === 'board' || (tab === 'messages' && item === undefined)) && !!bottom;
  const backLabel = t(tab === 'changes' || tab === 'usage' ? 'phone-back-more' : tab !== 'messages' || item === undefined ? 'phone-back'
    : message !== undefined ? 'team-chat-back-list' : 'phone-back-chat');
  const taskNavigation: TaskContextActions = conversationAvailable ? {
    conversation: (target) => {
      if (!currentTaskTarget(boards, target, 'conversation')) return false;
      const agent = agents.find(a => a.id === target.agentId);
      if (agent?.terminal !== false || agent.closed || !agent.projectId || !sameProject(agent.projectId, target.projectId) || !agent.workspaceRef) return false;
      onOpen(agent.id);
      return true;
    },
  } : {};
  return (
    <PhoneShell label={title} focusScroll={tab === 'usage'} waitForView={tab !== 'clipboard'} bottom={bottom}
      top={<>
        {!place && <button type="button" className="phone-iconbtn" onClick={onBack} aria-label={backLabel} title={backLabel}><Icon name="chevron" className="size-5 rotate-180 rtl:rotate-0" /></button>}
        {tab === 'messages' && chatTitle.under !== undefined
          ? <div className="min-w-0 flex-1"><h1 className="phone-title" dir="auto">{title}</h1><span className="block truncate text-caption text-muted" data-phone-chat-folder>{chatTitle.under}</span></div>
          : projectPage ? <div ref={setHead} className="phone-project" data-phone-board-top="" />
          : <h1 className="phone-title">{title}</h1>}
        {place && onCommand && <button type="button" className="phone-iconbtn" onClick={onCommand} aria-label={t('phone-search')} title={t('phone-search')}><Icon name="search" className="size-5" /></button>}
        {/* A project's page leaves the room to its name: the theme is one press on, in ⋯. */}
        {place && !projectPage && <ThemePicker />}
        {place && <PhoneMoreLink />}
      </>}>
      <BoardTaskNavigation.Provider value={taskNavigation}>
      {tab === 'messages' && onChat ? <PhoneChat item={item} {...(message !== undefined ? { message } : {})} fleet={agents} messages={chatMessages} onFolder={onChat} onBack={onBack} onOpen={onOpen} />
        : tab === 'board' && boards.length > 0 && project === ALL_BOARDS ? <PhoneProjectList boards={boards} agents={agents} approvals={approvals} />
        : tab === 'board' && boards.length > 0 ? <PhoneBoard key={item} head={head} boards={boards} machines={machines ?? []} agents={agents} approvals={approvals} project={project} asked={page} onOpen={onOpen} openFlow={item === 'flow'} />
        : tab === 'usage' ? <div className="phone-details"><PhoneUsage fleet={agents} machines={machines ?? []} /></div>
        : <div className="phone-details"><Details tab={tab} fleet={agents} machines={machines} attention={[]} approvals={[]} changed={tab === 'changes' ? changedFolders(agents) : []} boards={boards} messages={messages} onOpen={onOpen} /></div>}
      </BoardTaskNavigation.Provider>
    </PhoneShell>
  );
}
