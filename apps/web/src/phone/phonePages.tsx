// Which screen a phone shows (App.tsx): a subject's own screen, the 3D Office, a preview, the open agent, else Home with its lists.
import type { ComponentProps, ReactNode, RefObject } from 'react';
import type { useDemo } from '../demoData';
import { demoFilesOf, demoLoadDiff } from '../demoWindow';
import type { AgentTileModel } from '../model';
import type { hubConnection } from '../net/session';
import type { Live, LinkState } from '../net/live';
import { HELD_MESSAGES, machines, recentMessages, type BoardModel, type MachineModel, type View } from '../net/view';
import { PhoneAgent, PhoneDetails, PhoneHome, PhoneOffice, PhonePreview, PhoneReview } from './DeferredPhone';
import { PHONE_DETAILS, backOf, chatHash, type PhoneDetailsTab, type PhoneScreen, type Trail } from './nav';

type Home = ComponentProps<typeof PhoneHome>;
type Agent = ComponentProps<typeof PhoneAgent>;
type Office = ComponentProps<typeof PhoneOffice>;

/** What the window has for the phone's screens, by the names it has there. */
export interface PhonePages {
  screenNow: PhoneScreen;
  phonePlace: string | undefined;
  phoneDetails: PhoneDetailsTab | undefined;
  phoneOffice: boolean;
  phoneFlatMap: boolean;
  phonePreview: boolean;
  current: string | undefined;
  hash: string;
  hub: ReturnType<typeof hubConnection>;
  api: Live | undefined;
  live: View | undefined;
  demo: ReturnType<typeof useDemo>;
  link: LinkState;
  initialConnection: 'connecting' | 'offline' | undefined;
  changes: boolean;
  agents: readonly AgentTileModel[];
  selectedAgent: AgentTileModel | undefined;
  shownDemoMachines: MachineModel[];
  boardList: readonly BoardModel[];
  approvalsNow: Agent['approvals'];
  locations: Office['state']['locations'];
  noticeShown: string | undefined;
  untrustedOn: Agent['untrusted'];
  terminal: Agent['source'];
  fullChat: Agent['chatSource'];
  previews: Agent['previews'];
  startWindow: Home['start'];
  pairing: { ui?: Home['pairing']; owner?: string };
  go: (hash: string) => void;
  open: (id: string) => void;
  openPalette: () => void;
  openStart: () => void;
  openPhonePreview: () => void;
  lockNow: () => void;
  answerRequest: Agent['onResolve'];
  sendPrompt: Agent['sendPrompt'];
  chooseOption: Agent['chooseOption'];
  loadDiff: Agent['loadDiff'];
  loadHistory: Office['loadHistory'];
  filesOf: Agent['filesOf'];
  helperGrants: Agent['helperGrants'];
  revokeGrant: Agent['revokeGrant'];
  resumeAgent: Agent['onResume'];
  trail: RefObject<Trail>;
  previewFrom: RefObject<{ hash: string; node?: string }>;
  clipboardFrom: RefObject<string | undefined>;
}

export function phonePages({ screenNow, phonePlace, phoneDetails, phoneOffice, phoneFlatMap, phonePreview, current, hash, hub, api, live, demo, link, initialConnection, changes, agents, selectedAgent, shownDemoMachines, boardList, approvalsNow, locations, noticeShown, untrustedOn, terminal, fullChat, previews, startWindow, pairing, go, open, openPalette, openStart, openPhonePreview, lockNow, answerRequest, sendPrompt, chooseOption, loadDiff, loadHistory, filesOf, helperGrants, revokeGrant, resumeAgent, trail, previewFrom, clipboardFrom }: PhonePages): ReactNode {
  if (phoneDetails) return <PhoneDetails conversationAvailable={!!api && link === 'live'} tab={phoneDetails} onCommand={openPalette} agents={agents} machines={live ? machines(live) : shownDemoMachines} boards={boardList} messages={live ? recentMessages(live, undefined, agents) : hub ? [] : demo?.demoMessages ?? []} onOpen={open} onBack={() => go(phoneDetails === 'clipboard' && clipboardFrom.current ? clipboardFrom.current : backOf(screenNow) ?? '#/')}
    {...(screenNow.kind === 'details' && screenNow.item !== undefined ? { item: screenNow.item } : {})}
    {...(screenNow.kind === 'details' && screenNow.message !== undefined ? { message: screenNow.message } : {})} onChat={(item, message) => go(chatHash(item, message))}
    {...(screenNow.kind === 'details' && screenNow.project !== undefined ? { project: screenNow.project } : {})}
    {...(screenNow.kind === 'details' && screenNow.page !== undefined ? { page: screenNow.page } : {})} approvals={approvalsNow}
    heldMessages={live ? recentMessages(live, HELD_MESSAGES, agents) : hub ? [] : demo?.demoMessages ?? []}
    // t-4269, S7a (t-11055): Projects and Team chat's folders are places of the phone's bottom bar.
    bottom={phonePlace === 'projects' || phonePlace === 'chat'} />;
  if (phoneOffice) return <PhoneOffice key={phoneFlatMap ? 'flat' : 'office'} flat={phoneFlatMap} onBack={() => go(phoneFlatMap ? trail.current.mapFrom ?? '#/machines' : backOf(screenNow) ?? '#/')} loadHistory={hub && api ? loadHistory : undefined} state={{
    fleet: agents, machines: live ? machines(live) : shownDemoMachines, approvals: approvalsNow, boards: boardList,
    messages: live ? recentMessages(live, undefined, agents) : hub ? [] : demo?.demoMessages ?? [], link: hub ? link : 'live', locations, notice: noticeShown,
  }} />;
  if (phonePreview) return <PhonePreview onBack={() => go(previewFrom.current.hash)} previews={previews} machines={live ? machines(live) : shownDemoMachines} agents={agents} preferredNode={previewFrom.current.node} />;
  if (current !== undefined) return <PhoneAgent agent={selectedAgent} watching={!changes} guest={pairing.owner === 'no'} agents={agents} approvals={approvalsNow} boards={boardList} loadDiff={hub && api ? loadDiff : !hub ? demoLoadDiff : undefined} filesOf={hub && api ? filesOf : !hub ? demoFilesOf : undefined} machines={live ? machines(live) : shownDemoMachines} onResolve={answerRequest} untrusted={untrustedOn} notice={noticeShown}
    source={terminal} chatSource={fullChat} sendPrompt={hub && api && changes ? sendPrompt : undefined} chooseOption={hub && api && changes ? chooseOption : undefined} link={hub ? link : 'live'} onOpen={open} onBack={() => go('#/')}
    helperGrants={hub && api ? helperGrants : undefined} revokeGrant={hub && api && changes ? revokeGrant : undefined}
    onResume={hub && api && changes ? resumeAgent : (!hub && import.meta.env.DEV ? async () => undefined : undefined)}
    {...(previews ? { previews, onPreview: openPhonePreview } : {})}
    onClipboard={() => { clipboardFrom.current = hash; go(PHONE_DETAILS.clipboard); }} />;
  if (screenNow.kind === 'review') return <PhoneReview id={screenNow.id} boards={boardList} link={hub ? initialConnection ?? link : 'live'} />;
  return <PhoneHome view={screenNow.kind === 'needs' || screenNow.kind === 'agents' || screenNow.kind === 'more' ? screenNow.kind : 'home'} agents={agents} machines={live ? machines(live) : shownDemoMachines} approvals={approvalsNow} boards={boardList} onResolve={answerRequest} untrusted={untrustedOn} notice={noticeShown}
    link={hub ? initialConnection ?? link : 'live'} onOpen={open} onCommand={openPalette} onLock={hub ? lockNow : undefined} onPreview={previews ? openPhonePreview : undefined} previewUnseen={!!previews?.state.unseen} start={startWindow} pairing={pairing.ui} guest={pairing.owner === 'no'} watching={!changes}
    onStart={hub && api && live && changes ? () => openStart() : (!hub && import.meta.env.DEV ? () => openStart() : undefined)}
    onResume={hub && api && changes ? resumeAgent : (!hub && import.meta.env.DEV ? async () => undefined : undefined)} />;
}
