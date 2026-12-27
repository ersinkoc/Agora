import { TaskAnchorAccess } from './components/TaskAnchor';
import { UpdateAllAgentsButton, type AgentUpdates } from './components/MachineAgentUpdates';
import { BoardReviewContext } from './components/BoardReview';
import { authorizeLocalReview } from './net/localReview';
import { manualAddress } from './net/manualLink';
import { ProjectGitHubContext } from './components/ProjectGitHub';
import { GalleryRoute } from './GalleryRoute';
import { ShowAcceptedTasks } from './components/SharedBoards';
import { AcknowledgeHandoffContext } from './components/BoardHandoffs';
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type ComponentProps } from 'react';
import { ClipboardDialog } from './components/ClipboardDialog';
import { ClipboardShare, fitsClipboardText } from './components/clipboardShare';
import type { ClipboardText } from './net/clipboardCrypto';
import { readClipboardDeviceKey } from './net/clipboardDevice';
import { focusedClipboardTarget } from './net/clipboardTarget';
import { clipboardTransport } from './net/clipboardTransport';
import { copyHistory } from './net/copyHistory';
import { sharedClipboard } from './net/sharedClipboard';
import { useOwnFrame, WindowFrame } from './net/desktopFrame';
import { approvalName } from './net/approvalText';
import { CommandPalette, paletteAgent, type PaletteItem } from './components/CommandPalette';
import { settingsPaletteEntries, settingsSelection } from './settings/search';
import { ContextMenuHost } from './layout/ContextMenu';
import { ColourDialogHost } from './components/ColourChoice';
import { useAgentNamesVersion, withOwnNames } from './net/agentNames';
import { DemoNavigation, useDemoNavigation } from './demoNavigation';
import { demoData, loadedDemo, useDemo } from './demoData';
import { QuotaProvider } from './components/Quota';
import { DefaultLoginAccess, type LoginMachine } from './components/DefaultLogins';
import { demoDiff, demoFiles } from './demoWorkspace';
import { chooseLanguage, getLanguage, subscribeLanguage, t } from './i18n';
import { nextNeedingMe, type AgentTileModel, type ResumeAction } from './model';
import { diffSource, type DiffSource } from './net/diff';
import { usePairing } from './net/usePairing';
import { mayChange, ownsMachines, type PersonRole } from './net/role';
import { JobActionsContext, type JobActions } from './components/jobActions';
import { preloadMachineJobs } from './components/DeferredMachineJobs';
import { JOB_CAPABILITY, jobIdBytes } from './net/jobs';
import { PairRequest } from './components/PairRequest';
import { InitialConnection, WindowCutOff } from './net/agentLife';
import { CommandError, connectLive, type CommandBody, type Live, type LinkState } from './net/live';
import { attachOpenChanges } from './net/openChanges';
import { GrantDialog } from './components/GrantDialog';
import { signGrant, type GrantAsk } from './net/grant';
import { MachineTypingContext, TypingGrantsContext, TypingOkContext, TypingOwnerContext, type GiveTypingOk, type MachineTypingSeen, type TypingGrants } from './terminal/typingOk';
import { GrantReads, foldProjectId, grantsChanged, onGrantsChanged, ownLost, sameProject, type LostGrant } from './terminal/typingGrant';
import { AGENT_ATTACH_CAPABILITY, ComposerImagesContext, PaneImagesContext, composerImagesFor, paneImagesFor, type ComposerImagesLookup, type PaneImagesLookup } from './terminal/paneImages';
import { pasteKinds } from './net/pasteKinds';
import { forgetSigned, signRecorded, signedAs } from './terminal/signedHere';
import { TypingRestoreCard } from './terminal/TypingRestoreCard';
import { useGrantRereads } from './terminal/TypingGrantChip';
import { useGrantFlow } from './net/useGrantFlow';
import type { TerminalSource } from './terminal/source';
import { parentPath, restartDigest, signDirectory, signWorkspacesClean, STOP_LEFT_IT, type DirectoryInfo, type DirectoryListing } from './net/directory';
import { CloneBoard, signFolderCreate, signRepoClone, type FolderActions } from './net/repoClone';
import { demoFolderActions, withFolderActions } from './demoClone';
import { canCleanSelected, outcomesOf, selectedFolders, workspacesOf } from './net/workspaces';
import { packagesOf, planOf, signInstall } from './net/agentInstall';
import { settleInstalls, startInstall } from './net/installing';
import { forgetSession } from './net/sessionMemory';
import type { InstallActions } from './components/AgentInstall';
import type { SelfUpdateActions } from './components/AgentSelfUpdate';
import { planOf as selfUpdatePlanOf, planHolds as selfUpdatePlanHolds, signSelfUpdate } from './net/agentSelfUpdate';
import type { WorkspaceActions } from './components/WorkspaceCleanup';
import { StartAgent, readyName, type KindChoice } from './components/StartAgent';
import { ApprovalTrustProvider, MemberStartTrust, type TrustHintProps } from './components/TrustHint';
import { defaultPreset, presetStore, type ReadyPreset } from './readyAgent/presets';
import { loadAddress, useBackCloses } from './net/backCloses';
import { answerLost } from './net/requestKey';
import { forgetMissingInstructions, onInstructionDue, firstFailure, type FirstResult, readyStarted, settleInstruction, takeDue, type FirstMessage } from './readyAgent/instruction';
import { quotaObs, approvalList, boards, costByProject, projectBoard, projectChoices, projectChannels, projectLocations, recentMessages, HELD_MESSAGES, machines, machinesOnline, shown, tiles, type ApprovalModel, type MachineModel, type View } from './net/view';
import { signUpdate, type UpdateActions } from './net/nodeUpdate';
import { CHANGE_WAIT_LONGER, newPauseId, PAUSE_WAIT_MS, signPause, signPauseResume } from './net/agentsPause';
import { PauseAccess, type PauseActions } from './components/PauseAgents';
import { HUB_RESTART_PLAIN_CAPABILITY, signRestart } from './net/nodeRestart';
import { signRemoteAccess } from './net/remoteAccess';
import { demoEverything, demoEverythingActions, demoHubRelease, demoRelease, demoUpdate, demoUpdateActions, withDemoUpdates } from './demoUpdate';
import { answeredKey, approvalNotice, stillUntrusted, untrustedAnswer, type UntrustedAnswer, indexedDbStore, isUntrustedRefusal, noticeOver, noticeWords, NO_REMOTE_GRANT, signApproval, signRemoteStart, signStart, thisDevice, newDevice, toHex, type Device, type Notice, type RemoteGrantChoice } from './net/approval';
import { answerFields, answerPlan } from './net/always';
import type { StartChoice } from './components/StartApproval';
import { forgetSkipAnswer, forgetSkipCapable, isSkipCapable, recordSkipAnswer, signSkip, SKIP_ACTION } from './net/skipApproval';
import type { HelperGrant } from './components/HelperGrants';
import { addPasskey, passkeysSupported } from './net/passkey';
import { endOwnSession, endSession, forgetToken, hubConnection, listSessions, setPassword } from './net/session';
import { useSignInFlow } from './net/useSignInFlow';
import { setIdleMinutes, useIdleMinutes, watchIdle } from './net/idle';
import { ScreenPasswordSettings } from './components/Locks';
import { PublicNames, SignedInSettings } from './components/SignedIn';
import { ReachSettings } from './components/ReachSettings';
import type { SendProxy } from './components/ReachProxy';
import { loadReach, openAddress } from './net/hubReach';
import { Console, type ConsoleProject } from './components/Console';
import type { SettingsHost, ShellHost } from './shell/place';
import { NetworkView } from './components/NetworkView';
import { shownBoard } from './shell/places';
import { settingsTarget } from './shell/places/settings/sections';
import { chatLine, type ChatSource } from './net/chat';
import { commitsOf, type CommitItem } from './net/history';
import type { WorkspaceFiles } from './net/files';
import { demoSource } from './terminal/source';
import { AuditPage, DevicePage, Focus, MachinesPage, SignInPage, demoAgentUpdates, useDemoAgentUpdates, withAgentUpdates, type MyDevice } from './screens';
import { removalResult, type Removal } from './pages/deviceRemoval';
import { browserName, canBeApprovedOn, deviceLabel, fingerprint, fromHex, removeFailure, signAsk, signEndorsement, signRegistration, signRevocation, trustedBy, updateDirectory, waitingForApproval, watchDirectory, type DeviceDirectory, type DeviceInfo } from './net/devices';
import { DeviceRequest } from './components/DeviceRequest';
import { SignInRequest } from './components/SignInRequest';
import { hubNow } from './net/hubClock';
import { HubRecordCard } from './components/HubRecordCard';
import { hubRecordFailureKey, recordToOffer, signHubRecord, type HubRecord } from './net/hubRecord';
import { useRegisterTakeOver } from './net/standbyGrant';
import { useRegisterStartGrants } from './net/startGrant';
import { AUTO_TAKEOVER_CAPABILITY, useRegisterAutoTakeover } from './net/autoTakeover';
import { QUOTA_SHARE_CAPABILITY, useRegisterProjectQuota } from './net/projectQuota';
import { HUB_RELEASES_CHECK_CAPABILITY, hubReleaseAccess, releaseShownInline, setHubRelease, useRegisterHubRelease } from './net/hubRelease';
import { HUB_RESTART_CAPABILITY } from './net/updateEverything';
import { QUOTA_VIEW_CAPABILITY, useRegisterQuotaView } from './net/quotaView';
import { Everyone } from './components/EveryoneRoom';
import { canMessageEveryone, everyonePost, type EveryoneAccess } from './net/everyone';
import { setMyPersonId, setTeamChatPostAccess, TEAM_CHAT_POST_CAPABILITY, useRegisterTeamChatPost } from './net/teamChatPost';
// t-13718: one computer tells once; its windows are told apart by the hub and the person signed in (net/tellOnce.ts).
import { setTellActive, setTellScope, tellScope } from './net/tellOnce';
import { canSignIn, opensSignInCard, SIGN_IN_CARD, signSignIn, type PendingSignIn, type SignInMethodV } from './net/signIn';
import { boardKey, num } from './net/view';
import { openFoundTask, taskRefLookup, tasksByNumber } from './net/paletteTasks';
import { TaskRefContext } from './components/TaskRef';
import { plainText, runsAs, validProvider } from './net/agentKinds';
import { loadAudit } from './net/audit';
import { agentTarget } from './components/sessionChoice';
import { ChatActionsContext, type ChatActions, type PromptResult } from './components/chatActions';
import { CloseAgentContext, RestartAgentContext, type RestartAgent } from './components/CloseAgent';
import { heldSession, restartPlan, type RestartPlan } from './net/restartAgent';
import { closeAsk, NOT_SENT } from './net/closeAgent';
import { LastReplyContext, LastReplyDialog, type LastReplyAccess } from './components/LastReply';
import { lastReplyAsk, offersLastReply } from './net/lastReply';
import { offersTranscript, TranscriptContext } from './net/transcriptView';
import { pageChat } from './net/agentSurface';
import { canStartFor, forgetGiveSupport, forgetOffline, givableTasks, giveAsk, giveTask, noteCapabilities, tasksForAgent, useGiveAsk, useGiveSupport } from './net/give';
import { GiveContext, GiveDialog, type GiveApi } from './components/GiveTask';
import { plainProse } from './components/boardColumns';
import { failure, type ActionResult } from './net/refusal';
import { refusalCode, startRefusalKey, type StartRefused } from './net/startRefusal';
import { refusalOf, stringParams, type Refusal } from './net/errorText';
import { accountRefusal, accountsOf, rememberAccounts, setAccountResolver, type AccountRow } from './net/accounts';
import { sessionsOf, type SessionRow } from './net/sessions';
import { useUsageReport } from './net/useUsage';
import { flowRows, noticeRows, personalRows, readNoticeSettings, saveNoticeChannel, useProjectNotices, usePersonalNotices } from './net/notices';
import { BoardNoticesContext, type BoardNoticesApi } from './components/BoardNotices';
import { BoardReviewSwitchContext, type BoardReviewSwitchApi } from './components/BoardReviewSwitch';
import { REVIEW_SET_CAPABILITY, setReview } from './net/reviewSet';
import { BoardPickupContext, type BoardPickupApi } from './components/BoardPickup';
import { BoardEditAwayContext, BoardEditContext } from './components/BoardTaskDetails';
import { BOARD_FINISH_CAPABILITY, BOARD_FINISH_SIGNED_CAPABILITY, BOARD_HISTORY_CAPABILITY, BOARD_REVIEW_DEPS_CAPABILITY, BOARD_STAGE_CAPABILITY, TASK_READ_LOCAL_CAPABILITY, awayBoardEdit, boardEditApi, machineBoardEditApi } from './net/boardEdit';
import { useHeldOverLink } from './net/overLink';
import { BoardNoticeContext, BoardRecoverContext } from './components/BoardRecover';
import { boardNoticeApi, boardRecoverApi } from './net/boardRecover';
import { markPickup, readPickup, savePickup } from './net/pickup';
import { ChannelNotices } from './components/TeamChat';
import { FlowEnds, useFlowEnds, type FlowEndsUi } from './components/FlowEndCard';
import { GiveNotices, type GiveNoticesUi } from './components/GiveRefusedCard';
import { useGiveNotices } from './components/useGiveNotices';
import { dismissGiveRefusal } from './net/giveRefused';
import { catalogAskFor, setCatalogSource } from './themes/catalog';
import { promptLaunch, sharedSourceFor, type PromptSelection } from './net/share';
import { useKnownKinds } from './app/useKnownKinds';
import { usePreviews } from './app/usePreviews';
import { publishMoreNews } from './phone/moreNews';
import type { OpenUrlOffer } from './net/openUrl';
import { BOUND_PREVIEW_FEEDBACK } from './net/previewFeedback';
import { floatingPairsOf } from './app/overlayOrder';
import { themeSync } from './themes/sync';
import { agentNamesSync } from './net/agentNamesSync';
import { readMarksSync } from './net/readMarks';
import { attachFrameColours, frameColoursSync } from './net/frameColoursSync';
import { projectsSync } from './net/projectsSync';
import { accountsSync } from './net/accountsSync';
import { presetsSync } from './net/presetsSync';
import { usableId } from './components/launchChoice';
import { launchSettingsField } from './components/launchSettingsModel';
import { rememberStarted } from './components/launchMemory';
import { PhoneAgent, PhoneDetails, PhoneHome, PhoneOffice, PhonePreview } from './phone/DeferredPhone';
import { PhonePlaces, usePhone } from './phone/PhoneFrame';
import { PHONE_DETAILS, PHONE_PREVIEW, approvalRedirect, backOf, chatHash, followHash, needsYou, phoneProjectHash, phoneScreen, type Trail } from './phone/nav';
import { ShellAnnouncesRequests } from './components/ApprovalRequest';
import { AttentionLayer } from './components/AttentionLayer';
import { UpdatedNotice } from './components/UpdatedNotice';
import { Icon } from './components/Icon';
import { CopyRefusedNotice } from './components/CopyRefusedNotice';
import { PasteRefusedNotice } from './components/PasteRefusedNotice';
import { SavedNotice } from './components/SavedNotice';
import { ReleaseToast } from './components/ReleaseNotice';
import { bundleEntry, watchBundle } from './net/bundleUpdate';
import { clearReloadDrafts, setDraftOwner } from './net/reloadDrafts';
import { ownAddress, useHash, writeAddress } from './shell/nav';
import { AgentAlerts } from './components/AgentAlerts';
import { canPlaySounds, unlockSounds } from './components/chime';
import { soundPrefs } from './net/sounds';
import { useOnScreen } from './net/onScreen';
import { AnswerHoldsProvider } from './components/useAnswerGuard';
import { attentionList, type NoticeItem } from './net/fleet';
import { requestPanel, requestPlace, requestProject, requestTool } from './layout/requests';
import { homeNeedsItem } from './net/homeItem';
import { TOOL_PANELS } from './net/paneTools';
import { GLOBAL_PANEL_COMMANDS, panelAvailable } from './layout/panels';
import { addressOfPlace, placeOfAddress } from './net/placeAddress';
import { decodeHash, isMachinesHash, machineOfHash, machinePartOfHash, paletteExtras, projectsOf } from './net/paletteExtras';
import { SettingsScreens } from './pages/SettingsScreens';
import { themeStore } from './themes/store';
import { themeName } from './themes/messages';
import { allCommands, commandById } from './keys/commands';
import { type Handler, handlerOf, listenForKeys, runCommand, useCommands, useCommandsVersion } from './keys/registry';
import { keyStore } from './keys/store';
import { IS_MAC } from './keys/strokes';
import { ariaKey, commandLabel, shownKey, useKeymap } from './keys/view';
import { PluginsDialog, SafeModeNote } from './plugins/PluginsDialog';
import { SAFE, safeAddress } from './plugins/safe';
import { AGORA_VERSION, pluginStore } from './plugins/store';
import { FlowContext, useFlowSourceOverLink, type FlowSource } from './flows/flowSource';
import { signFlowEnable, signSpecialistFlowEnable, type FlowEnableRequestFields, type SpecialistEnableRequest } from './net/flowEnable';
import { liveFlowSource } from './net/flowLive';
import { demoFlowOn, useDemoFlowSource } from './flows/flowDemo';
import { CardDesignDialog, OpenCardDesigns } from './components/CardDesigns';
import { CardBoards } from './components/CardFace';
import { CardSessionSource } from './components/CardSession';
import { LeaderMenu } from './components/LeaderMenu';
import { TeamContext, awayTeamSource, type TeamSource } from './components/ProjectTeam';
import { ProjectAddContext, type ProjectAdding } from './components/SidebarProjects';
import { ProjectStartContext, useProjectStarter, type ProjectStarting } from './components/ProjectStart';
import { rememberProjectStart } from './net/projectStart';
import { sidebarProjects } from './net/sidebarProjects';
import { visible } from './net/hidden';
import { useProjectList } from './net/projectList';
import { askDesktopZoom, ZOOM_COMMANDS } from './net/desktopZoom';
import { inDesktopApp } from './net/desktopNotify';
import { TRANSFER_TARGET_CAPABILITIES } from './net/taskTransfer';
import { TEAM_CAPABILITY } from './net/team';
import { grantOffered, moveOnQuotaOffered, signGrant as signTeamGrant, type GrantRequest } from './net/teamGrant';

// ADR-0059: why the machine refused the chosen launch option, as a message id (its `policy` parameter, a stable value).
function optionForbidden(e: unknown): string {
  const policy = (e as { params?: Record<string, string> }).params?.policy;
  return policy === 'confined_only' ? 'start-option-confined-only' : 'start-option-forbidden';
}

// The icon of each tool in the command palette (the same ones the tool panes use).

// The development page's start window (no hub): between them the kinds show every part of it: earlier conversations (Claude Code has some,
// goose none in this folder, Aider's cannot be listed), accounts and settings (Codex), options, an untested one, and some that are missing.
const DEMO_SKIP = [{ id: 'skip-permissions', label: 'option-skip-permissions', skipsPermissions: true }];
const DEMO_KINDS: KindChoice[] = [
  { kind: 'claude-code', name: 'Claude Code', installed: true, level: 3, sessions: true, options: DEMO_SKIP,
    settings: [{ id: 'model', label: 'setting-model', values: ['opus', 'sonnet', 'haiku'], defaultValue: 'sonnet' }, { id: 'effort', label: 'setting-effort', values: ['low', 'medium', 'high'], defaultValue: 'medium' }] },
  { kind: 'codex', name: 'Codex', installed: true, level: 2, accounts: true, sessions: true, options: DEMO_SKIP,
    settings: [{ id: 'model', label: 'setting-model', values: [], defaultValue: '' }, { id: 'effort', label: 'setting-effort', values: ['minimal', 'low', 'medium', 'high', 'xhigh'], defaultValue: 'medium' }] },
  { kind: 'shell', name: 'Shell', installed: true, level: 1 }, { kind: 'opencode', name: 'opencode', installed: true, level: 3, sessions: true },
  { kind: 'goose', name: 'goose', installed: true, level: 3, sessions: true }, { kind: 'aider', name: 'Aider', installed: true, level: 2, sessions: true }, { kind: 'cursor', name: 'Cursor CLI', installed: true, level: 2, options: DEMO_SKIP },
  { kind: 'registry-amp', name: 'Amp', installed: true, level: 3 }, { kind: 'gemini', name: 'Gemini CLI', installed: false, level: 2, program: 'gemini' },
  { kind: 'copilot', name: 'GitHub Copilot CLI', installed: false, level: 2, program: 'copilot' }, { kind: 'kiro', name: 'Kiro CLI', installed: false, level: 2, program: 'kiro-cli' },
];
// Its machines: one of each system, more than fit side by side (the list); `?demo-few-machines` has two (side by side).
const demoStartMachines = () => (new URLSearchParams(window.location.search).has('demo-few-machines') ? loadedDemo().demoMachines : [...loadedDemo().demoMachines.map((m) => ({ ...m, online: true })),
  ...([['macbook', 'MacBook Pro', 'macos', 2], ['ubuntu', 'Ubuntu 24.04', 'linux', 5], ['studio', 'Mac Studio', 'macos', 0], ['office', 'Windows 11 (office desktop)', 'windows', 0]] as const)
    .map(([id, name, os, agentsRunning]) => ({ id, name, os, agentsRunning, online: true, lastSeenMs: Date.now() }))]);
const demoStartProjects = () => [...loadedDemo().demoProjects,
  { node: 'macbook', projectId: 'p4', label: 'ios-app', path: '/Users/dev/Projects/ios-app' }, { node: 'macbook', projectId: 'p5', label: 'design-tokens', path: '/Users/dev/Projects/design-tokens' },
  { node: 'winpc', projectId: 'p6', label: 'desktop-client', path: 'C:\\Users\\dev\\source\\desktop-client' }, { node: 'office', projectId: 'p7', label: 'reports', path: 'D:\\Work\\reports' },
  { node: 'ubuntu', projectId: 'p8', label: 'api', path: '/srv/api' }];
const DEMO_FOLDERS: Record<string, string[]> = {
  '/Users/dev': ['Desktop', 'Documents', 'Downloads', 'Projects'], '/Users/dev/Projects': ['design-tokens', 'ios-app', 'website'], '/Users/dev/Projects/ios-app': ['App', 'Tests'], '/Users': ['dev', 'Shared'],
  'C:\\Users\\dev': ['Desktop', 'Documents', 'Downloads', 'source'], 'C:\\Users\\dev\\source': ['desktop-client', 'scripts'], 'C:\\Users\\dev\\source\\desktop-client': ['src', 'tests'], 'C:\\Users': ['dev', 'Public'], 'C:\\': ['Program Files', 'Users', 'Windows'],
  'D:\\Work\\reports': ['2025', '2026'], 'D:\\Work': ['archive', 'reports'], 'D:\\': ['Work'],
  '/': ['home', 'srv'], '/srv': ['api', 'ci', 'web'], '/srv/api': ['cmd', 'internal'],
};
const demoListOn = async (node: string, path: string) => {
  const system = demoStartMachines().find((m) => m.id === node)?.os;
  const at = path || (system === 'macos' ? '/Users/dev' : system === 'windows' ? 'C:\\Users\\dev' : '');
  const names = DEMO_FOLDERS[at];
  return names ? { path: at, parent: parentPath(at), entries: names.map((name) => ({ name, isGit: /^(api|web|website|ios-app|design-tokens|desktop-client|reports)$/.test(name) })), truncated: false } : loadedDemo().demoList(at);
};
const demoSessionsOf = async (kind: string) => {
  if (kind === 'aider') throw new Error('the demo machine does not answer');
  return kind === 'goose' ? [] : loadedDemo().demoSessions(Date.now());
};
// Its folders: docs has changed its project identity (a second choice under the folder), Downloads and notes are not Git folders.
const demoInspect = async (path: string) => ({ path, projectId: 'demo', gitRoot: /\/(Downloads|notes)$/.test(path) ? '' : path, branch: 'main', portable: false,
  ...(path.endsWith('/docs') ? { previousProjectId: 'demo-before' } : {}) });

// No offers: one array, so the phone's store sees no change while there are none (t-11886).
const NO_OFFERS: readonly OpenUrlOffer[] = [];

export function App() {
  const language = useSyncExternalStore(subscribeLanguage, getLanguage);
  const [urlHash, visit] = useHash();
  // ADR-0067 rung 2: a phone gets one column (the list, then one agent); a tablet and a desktop keep the window.
  const phone = usePhone();
  // t-5406: a phone does not measure how far behind it is (its link and battery are worth more than the mark).
  const phoneNow = useRef(phone);
  useEffect(() => { phoneNow.current = phone; }, [phone]);
  useBackCloses(phone);
  // Under the shell a request has one home (ADR-0024 Amendment A): Home's card, the Needs you place and its count; no card over the window.
  const demoAgentUpdatesHere = useDemoAgentUpdates();
  // The shell is drawn only by the window (Console) on a larger screen: pages without it (This device, My machines, …) keep every surface.
  const shellDrawn = !phone;
  const [cardDesigns, setCardDesigns] = useState(false);
  const openCardDesigns = useCallback(() => setCardDesigns(true), []);
  const [palette, setPalette] = useState(false);
  const [clipboardOpening, setClipboardOpening] = useState<{ owner: ReturnType<typeof clipboardTransport>; draft?: ClipboardText }>();
  const [clipboardEnrollment, setClipboardEnrollment] = useState<{ owner: ReturnType<typeof clipboardTransport> }>();
  const clipboardOwner = useRef<ReturnType<typeof clipboardTransport>>(undefined);
  const [clipboardDenied, setClipboardDenied] = useState(false);
  const clipboardTarget = useRef<ReturnType<typeof focusedClipboardTarget>>(undefined);
  const paletteOrigin = useRef<ReturnType<typeof focusedClipboardTarget>>(undefined);
  const openPalette = () => {
    paletteOrigin.current = focusedClipboardTarget();
    setPalette(true);
  };
  // Plugins loaded from a local file, for development (ADR-0114): the palette opens the list, the loading and the install screen.
  const [pluginsOpen, setPluginsOpen] = useState(false);
  // With a hub token the fleet comes from the hub; without one (development) the demo data stands in.
  const [hub, setHub] = useState(hubConnection);
  // t-10828: the demo data, loaded when this window has no session (demoData.ts).
  const demo = useDemo(!hub);
  // The demo's machines as the window shows them (a `?demo-update`, `-lan`, rename or restart adds or changes some): the Machines page, the
  // phone's Machines and the Machines place all take this one list, so the desktop place draws the Mac `?demo-lan` adds too (t-12064).
  const shownDemoMachines: MachineModel[] = hub || !demo ? [] : demoUpdate() ? withDemoUpdates(demo.demoMachines) : demo.demoRenamed() ? demo.demoMachines.map((m) => m.id === 'laptop' ? { ...m, name: 'Build server', displayName: 'Build server', hostname: 'Laptop' } : m) : demo.demoPause() !== undefined ? demo.withDemoPause(demo.demoMachines, demo.demoAgents) : demo.demoRestart() ? demo.demoMachines.map((m): MachineModel => m.online ? { ...m, capabilities: demo.demoRestartCapabilities() } : m) : demoAgentUpdates() ? withAgentUpdates(demo.demoMachines) : demo.demoMachines;
  const activeHub = useRef(hub);
  activeHub.current = hub;
  // Whether the sign-in page follows a lock of this window (Lock, or the idle lock), so it says so (t-5395); a new sign-in clears it.
  const [locked, setLocked] = useState(false);
  // Signing in again after a lock or a refused session, as the window's own entry does before the window loads (t-6575); `info` says
  // whether the hub asks this browser for the screen password (ADR-0067).
  const signedIn = useCallback(() => setHub(hubConnection()), []);
  const { info, refreshInfo, notice: signInNotice, linkCode, trySignIn, trySignInPasskey, approval: signInApproval, askOwner } = useSignInFlow(hub, signedIn);
  const idle = useIdleMinutes();
  const [live, setLive] = useState<View | undefined>();
  const [link, setLink] = useState<LinkState>('connecting');
  const initialConnection = hub && live?.snapshotAtMs === undefined ? (link === 'offline' ? 'offline' : 'connecting') : undefined;
  // t-5406: the link is live but this window is behind what the hub sends it.
  const [behind, setBehind] = useState(false);
  const [api, setApi] = useState<Live | undefined>();
  const sample = useDemoNavigation(urlHash === '#/demo' && !hub && !locked && !api && !live);
  const hash = sample?.page ?? urlHash;
  const go = sample?.go ?? visit;
  // Under the shell a place's address (S2: `#/projects/<id>`, …) is the window itself, as the bare `#/` and the demo page's are: going "back
  // to the window" from there moves nothing.
  const address = useMemo(() => placeOfAddress(hash), [hash]);
  const inPlace = shellDrawn && address !== undefined;
  const atWindow = inPlace || ['', '#/', '#/demo'].includes(hash);
  // ADR-0106: the role of the person this window signed in as, as the hub's first frame said (`unspecified` from an older hub). A viewer's
  // window offers nothing that changes something: the hub would refuse it, and write the refusal down in the owner's Activity.
  const [role, setRole] = useState<PersonRole>('unspecified');
  const [hubCapabilities, setHubCapabilities] = useState<readonly string[]>([]);
  const changes = mayChange(role);
  // ADR-0065: machines asking to join (owner only, memory only).
  const [pairListener, setPairListener] = useState<{ token: string; loopbackOnly?: boolean }>();
  // This browser's own key: what the node checks an approval against (ADR-0028).
  const [device, setDevice] = useState<Device | undefined>();
  // ADR-0067 Amendment A5.2: a window whose device the machines trust can sign the endorsement that trusts a signing-in browser's device.
  const pairSigner = useMemo(() => (device && trustedBy(live?.trusted, device.id).length > 0 ? device : undefined), [device, live?.trusted]);
  const pairing = usePairing(api, link, role, pairListener?.token === hub?.token ? pairListener?.loopbackOnly : undefined, pairSigner);
  const clipboard = useMemo(() => hub && api && device && link === 'live' && window.isSecureContext
    && hubCapabilities.includes('clipboard.v1') ? clipboardTransport((command) => api.command('', command), device) : undefined,
  [hub, api, device, link, hubCapabilities]);
  const clipboardOwnerNow = locked ? undefined : clipboard;
  clipboardOwner.current = clipboardOwnerNow;
  useEffect(() => {
    setClipboardOpening((opening) => opening?.owner === clipboardOwnerNow ? opening : undefined);
    setClipboardEnrollment((enrollment) => enrollment?.owner === clipboardOwnerNow ? enrollment : undefined);
    if (!clipboardOwnerNow || !device) return;
    let active = true;
    void readClipboardDeviceKey(device.id).then(async (local) => {
      if (!active || !local) return;
      const directory = (await clipboardOwnerNow({ devices: {} }))?.devices;
      const mine = directory?.devices?.find((candidate) => candidate.deviceId === device.id && candidate.enrolled);
      if (active && clipboardOwner.current === clipboardOwnerNow && mine?.encryptionPublicKey &&
          toHex(mine.encryptionPublicKey) === toHex(local.publicKeySpki)) setClipboardEnrollment({ owner: clipboardOwnerNow });
    }).catch(() => { /* An unavailable shared clipboard leaves the local Copy actions available. */ });
    return () => { active = false; };
  }, [clipboardOwnerNow, device]);
  // t-6188 step 4: the Clipboard tab's shared part follows the same owner; its Set up and Check buttons open the shared clipboard's window.
  useEffect(() => {
    sharedClipboard.attach(clipboardOwnerNow, device?.id, clipboardOwnerNow ? () => {
      if (clipboardOwner.current !== clipboardOwnerNow) return;
      clipboardTarget.current = undefined;
      setClipboardDenied(false);
      setClipboardOpening({ owner: clipboardOwnerNow });
    } : undefined, hubCapabilities.includes('clipboard.remove.v1'));
  }, [clipboardOwnerNow, device?.id, hubCapabilities]);
  const offerClipboard = useCallback((draft: ClipboardText) => {
    const owner = clipboardOwner.current;
    if (!owner || clipboardEnrollment?.owner !== owner || !draft.text || !fitsClipboardText(draft.text)) return false;
    clipboardTarget.current = undefined;
    setClipboardDenied(false);
    setClipboardOpening({ owner, draft });
    return true;
  }, [clipboardEnrollment]);
  // ADR-0061: this person's registered devices as the hub lists them, their fingerprints, and the requests put off for now.
  const [directory, setDirectory] = useState<DeviceDirectory>({ devices: [] });
  const mine = useMemo(() => directory.devices ?? [], [directory]);
  const [prints, setPrints] = useState<Map<string, string>>(new Map());
  const [later, setLater] = useState<Set<string>>(new Set());
  // t-606: pending sign-ins put off for now (`<node>/<agent>`), and the one this window sent a choice for (kept to say how it ended).
  const [signInLater, setSignInLater] = useState<Set<string>>(new Set());
  // ADR-0086 step 2: the hub record the hub would publish next, for the owner to confirm, and the drafts put off for now.
  const [recordDraft, setRecordDraft] = useState<HubRecord>();
  const [recordLater, setRecordLater] = useState<Set<string>>(new Set());
  const [signing, setSigning] = useState<PendingSignIn>();
  const [proven, setProven] = useState<Set<string>>(new Set());
  // The notice under the request (its key, and for a refused answer what the machine answered: t-11979).
  const [shareFailures, setShareFailures] = useState<{ name: string; key: string }[]>([]);
  const closeShareFailure = () => setShareFailures(list => list.slice(1));
  const [notice, setNotice] = useState<Notice | undefined>();
  const noticeShown = notice?.answered ? t(answeredKey(notice, live?.resolved)) : notice ? noticeWords(notice) : undefined;
  // t-6194: approvals whose answer was refused as untrusted (`approval.signature_invalid`), keyed by approval id -> node id.
  const liveTrusted = useRef<ReadonlyMap<string, readonly string[]> | undefined>(undefined);
  const [untrustedApprovals, setUntrustedApprovals] = useState<ReadonlyMap<string, UntrustedAnswer>>(() => new Map());
  const [deviceFingerprint, setDeviceFingerprint] = useState<string | undefined>();
  useEffect(() => {
    let stop = false;
    if (!device?.publicKeyHex) { setDeviceFingerprint(undefined); return; }
    void fingerprint(fromHex(device.publicKeyHex)).then((fp) => { if (!stop) setDeviceFingerprint(fp); }, () => { if (!stop) setDeviceFingerprint(undefined); });
    return () => { stop = true; };
  }, [device?.publicKeyHex]);
  // `ready`: a ready agent ("Helper", ADR-0096) is started: the same window and signed start, with its kinds, settings and folder rule chosen.
  // `again` (t-4126): the agent a pane's Restart… stopped is started again: its account, settings and conversation are chosen in the window.
  const [starting, setStarting] = useState<{ node?: string; path?: string; kind?: string; ready?: ReadyPreset; again?: { account?: string; settings: [string, string][]; session?: string } } | false>(false);
  // A terminal started from "New terminal" opens as a Terminal pane of the window instead of taking the whole window.
  const startedAsTerminal = useRef(false);
  const openStart = useCallback((node?: string, terminal = false) => { startedAsTerminal.current = terminal; setStarting({ ...(node ? { node } : {}), ...(terminal ? { kind: 'shell' } : {}) }); }, []);
  const openReady = useCallback((ready: ReadyPreset) => { startedAsTerminal.current = false; setStarting({ ready }); }, []);
  const presets = useSyncExternalStore(presetStore.subscribe, presetStore.state, presetStore.state);
  const helperPreset = defaultPreset(presets);
  // A machine refused a command until the owner allows it (ADR-0041): what was asked, shown as a dialog.
  const loadKinds = useCallback(async (node: string): Promise<KindChoice[]> => {
    const ok = await api!.command(node, { agentKinds: {} });
    return (ok.agentKinds?.kinds ?? []).map((k) => ({
      kind: k.kind ?? '', name: k.displayName || (k.kind ?? ''), installed: !!k.installed, level: Number(k.level ?? 0),
      // ADR-0069: the program the machine looks for in its PATH (empty from an older machine).
      program: k.program ?? '',
      // ADR-0069 Amendment B: the fixed folder off the machine's PATH that holds the program (empty from an older machine).
      ...(k.foundOutside ? { foundOutside: k.foundOutside } : {}),
      // ADR-0123: the company behind the kind's models, as its manifest names it (empty from an older machine).
      provider: validProvider(k.provider ?? '') ? (k.provider as string) : '',
      // ADR-0059: the kind's launch options (the machine keeps their arguments).
      // ADR-0066: the kind's launch settings (model, effort) and what each takes.
      settings: (k.settings ?? []).map((st) => ({ id: st.id ?? '', label: st.label ?? '', values: st.values ?? [], defaultValue: st.defaultValue ?? '' })),
      options: (k.launchOptions ?? []).filter((o) => usableId(o.id ?? '')).map((o) => ({ id: o.id ?? '', label: o.label ?? '', skipsPermissions: !!o.skipsPermissions })),
      // ADR-0134 decision 4 (M3.10): the kind can start in one of the machine's accounts.
      accounts: !!k.accounts,
      // ADR-0150: the machine can read this kind's last reply.
      lastReply: !!k.lastReply,
      // ADR-0168: the machine reads this kind's session file for a Chat view beside its Terminal.
      transcript: !!k.transcript,
      // ADR-0154: the machine lists this kind's earlier conversations and starts a picked one.
      sessions: !!k.sessions,
      // ADR-0166 Amendment A: the machine would plan this kind's own update, and a check of it (both false from an older machine).
      systemPrompt: !!k.systemPrompt,
      selfUpdate: !!k.selfUpdate,
      updateCheck: !!k.updateCheck,
    }));
  }, [api]);
  const loadAgentVersions = useCallback<NonNullable<AgentUpdates['loadVersions']>>(async (node) =>
    (await api?.command(node, { agentVersions: {} }))?.agentVersions, [api]);
  // ADR-0134 decision 4 (M3.10): a machine's accounts for a kind, signed by this device (the machine answers its owner only). The owner's
  // window only: a member's or viewer's has no account row and names no account.
  const loadAccounts = useMemo(() => (api && device && ownsMachines(role) ? async (node: string, kind: string): Promise<AccountRow[]> => {
    const authorization = await signDirectory(device, node, 'accounts', '', kind);
    const ok = await api.command(node, { agentAccounts: { kind, authorization } });
    const rows = accountsOf(kind, ok.agentAccounts?.accounts);
    rememberAccounts(node, rows);
    return rows;
  } : undefined), [api, device, role]);
  useEffect(() => { setAccountResolver(loadAccounts); return () => setAccountResolver(undefined); }, [loadAccounts]);
  // ADR-0154: a kind's earlier conversations in a folder (and account), signed by this device for exactly that folder and kind (the machine
  // answers its owner only). The owner's window only, as the account row.
  const loadAgentSessions = useMemo(() => (api && device && ownsMachines(role) ? async (node: string, path: string, kind: string, account: string): Promise<SessionRow[]> => {
    const authorization = await signDirectory(device, node, 'sessions', path, kind);
    const ok = await api.command(node, { agentSessions: { kind, path, ...(account ? { accountId: account } : {}), authorization } });
    return sessionsOf(ok.agentSessions?.sessions);
  } : undefined), [api, device, role]);
  // The development page's demo agents: a Codex agent on `build` runs under the demo account, named as a real window would name it.
  useEffect(() => { if (!hub && import.meta.env.DEV && demo) rememberAccounts('build', demo.demoAccounts); }, [hub, demo]);
  // AddProjectDialog keys its one-use folder draft by this callback across a trip to Settings.
  // Keep it stable for the same connection and device, and replace it when either changes.
  const inspectDirectory = useCallback(async (node: string, path: string, createProjectId: boolean): Promise<DirectoryInfo> => {
    if (!api || !device) throw { code: 'approval.signature_invalid' };
    const authorization = await signDirectory(device, node, 'inspect', path, '', '', createProjectId);
    const ok = await api.command(node, { directoryInspect: { path, createProjectId, authorization } });
    const i = ok.directoryInfo;
    if (!i) throw { code: 'protocol.capability_missing' };
    return { path: i.path ?? '', projectId: i.projectId ?? '', gitRoot: i.gitRoot ?? '', branch: i.branch ?? '', portable: !!i.portable, previousProjectId: i.previousProjectId ?? '' };
  }, [api, device]);
  // ADR-0171 (t-5890): a new folder and a repository clone from the Start dialog, each at this device's signature over exactly it; a
  // clone's progress lines and end come over the link into this window's board. Decision 5 (step 3): whoever may start an agent there,
  // so a member too, in the folders of their projects the dialog's browser shows (the hub and the machine check the place); a viewer
  // never. An older hub refuses a member's (`auth.forbidden`).
  // t-6143: a running clone is remembered for this tab, per hub, so a reload shows it again with its Stop (the hub follows a clone for
  // its asker's every window).
  const cloneBoard = useMemo(() => {
    let store: Storage | undefined;
    try { store = window.sessionStorage; } catch { store = undefined; }
    return new CloneBoard(store, `agora.clones.${hub?.url ?? ''}`);
  }, [hub]);
  const folderActions = useMemo<FolderActions | undefined>(() => (api && device && mayChange(role) ? {
    board: cloneBoard,
    makeFolder: async (node, parent, name) => {
      const authorization = await signFolderCreate(device, node, parent, name);
      const ok = await api.command(node, { folderCreate: { parent, name, authorization } });
      if (!ok.folderCreate) throw { code: 'protocol.capability_missing' };
      return ok.folderCreate.path ?? '';
    },
    clone: async (node, typed) => {
      // t-5890 step 3: a routed clone goes only into the folder as the machine really spells it (no link on the way, as a start), so
      // a typed folder is looked up first and its real path signed; a member's lookup outside their projects is refused here already.
      const signDir = await signDirectory(device, node, 'list', typed.parent);
      const listed = await api.command(node, { directoryList: { path: typed.parent, authorization: signDir } });
      const ask = { ...typed, parent: listed.directoryEntries?.path || typed.parent };
      const authorization = await signRepoClone(device, node, ask);
      const ok = await api.command(node, { repoClone: { ...ask, authorization } });
      const s = ok.repoCloneStarted;
      if (!s?.cloneId) throw { code: 'protocol.capability_missing' };
      cloneBoard.started(node, s.cloneId, s.path ?? '', typed);
      return { cloneId: s.cloneId, path: s.path ?? '' };
    },
    cancelClone: async (node, cloneId) => { await api.command(node, { repoCloneCancel: { cloneId } }); },
  } : undefined), [api, device, role, cloneBoard]);
  const listDirectory = useCallback(async (node: string, path: string): Promise<DirectoryListing> => {
    if (!api || !device) throw { code: 'approval.signature_invalid' };
    const authorization = await signDirectory(device, node, 'list', path);
    const ok = await api.command(node, { directoryList: { path, authorization } });
    const d = ok.directoryEntries;
    if (!d) throw { code: 'protocol.capability_missing' };
    return { path: d.path ?? '', parent: d.parent ?? '', entries: (d.entries ?? []).map((e) => ({ name: e.name ?? '', isGit: !!e.isGit })), truncated: !!d.truncated };
  }, [api, device]);
  // ADR-0064 decision 3: a machine's workspaces, listed and cleaned at this device's signature (the clean-up over its exact paths).
  // ADR-0019 Amendment A (t-645): updating a machine from the hub's releases, at this device's signature over the exact release.
  const updateActions = useMemo<UpdateActions | undefined>(() => (api && device ? {
    releases: async () => {
      const ok = await api.command('', { releaseList: { channel: '' } });
      if (!ok.releaseList) throw { code: 'protocol.capability_missing' };
      return { releases: ok.releaseList.releases ?? [], hubVersion: ok.releaseList.hubVersion ?? '' };
    },
    update: async (node, offer) => {
      await api.command(node, { nodeUpdate: await signUpdate(device, node, offer) });
    },
    // ADR-0019 Amendment C, C3c (t-5509): "Update everything", only from a hub that offers this window its restart.
    ...(hubCapabilities.includes(HUB_RESTART_CAPABILITY) ? {
      keep: async (version: string) => { await hubReleaseAccess(api.command).keep(version); },
      restartHub: async () => {
        const ok = await api.command('', { hubRestart: {} });
        if (!ok.hubRestart) throw { code: 'protocol.invalid_message' };
        return ok.hubRestart.version ?? '';
      },
    } : {}),
  } : (!hub && demoUpdate() ? (demoEverything() ? demoEverythingActions : demoUpdateActions) : undefined)), [api, device, hub, hubCapabilities]);
  // ADR-0064 Amendment B (t-10726): the clean-up reads the view's folders when it opens, so the actions stay the same object meanwhile.
  const liveForWorkspaces = useRef(live);
  useEffect(() => { liveForWorkspaces.current = live; }, [live]);
  const workspaceActions = useMemo<WorkspaceActions | undefined>(() => (api && device ? {
    list: async (node) => {
      const authorization = await signDirectory(device, node, 'workspaces', '');
      const ok = await api.command(node, { workspacesList: { authorization } });
      if (!ok.workspacesList) throw { code: 'protocol.capability_missing' };
      return workspacesOf(ok.workspacesList);
    },
    clean: async (node, paths, buildOutputOnly) => {
      const authorization = await signWorkspacesClean(device, node, paths, buildOutputOnly, false);
      const ok = await api.command(node, { workspacesClean: { paths, buildOutputOnly, dryRun: false, authorization } });
      if (!ok.workspacesClean) throw { code: 'protocol.capability_missing' };
      return outcomesOf(ok.workspacesClean);
    },
    folders: (node) => {
      const v = liveForWorkspaces.current;
      const m = v && machines(v).find((x) => x.id === node);
      return v && m && canCleanSelected(m) ? selectedFolders(v.workspaces.values(), node) : [];
    },
    preview: async (node, path) => {
      const authorization = await signWorkspacesClean(device, node, [path], true, true);
      const ok = await api.command(node, { workspacesClean: { paths: [path], buildOutputOnly: true, dryRun: true, authorization } });
      if (!ok.workspacesClean) throw { code: 'protocol.capability_missing' };
      return outcomesOf(ok.workspacesClean);
    },
  } : undefined), [api, device]);
  // ADR-0142: a machine's list of agents it can install, its plan for one, and the install at this device's signature over that plan.
  const installActions = useMemo<InstallActions | undefined>(() => (api && device ? {
    readVersion: async (node, kind) => {
      const ok = await api.command(node, { agentSelfUpdatePlan: { kind, check: false, allowWhileRunning: false } });
      const plan = selfUpdatePlanOf(ok.agentSelfUpdatePlan);
      if (!plan || plan.action.kind !== kind || plan.action.check || plan.action.allowWhileRunning
          || !(await selfUpdatePlanHolds(node, plan))) return '';
      return plan.action.fromVersion;
    },
    list: async (node) => {
      // ADR-0142 Amendment C: this window shows a tree's files before it signs, so a tree entry may be offered to it.
      const ok = await api.command(node, { agentPackageList: { tree: true } });
      if (!ok.agentPackageList) throw { code: 'protocol.capability_missing' };
      return packagesOf(ok.agentPackageList);
    },
    plan: async (node, name, version) => {
      const ok = await api.command(node, { agentInstallPlan: { name, version, tree: true } });
      const plan = planOf(ok.agentInstallPlan);
      if (!plan) throw { code: 'protocol.capability_missing' };
      return plan;
    },
    install: async (node, plan, version) => {
      // Signed for the list's own version (empty), or, going back, for that version named outright: the node checks the hash of its
      // plan, which names the version and the change.
      const authorization = await signInstall(device, node, plan, version);
      const ok = await api.command(node, { agentInstall: { name: plan.action.name, version, actionHash: plan.hash, authorization } });
      const id = ok.agentInstallStarted?.installId ?? '';
      if (!id) throw { code: 'protocol.capability_missing' };
      // t-3845: the shell's status bar says it is installing until the machine's finished event for it.
      startInstall({ node, installId: id, name: plan.action.display || plan.action.name, startedMs: Date.now() });
      return id;
    },
  } : undefined), [api, device]);
  // ADR-0166: a machine's plan for running an agent's own updater, and the run at this device's signature over that plan.
  const selfUpdateActions = useMemo<SelfUpdateActions | undefined>(() => (api && device ? {
    plan: async (node, kind, check, allowWhileRunning) => {
      const ok = await api.command(node, { agentSelfUpdatePlan: { kind, check, allowWhileRunning } });
      const plan = selfUpdatePlanOf(ok.agentSelfUpdatePlan);
      if (!plan) throw { code: 'protocol.capability_missing' };
      return plan;
    },
    start: async (node, plan) => {
      const authorization = await signSelfUpdate(device, node, plan);
      const ok = await api.command(node, { agentSelfUpdate: { kind: plan.action.kind, check: plan.action.check, actionHash: plan.hash, authorization } });
      const id = ok.agentSelfUpdateStarted?.updateId ?? '';
      if (!id) throw { code: 'protocol.capability_missing' };
      return id;
    },
  } : undefined), [api, device]);
  // t-3845: an install the machine says is finished leaves the status bar.
  const finishedInstalls = live?.installsFinished;
  useEffect(() => { if (finishedInstalls) settleInstalls(finishedInstalls); }, [finishedInstalls]);
  // The ordinary start command (ADR-0052, ADR-0059, ADR-0066), signed by this device: the new agent's id on its machine, or the refusal's
  // locale key. "Start an agent" and "Start a new agent for this task" (ADR-0095 step 3) both start through this and nothing else.
  const launchAgent = useCallback(async (node: string, info: DirectoryInfo, kind: string, separateWorktree: boolean, acceptIdentityChange: boolean, launch: { ids: string[]; confirmed: string[]; settings: [string, string][]; account?: string; session?: string; prompt?: PromptSelection }): Promise<{ agentId: string } | { failure: string; refusal?: StartRefused['refusal'] }> => {
    try {
      if (!api || !device) return { failure: 'approval-not-trusted' };
      // ADR-0059: the device signs the chosen launch options too, so the hub can neither add nor remove one.
      // ADR-0134 decision 4: and the account it chose (`directory-action-v5`), so the hub can neither add, swap nor drop it.
      const account = launch.account ?? '';
      // ADR-0154: and the earlier conversation it picked (`directory-action-v6`), so the hub can neither add, swap nor drop it.
      const session = launch.session ?? '';
      const selected = launch.prompt && !session && !separateWorktree
        ? await promptLaunch(device, launch.prompt, info.projectId, kind, launch.ids, launch.confirmed, launch.settings, account, acceptIdentityChange)
        : undefined;
      if (launch.prompt && !selected) return { failure: 'prompt-launch-failed' };
      const authorization = selected ? await signDirectory(device, node, 'prompt_launch', info.path, selected.digest)
        : await signDirectory(device, node, 'launch', info.path, kind, info.projectId, separateWorktree, acceptIdentityChange, launch.ids, launch.confirmed, launch.settings, account, session);
      const request = { path: info.path, projectId: info.projectId, kind, separateWorktree, acceptIdentityChange, authorization, launchOptions: launch.ids, confirmedLaunchOptions: launch.confirmed, ...launchSettingsField(launch.settings), ...(account ? { accountId: account } : {}), ...(session ? { resumeSessionId: session } : {}) };
      const ok = await api.command(node, selected ? {agentPromptLaunch: {launch: request, prompt: selected.prompt}} : {agentLaunch: request});
      const id = ok.agentLaunch?.agentId ?? '';
      if (id) rememberStarted(`${node}/${id}`, launch.settings);
      return { agentId: id };
    } catch (e) {
      // F518996: sent, and the link ended before the machine answered: the agent may run; a second start would make two.
      if (answerLost((e ?? {}) as { code?: string })) return { failure: 'start-answer-lost' };
      if (launch.prompt) return { failure: 'prompt-launch-failed' };
      const code = refusalCode(e, 'AgentLaunch');
      // t-606 (t-621 F4): the machine keeps this start for its sign-in; its card, not the start window, is where that happens.
      if (opensSignInCard(code, live ? machines(live).find((m) => m.id === node) : undefined, ownsMachines(role) && changes)) return { failure: SIGN_IN_CARD };
      if (code === 'agent.option_forbidden') return { failure: optionForbidden(e) };
      if (code === 'agent.option_unconfirmed') return { failure: 'start-option-unconfirmed' };
      if (code === 'agent.option_invalid') return { failure: 'start-option-invalid' };
      if (code === 'agent.setting_unknown' || code === 'agent.setting_invalid') return { failure: 'start-setting-refused' };
      if (code === 'protocol.capability_missing' && launch.account) return { failure: 'start-account-unsupported' };
      if (code === 'agent.account_unavailable') return { failure: accountRefusal(e) };
      if (code === 'agent.session_not_found') return { failure: 'start-session-not-found' };
      if (code === 'agent.session_in_use') return { failure: 'start-session-in-use' };
      if (code === 'protocol.capability_missing' && launch.session) return { failure: 'start-session-unsupported' };
      if (code === 'protocol.capability_missing' && launch.settings.length > 0) return { failure: 'start-settings-unsupported' };
      if (code === 'protocol.capability_missing' && launch.ids.length > 0) return { failure: 'start-options-unsupported' };
      const key = startRefusalKey(code);
      // t-13602: a code with no words of its own here is kept whole, so the start window can say what happened.
      return key === 'start-failed' && code ? { failure: key, refusal: { code, ...(stringParams(e) ? { params: stringParams(e) } : {}), ...(typeof (e as { unanswered?: unknown }).unanswered === 'boolean' ? { unanswered: (e as { unanswered: boolean }).unanswered } : {}) } } : { failure: key };
    }
  }, [api, device, live, role, changes]);
  const startAgent = useCallback(async (node: string, info: DirectoryInfo, kind: string, separateWorktree: boolean, acceptIdentityChange: boolean, launch: { ids: string[]; confirmed: string[]; settings: [string, string][]; account?: string; session?: string; prompt?: PromptSelection }, first?: FirstMessage): Promise<string | StartRefused | undefined> => {
    const r = await launchAgent(node, info, kind, separateWorktree, acceptIdentityChange, launch);
    // t-606 (t-621 F4): the start window steps aside for the sign-in card (shown again even if put off before).
    if ('failure' in r && r.failure === SIGN_IN_CARD) { setSignInLater(new Set()); setStarting(false); return undefined; }
    if ('failure' in r) return r.refusal ? { refusal: r.refusal } : r.failure;
    const id = r.agentId;
    // docs/ux/sidebar-projects.md: the project's usual agent on this device is the kind last started in it (a terminal is not one).
    if (kind !== 'shell') rememberProjectStart(info.projectId, { node, kind, path: info.path });
    const ready = starting ? starting.ready : undefined;
    if (id && ready) readyStarted(`${node}/${id}`, ready, first);
    setStarting(false);
    if (id && startedAsTerminal.current && kind === 'shell') requestTool({ panel: 'terminal', agent: `${node}/${id}`, wait: true });
    else if (id) window.location.hash = `#/agent/${encodeURIComponent(`${node}/${id}`)}`;
    return undefined;
  }, [launchAgent, starting]);
  useEffect(() => {
    const store = indexedDbStore();
    if (store) void thisDevice(store).then(setDevice).catch(() => setDevice(undefined));
  }, []);
  // ADR-0060: brings back an interrupted agent under the same id, with its own session or (`newSession`) a new one in the same folder.
  // Signed by this browser for exactly that agent and choice; the answer is undefined when it started, else the error code.
  const resumeAgent = useCallback(async (agent: AgentTileModel, action: ResumeAction): Promise<string | undefined> => {
    if (!api || !device || !agent.machineId) return 'approval.signature_invalid';
    const local = agent.id.slice(agent.id.indexOf('/') + 1);
    const newSession = action === 'again';
    try {
      // Its process from before the restart: ended by the node (exactly that process), like any stop.
      if (action === 'stop') { await api.command(agent.machineId, { agentStop: { agentId: local, stopHelpers: false } }); return undefined; }
      const authorization = await signDirectory(device, agent.machineId, 'resume', local, '', '', newSession);
      await api.command(agent.machineId, { agentResume: { agentId: local, newSession, authorization } });
      return undefined;
    } catch (e) {
      const code = refusalCode(e, 'AgentResume') ?? 'internal';
      // Its Stop refused: the process runs under another program name, and ending it is up to the person (directory.ts).
      return action === 'stop' && code === 'agent.still_running' ? STOP_LEFT_IT : code;
    }
  }, [api, device]);
  // Ends a running agent (`AgentStop`, as `agora agent stop` does) for exactly the agent it is given; undefined when it was sent, else the error
  // code. The node may ask for a grant first (the dialog then repeats this command once it is allowed); the agent then lands in the closed list.
  const closeAgent = useCallback(async (agent: AgentTileModel): Promise<string | Refusal | undefined> => {
    if (!api || !agent.machineId) return NOT_SENT;
    const local = agent.id.slice(agent.id.indexOf('/') + 1);
    try { await api.command(agent.machineId, { agentStop: { agentId: local, stopHelpers: false } }); return undefined; } catch (e) { return refusalOf(e) ?? 'hub.unreachable'; }
  }, [api]);
  // t-4126: a pane's Restart…. Before the stop it reads which conversation the agent holds (its folder's list names the agent only while it
  // runs; the owner's window only, as the list), and once the agent is seen closed it opens the start window with what it ran with.
  const promptNodes = live ? machines(live).filter(m => m.online && m.capabilities?.includes('agent.prompt_review.v1')).map(m => m.id).join('\n') : '';
  const restartNodes = live ? machines(live).filter(m => m.online && m.capabilities?.includes('agent.restart.v1')).map(m => m.id).join('\n') : '';
  // ADR-0197 (t-12050): a machine's Jobs view is a chunk of its own, loaded once a node offers jobs, before a page draws them.
  const jobsOffered = !!live && machines(live).some((m) => m.online && m.capabilities?.includes(JOB_CAPABILITY));
  useEffect(() => { if (jobsOffered) preloadMachineJobs(); }, [jobsOffered]);
  // t-13718: a window tells for this computer only while it can: its link is live and it is not in safe mode (net/tellOnce.ts).
  useEffect(() => { setTellActive(link === 'live' && !SAFE); }, [link]);
  const restartAgent = useMemo<RestartAgent | undefined>(() => (hub && api && changes ? {
    ...(device && ownsMachines(role) ? { prompts: {
      available: node => promptNodes.split('\n').includes(node),
      read: async (node, agentId) => {
        const authorization = await signDirectory(device, node, 'prompt_review', agentId, 'read');
        const p = (await api.command(node, { agentPromptReview: { agentId, authorization } })).agentPromptDetails;
        if (!p || p.agentId !== agentId) throw new Error('agent.prompt');
        return { name: p.name ?? '', revision: p.revision ?? '', text: p.text ?? '',
          replacementRevision: p.replacementRevision ?? '', replacementText: p.replacementText ?? '' };
      },
      upgrade: async (node, plan, replacementRevision) => {
        const agentId = plan.agentId;
        if (!plan.promptRevision || !replacementRevision) throw new Error('agent.prompt');
        const digest = await restartDigest(plan, true, replacementRevision);
        const authorization = await signDirectory(device, node, 'prompt_upgrade', agentId, digest);
        const ok = await api.command(node, { agentPromptReview: { agentId, authorization, plan, replacementRevision } });
        if (ok.agentLaunch?.agentId !== agentId) throw new Error('agent.restart');
      },
    }, closed: {
      available: node => restartNodes.split('\n').includes(node),
      inspect: async (node, agentId) => {
        const authorization = await signDirectory(device, node, 'restart_plan', agentId, 'plan');
        const p = (await api.command(node, { agentRestart: { agentId, authorization } })).agentRestartPlan;
        if (!p || p.agentId !== agentId || !p.runId || !p.path || !p.projectId || !p.accountId || !p.kind) throw new Error('agent.restart');
        return { agentId, runId: p.runId, path: p.path, projectId: p.projectId, kind: p.kind, accountId: p.accountId,
          settings: (p.settings ?? []).map(s => ({ id: s.id ?? '', value: s.value ?? '' })),
          launchOptions: p.launchOptions ?? [], skipsPermissions: !!p.skipsPermissions, promptRevision: p.promptRevision ?? '', sessionId: p.sessionId ?? '' };
      },
      start: async (node, plan, newSession) => {
        const authorization = await signDirectory(device, node, 'restart', plan.agentId, await restartDigest(plan, newSession));
        const ok = await api.command(node, { agentRestart: { agentId: plan.agentId, authorization, plan, newSession } });
        if (ok.agentLaunch?.agentId !== plan.agentId) throw new Error('agent.restart');
      },
    } } : {}),
    plan: async (agent: AgentTileModel): Promise<RestartPlan | undefined> => {
      const base = restartPlan(agent);
      if (!base || !loadAgentSessions) return base;
      const rows = await loadAgentSessions(base.node, base.path, base.kind, base.account ?? '').catch((): SessionRow[] => []);
      const session = heldSession(rows, agent.id);
      return session ? { ...base, session } : base;
    },
    open: (p: RestartPlan) => {
      startedAsTerminal.current = false;
      setStarting({ node: p.node, path: p.path, kind: p.kind, again: { ...(p.account ? { account: p.account } : {}), settings: p.settings, ...(p.session ? { session: p.session } : {}) } });
    },
  } : undefined), [hub, api, changes, loadAgentSessions, device, role, restartNodes, promptNodes]);
  // Asks the hub to forget a closed agent for every client (ADR-0053). The answer is undefined when it did, else the error code.
  const forgetAgent = useCallback(async (agentId: string): Promise<string | Refusal | undefined> => {
    if (!api) return NOT_SENT;
    try { await api.command('', { agentForget: { agentId } }); return undefined; } catch (e) { return refusalOf(e) ?? 'hub.unreachable'; }
  }, [api]);
  // ADR-0073: asks the hub to forget machines, one command each; the answer per machine is undefined when it did, else the code.
  const forgetMachines = useCallback(async (ids: string[], refuseReturn: boolean): Promise<Map<string, string | undefined>> => {
    const out = new Map<string, string | undefined>();
    for (const nodeId of ids) {
      if (!api) { out.set(nodeId, 'hub.unreachable'); continue; }
      try { await api.command('', { nodeForget: { nodeId, refuseReturn } }); out.set(nodeId, undefined); } catch (e) { out.set(nodeId, (e as { code?: string }).code ?? 'hub.unreachable'); }
    }
    return out;
  }, [api]);
  // ADR-0073 Amendment A (t-6196): the owner's name for a machine; the answer is the hub's error code, or undefined when it took it.
  const renameMachine = useCallback(async (nodeId: string, displayName: string): Promise<string | undefined> => {
    if (!api) return 'hub.unreachable';
    try { await api.command('', { nodeRename: { nodeId, displayName } }); return undefined; } catch (e) { return (e as { code?: string }).code ?? 'hub.unreachable'; }
  }, [api]);
  // ADR-0019 Amendment D (t-6297, t-6340): the owner's restart of a machine's Agora (or HubRestartPlain for the hub's own machine).
  const restartMachine = useCallback(async (nodeId: string): Promise<void> => {
    if (!api) throw new CommandError('node.offline');
    const target = live ? machines(live).find((m) => m.id === nodeId) : undefined;
    if (target?.hubLocal) {
      await api.command('', { hubRestartPlain: {} });
      return;
    }
    if (!device) throw new CommandError('node.offline');
    await api.command(nodeId, { nodeRestart: await signRestart(device, nodeId) });
  }, [api, device, live]);
  // ADR-0210: a pause of a machine's agents before a restart; the pause and Resume all carry this device's signature.
  const pauseActions = useMemo((): PauseActions => {
    const ready = () => { if (!api) throw new CommandError('node.offline'); return api; };
    const signer = () => { if (!device) throw new CommandError('node.offline'); return device; };
    return {
      preview: async (node, projectId) => (await ready().command(node, { agentsPausePreview: { projectId } })).agentsPausePreview ?? {},
      pause: async (node, choice) => { await ready().command(node, { agentsPause: await signPause(signer(), node, { pauseId: newPauseId(), ...choice }) }); },
      change: async (node, pauseId, change) => { await ready().command(node, { agentsPauseChange: { pauseId, change, waitMs: change === CHANGE_WAIT_LONGER ? PAUSE_WAIT_MS : 0 } }); },
      resume: async (node, pauseId, projectId) => { await ready().command(node, { agentsResume: await signPauseResume(signer(), node, pauseId, projectId) }); },
    };
  }, [api, device]);
  // ADR-0067 Amendment A3 (t-6760 step 4): the owner's signed turn on or off of Tailscale access, to the machine that runs this Agora.
  const setAccess = useCallback(async (on: boolean) => {
    const hubNode = live ? machines(live).find((m) => m.hubLocal)?.id : undefined;
    if (!api || !device || !hubNode) throw new CommandError('node.offline');
    const ok = await api.command(hubNode, { remoteAccess: await signRemoteAccess(device, hubNode, on) });
    return ok.remoteAccess ?? {};
  }, [api, device, live]);
  // ADR-0067 Amendment B (t-15510): the owner's signed public name of a proxy, to the machine that runs this Agora; the card signs it.
  const sendProxy = useCallback<SendProxy>(async (build) => {
    const hubNode = live ? machines(live).find((m) => m.hubLocal)?.id : undefined;
    if (!api || !device || !hubNode) throw new CommandError('node.offline');
    const ok = await api.command(hubNode, { remoteProxy: await build(device, hubNode) });
    return ok.remoteProxy ?? {};
  }, [api, device, live]);
  // ADR-0157 Amendment B: asks the hub to forget one known folder of a machine; undefined when it did, else the hub's code.
  const forgetFolder = useCallback(async (nodeId: string, path: string): Promise<string | undefined> => {
    if (!api) return 'hub.unreachable';
    try { await api.command('', { knownFolderForget: { nodeId, path } }); return undefined; } catch (e) { return (e as { code?: string }).code ?? 'hub.unreachable'; }
  }, [api]);
  // `always` (ADR-0101): the person pressed "Allow always"; sent so only for a request that offers it (`answerPlan`), never otherwise.
  // It says whether the answer went (Home's request cards re-arm at once after a failed one).
  const resolve = useCallback(async (a: ApprovalModel, approved: boolean, choice?: StartChoice, always = false): Promise<boolean> => {
    if (!api || !device) { setNotice({ key: 'approval-failed' }); return false; }
    setNotice(undefined);
    if (answerPlan(a, approved, always).scope === 'none') { setNotice({ key: 'approval-scope-unavailable' }); return false; }
    // ADR-0119: a standing grant with a time ends on the window's clock; a machine whose clock is ahead past that end refuses the
    // answer as it refuses a bad signature, so that refusal is explained as the likely clock difference.
    const timed = !!(a.start?.remote && approved && (choice?.grant ?? 0) > 0 && (choice?.remote?.hours ?? 0) > 0);
    try {
      // ADR-0057: a start is decided over the request exactly as shown, with the grant chosen.
      const helperGrant = a.start && approved ? choice?.grant ?? 0 : 0;
      const helpersMayStart = !!(a.start && approved && choice?.nested);
      // ADR-0090 Amendment A: a switch to a mode that skips permission questions is signed over its own domain, only for a machine heard
      // to offer it and only in the shape the window expects; any other shape is never signed.
      if (a.skipUnknown || (a.action === SKIP_ACTION && !a.skip)) { setNotice({ key: 'skip-approval-unknown' }); return false; }
      if (a.skip && !isSkipCapable(a.node)) { setNotice({ key: 'skip-approval-other-window' }); return false; }
      // ADR-0101: an "always" answer over its own bytes with scope ALWAYS; any other over its own message, with no scope.
      // ADR-0119: a start another machine asked for is decided over v4; "more like this" is a standing grant (its N, and whether the
      // helpers may ask too), signed field by field. The local grant fields stay 0 there.
      const remote = a.start?.remote;
      // ADR-0119 decision 12: the scope chosen on the card; a time in hours ends that many hours from now (the node ends it after 24
      // hours whatever is sent), 0 when the run that asked ends.
      const scope = choice?.remote;
      const remoteGrant: RemoteGrantChoice = remote && approved && helperGrant > 0
        ? { maxRunning: Math.min(helperGrant, 20), anyKind: !!scope?.anyKind, belowFolder: !!scope?.belowFolder, chain: helpersMayStart,
          untilMs: scope && scope.hours > 0 ? Date.now() + scope.hours * 3_600_000 : 0 }
        : NO_REMOTE_GRANT;
      const fields = await answerFields(device, a, approved, always, () => (a.skip
        ? signSkip(device, a.node, a.localId, approved, a.skip, a.detail)
        : remote
          ? signRemoteStart(device, a.node, remote.originNode, remote.originAgent, a.localId, approved, remoteGrant, a.detail)
          : a.start
            ? signStart(device, a.node, a.localId, approved, helperGrant, helpersMayStart, a.detail)
            : signApproval(device, a.node, a.localId, approved, a.signedDetail ? { action: a.action, detail: a.detail } : undefined)));
      if (!fields) { setNotice({ key: 'approval-scope-unavailable' }); return false; }
      const { signature } = fields;
      // What this window answered, kept before the answer goes so a switch applied at once is still known as approved here.
      if (a.skip) recordSkipAnswer(a.id, { approved, agent: `${a.node}/${a.skip.agent}`, option: a.skip.option, value: a.skip.value });
      await api.command(a.node, { approvalResolve: { approvalId: a.localId, approved, signerDeviceId: device.id, signature,
        ...(remote
          ? { helperGrant: 0, helpersMayStart: false, ...(remoteGrant.maxRunning > 0 ? { remoteGrant: { ...remoteGrant } } : {}) }
          : { helperGrant, helpersMayStart }),
        ...(fields.scope ? { scope: fields.scope } : {}) } });
      setUntrustedApprovals((m) => { if (!m.has(a.id)) return m; const n = new Map(m); n.delete(a.id); return n; });
      return true;
    } catch (e) {
      forgetSkipAnswer(a.id);
      const code = refusalCode(e, 'ApprovalResolve');
      if (isUntrustedRefusal(code, timed)) setUntrustedApprovals((m) => new Map(m).set(a.id, untrustedAnswer(a.node, device.id, liveTrusted.current)));
      else setNotice(approvalNotice(e, timed, a.id, a.machineName || undefined));
      return false;
    }
  }, [api, device]);
  // ADR-0106: a viewer's window shows every request read-only (no Allow, Deny or Allow always): the hub would refuse the answer and write
  // the refusal down in the owner's Activity.
  const answerRequest = changes ? resolve : undefined;
  // t-6495: a kind's name on a machine, from its kinds list (the one Start an agent reads), read once per machine and this hub link; a
  // failed read is forgotten, so the next asks again. A grant line shows the kind's id until its name comes.
  const kindNames = useRef(new Map<string, Promise<ReadonlyMap<string, string>>>());
  useEffect(() => { kindNames.current = new Map(); }, [api]);
  const kindNameOf = useCallback((node: string, kind: string): Promise<string | undefined> | undefined => {
    if (!api || !node || !kind) return undefined;
    let names = kindNames.current.get(node);
    if (!names) {
      const asked = loadKinds(node).then((kinds) => new Map(kinds.filter((k) => k.name && k.name !== k.kind).map((k) => [k.kind, k.name] as const)));
      asked.catch(() => { if (kindNames.current.get(node) === asked) kindNames.current.delete(node); });
      kindNames.current.set(node, asked);
      names = asked;
    }
    return names.then((m) => m.get(kind), () => undefined);
  }, [api, loadKinds]);
  // ADR-0057: an agent's live helper grants, as its machine lists them, and revoking one (no signature: ending access is always allowed).
  const helperGrants = useCallback(async (agent: AgentTileModel): Promise<HelperGrant[]> => {
    if (!api || !agent.machineId) return [];
    const local = agent.id.slice(agent.id.indexOf('/') + 1);
    const ok = await api.command(agent.machineId, { grantList: {} });
    return (ok.grantList?.grants ?? [])
      .filter((g) => g.scope === `agent:${local}` && (g.commands ?? []).includes('mesh.agent_start'))
      .map((g): HelperGrant => ({ id: g.grantId ?? '', kind: g.kind ?? '', folder: g.folder ?? '', remaining: g.remaining ?? 0, kindName: kindNameOf(agent.machineId ?? '', g.kind ?? '') }))
      // ADR-0119 decision 12: the standing grants other machines gave this agent (or the chain it roots), each kept by that machine.
      .concat(await remoteGrantsOf(agent.machineId, local));
  }, [api, live, kindNameOf]);
  const remoteGrantsOf = useCallback(async (machine: string, local: string): Promise<HelperGrant[]> => {
    if (!api || !live) return [];
    const others = machines(live).filter((m) => m.online && m.id !== machine);
    // In parallel, each with a short time of its own, so one slow machine never holds the list back.
    const within = <T,>(p: Promise<T>): Promise<T | undefined> => Promise.race([p, new Promise<undefined>((r) => { setTimeout(() => r(undefined), 5000); })]);
    const lists = await Promise.all(others.map((m) => within(api.command(m.id, { grantList: {} })).then((ok) => (ok ? [m, ok] as const : undefined), () => undefined)));
    return lists.flatMap((x) => (x ? (x[1].grantList?.remoteGrants ?? [])
      .filter((g) => g.originNode === machine && (g.originAgent === local || (g.chain && g.rootNode === machine && g.rootAgent === local)))
      .map((g) => ({ id: g.grantId ?? '', kind: g.anyKind ? '' : g.kind ?? '', folder: g.folder ?? '', remaining: Math.max(0, (g.maxRunning ?? 0) - (g.running ?? 0)), machine: x[0].id, machineName: x[0].name, max: g.maxRunning ?? 0, kindName: kindNameOf(x[0].id, g.anyKind ? '' : g.kind ?? '') })) : []));
  }, [api, live, kindNameOf]);
  // ADR-0119: the standing grants a machine keeps for other machines' agents (Machines page), and ending one there.
  const heldGrants = useCallback(async (machine: string): Promise<HelperGrant[]> => {
    if (!api) return [];
    const ok = await api.command(machine, { grantList: {} });
    const name = (id: string) => (live ? machines(live).find((m) => m.id === id)?.name : undefined) || id;
    return (ok.grantList?.remoteGrants ?? []).map((g) => ({ id: g.grantId ?? '', kind: g.anyKind ? '' : g.kind ?? '', folder: g.folder ?? '', remaining: Math.max(0, (g.maxRunning ?? 0) - (g.running ?? 0)), machine, max: g.maxRunning ?? 0, from: t('helper-grant-from', { agent: g.originAgent ?? '', machine: name(g.originNode ?? '') }), kindName: kindNameOf(machine, g.anyKind ? '' : g.kind ?? '') }));
  }, [api, live, kindNameOf]);
  const revokeHeld = useCallback(async (machine: string, grant: HelperGrant) => {
    if (!api) return;
    await api.command(machine, { grantRevoke: { grantId: grant.id } });
  }, [api]);
  const revokeGrant = useCallback(async (agent: AgentTileModel, grant: HelperGrant) => {
    // A standing grant is kept (and ended) by the machine that gave it; a local one by the agent's own machine.
    const machine = grant.machine ?? agent.machineId;
    if (!api || !machine) return;
    await api.command(machine, { grantRevoke: { grantId: grant.id } });
  }, [api]);
  // Every grant this window signs, from the grant dialog or a terminal's typing bar: signed with this device's key and written down as
  // signed before it is sent (t-5452, terminal/signedHere.ts), so Extend and the restore card offer again only what this device signed.
  const signHere = useMemo(() => (device ? (node: string, ask: GrantAsk) => signRecorded(node, () => signGrant(device, node, ask, Date.now())) : undefined), [device]);
  // The owner allowed it: sign the grant with this device's key, send it to the machine, then repeat what was refused (net/useGrantFlow.ts).
  // ADR-0199 step 2b: an image for a chat agent asks the prompt OK, not typing (net/grant.ts); the chat agents are known further down.
  const chatAgents = useRef<ReadonlySet<string>>(new Set());
  const isChatAgent = useCallback((node: string, agentId: string) => chatAgents.current.has(`${node}/${agentId}`), []);
  const grants = useGrantFlow({ command: api?.command, device, sign: signHere, chatAgent: isChatAgent });
  // t-3728: the OK a terminal's own bar asks for when its machine refused typing (terminal/TypingBar.tsx): signed and sent here, then
  // the bar types the held keys. The owner's window gives it (an older hub names no role: its one person is the owner, as for
  // forgetting a machine), and since t-3777 a member's too, for an agent in its own projects or one of those projects: the hub lets
  // those through and refuses the whole machine, so a member's bar offers no machine-wide choice (TypingOwnerContext). A viewer's
  // window gives none.
  const owner = role === 'owner' || role === 'unspecified';
  const grantor = owner || role === 'member';
  const giveTypingOk = useMemo<GiveTypingOk | undefined>(() => (api && signHere && grantor
    ? async (node, ask) => { await api.command(node, { grantCreate: await signHere(node, ask) }); grantsChanged(node); }
    : undefined), [api, signHere, grantor]);
  // t-3728: the machines' grants for the typing chip in each agent's pane (terminal/TypingGrantChip.tsx), read once per machine for all
  // its panes, and ending one (no signature needed). The owner's window and a member's: the hub shows a member only the grants of its
  // own projects and ends only those (t-3777); it refuses a viewer's list and End and writes each refusal down (ADR-0106).
  const grantReads = useMemo(() => (api && grantor ? new GrantReads(async (m) => (await api.command(m, { grantList: {} })).grantList?.grants ?? []) : undefined), [api, grantor]);
  useEffect(() => () => grantReads?.close(), [grantReads]);
  // t-3777: this person's devices (the hub's device list, and this one before the list is read), by which the chip knows the grants
  // they signed themselves: it prefers those and extends only those.
  const mineIds = [...new Set([device?.id ?? '', ...mine.map((d) => d.deviceId ?? '')])].filter(Boolean).sort().join('\n');
  const mineSet = useMemo<ReadonlySet<string>>(() => new Set(mineIds ? mineIds.split('\n') : []), [mineIds]);
  // t-3818: the typing grants a machine lost while it was away (a restart ends them), offered again in one card, once.
  const [lostGrants, setLostGrants] = useState<readonly { machine: string; lost: LostGrant[] }[]>([]);
  useEffect(() => grantReads?.onLost((machine, lost) => setLostGrants((l) => [...l.filter((x) => x.machine !== machine), { machine, lost }])), [grantReads]);
  const forgetLost = useCallback((machine: string) => setLostGrants((l) => l.filter((x) => x.machine !== machine)), []);
  const typingGrants = useMemo<TypingGrants | undefined>(() => (api && grantReads ? {
    list: (m) => grantReads.list(m),
    // t-5452: a grant this window ends is no longer this device's to offer again (terminal/signedHere.ts).
    end: async (m, id) => { await api.command(m, { grantRevoke: { grantId: id } }); forgetSigned(m, id); },
    mine: mineSet,
  } : undefined), [api, grantReads, mineSet]);
  // ADR-0041 Amendment C (t-3922): each machine's typing report (the demo machines' with no hub) for the bar's "Never ask" sheet, kept the same while no report, link or
  // offline time changes (an online machine's last-heard time moves on every event and the sheet does not show it).
  const typingSeenKey = JSON.stringify((live ? machines(live) : shownDemoMachines).flatMap((m) => (m.typing ? [[m.id, m.typing, m.online, m.online ? 0 : m.lastSeenMs]] : [])));
  const machineTyping = useMemo<ReadonlyMap<string, MachineTypingSeen>>(() => new Map((JSON.parse(typingSeenKey) as [string, MachineTypingSeen['typing'], boolean, number][])
    .map(([id, typing, online, lastSeenMs]) => [id, { typing, online, lastSeenMs }])), [typingSeenKey]);
  const grantAsk = grants.question;
  // ADR-0061: this browser registers its key and name with the hub on every connection (a candidate for the person's machines, never
  // trust by itself), then follows the person's devices: which wait for an approval, which machines trust which.
  const refreshDevices = useCallback(async () => {
    if (!api) return;
    try {
      const next = (await api.command('', { deviceList: {} })).deviceList ?? { devices: [] };
      setDirectory((current) => updateDirectory(current, next));
    } catch { /* an older hub has no device list */ }
  }, [api]);
  liveTrusted.current = live?.trusted;
  useEffect(() => {
    if (!api || !device || !live) return;
    let stop = false;
    void signRegistration(device, browserName(), Date.now()).then((r) => api.command('', { deviceRegister: r }))
      .catch(() => undefined).then(() => { if (!stop) void refreshDevices(); });
    const timer = setInterval(() => { void refreshDevices(); }, 15_000);
    return () => { stop = true; clearInterval(timer); };
  }, [api, device, live !== undefined, refreshDevices]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => watchDirectory(mine, device, setPrints, setProven), [mine, device]);
  const askApproval = useCallback(async (): Promise<boolean> => {
    if (!api || !device) return false;
    try { await api.command('', { deviceAskApproval: await signAsk(device, Date.now()) }); void refreshDevices(); return true; } catch { return false; }
  }, [api, device, refreshDevices]);
  const approveDevice = useCallback(async (d: DeviceInfo, nodes: string[]): Promise<boolean> => {
    if (!api || !device || !d.deviceId || !d.publicKey) return false;
    try {
      const endorsement = await signEndorsement(device, { deviceId: d.deviceId, publicKey: d.publicKey, name: d.name ?? '' }, nodes, Date.now());
      await api.command('', { deviceEndorse: { endorsement } });
      void refreshDevices();
      return true;
    } catch { return false; }
  }, [api, device, refreshDevices]);
  const removeDevice = useCallback(async (id: string): Promise<Removal> => {
    if (!api || !device) return false;
    try {
      const ok = await api.command('', { deviceRevoke: { revocation: await signRevocation(device, id, Date.now()) } });
      void refreshDevices();
      return removalResult(ok);
    } catch (e) { return removeFailure(e); }
  }, [api, device, refreshDevices]);
  const trustedOn = device ? trustedBy(live?.trusted, device.id) : [];
  const waiting = device && trustedOn.length ? waitingForApproval(mine, device.id).filter((d) => !later.has(d.deviceId ?? '') && proven.has(d.deviceId ?? '')) : [];
  // t-606: an ACP agent waiting to be signed in on a machine that signs agents in from the window; the owner's, with this device.
  const hubLocalNode = useRef<string | undefined>(undefined);
  const signInMachines = live ? machines(live) : [];
  const nextSignIn = hub && live && changes && device && ownsMachines(role)
    ? [...(live.signIns?.values() ?? [])].find((p) => !signInLater.has(`${p.node}/${p.agentId}`) && canSignIn(signInMachines.find((m) => m.id === p.node)))
    : undefined;
  const shownSignIn = signing ?? nextSignIn;
  // ADR-0086 step 2 (M3.9): the owner's full window asks the hub for the record it would publish next, when it connects, when the
  // record in force changes and now and then (the hub's addresses can change), and shows it to confirm when it says something new.
  const recordOwner = !!(hub && api && device && ownsMachines(role) && live !== undefined);
  // ADR-0172 (t-6009): the GitHub tab names a binding's machine and offers the owner's connect through a machine's own gh login.
  const liveMachines = useMemo(() => (live ? machines(live) : []), [live]);
  // ADR-0199 (t-11708): which agent panes take a pasted or dropped image, and how it goes to their machine. A viewer's window takes none.
  // The kinds' `[paste]` answer is read once per machine that offers `agent.attach.v1` (net/pasteKinds.ts).
  const pasteVersion = useSyncExternalStore(pasteKinds.subscribe, pasteKinds.version, pasteKinds.version);
  useEffect(() => {
    if (!api || !changes) return;
    for (const m of liveMachines) {
      if (m.online && m.capabilities?.includes(AGENT_ATTACH_CAPABILITY)) pasteKinds.load(m.id, api.command);
      else pasteKinds.forget(m.id);
    }
  }, [api, changes, liveMachines]);
  const paneImages = useMemo<PaneImagesLookup | undefined>(() => {
    if (!api || !changes) return undefined;
    const byId = new Map(liveMachines.map((m) => [m.id, m]));
    return (a) => paneImagesFor(a, byId, api.command, onGrantsChanged, pasteKinds.of);
  // eslint-disable-next-line react-hooks/exhaustive-deps -- pasteVersion moves whenever a machine's kinds are read
  }, [api, changes, liveMachines, pasteVersion]);
  // ADR-0199 step 2b: which chat composers take images (the same machines and kinds' answer; a viewer's window, with no `changes`, none).
  const composerImages = useMemo<ComposerImagesLookup | undefined>(() => {
    if (!api || !changes) return undefined;
    const byId = new Map(liveMachines.map((m) => [m.id, m]));
    return (a) => composerImagesFor(a, byId, api.command, pasteKinds.of);
  // eslint-disable-next-line react-hooks/exhaustive-deps -- pasteVersion moves whenever a machine's kinds are read
  }, [api, changes, liveMachines, pasteVersion]);
  const projectGitHub = useMemo(() => (api ? { command: api.command, live: link === 'live', device, machines: liveMachines, owner: ownsMachines(role) } : undefined),
    [api, link, device, liveMachines, role]);
  useRegisterTakeOver(recordOwner ? api?.command : undefined, device, recordOwner, !hub); // ADR-0086 Amendment B (t-947): "Let this machine take over"
  // ADR-0170 (t-5861 step 4): "Let agents start agents" on the owner's machine cards, for the projects checked out on each machine.
  useRegisterStartGrants(recordOwner ? api?.command : undefined, device, recordOwner, (node) => {
    if (!live) return [];
    const checkouts = new Set([...live.checkouts.values()].filter((p) => p.nodeId === node).map((p) => p.projectId.toLowerCase()));
    return projectChoices(live).filter((p) => p.node === node).map((p) => ({
      projectId: p.projectId, name: (p.path ?? '').split(/[\\/]/).filter(Boolean).pop() ?? p.projectId,
      path: p.path ?? '', checkout: checkouts.has(p.projectId.toLowerCase()),
    }));
  });
  // ADR-0086 Amendment E (t-3558 S3b): automatic take-over, while the hub states it; the hub's own machine is read when the owner presses.
  hubLocalNode.current = signInMachines.find((m) => m.hubLocal)?.id;
  useRegisterAutoTakeover(recordOwner ? api?.command : undefined, device, recordOwner && hubCapabilities.includes(AUTO_TAKEOVER_CAPABILITY),
    () => hubLocalNode.current, live?.hubRecord ?? undefined);
  // ADR-0156 slice 1 (t-2286): a project's plan limit settings, while the hub offers them to this window (the owner of the whole hub).
  useRegisterProjectQuota(api?.command, device, link === 'live' && role === 'owner' && hubCapabilities.includes(QUOTA_SHARE_CAPABILITY));
  // ADR-0019 Amendment C (t-5509 slice 3): the newer Agora your Agora knows of, for the owner of the whole hub (the hub offers it only there).
  useRegisterHubRelease(api?.command, link === 'live' && role === 'owner' && hubCapabilities.includes(HUB_RELEASES_CHECK_CAPABILITY));
  useEffect(() => {
    const mode = !hub ? demoRelease() : undefined;
    if (!mode) return undefined;
    const { access, view } = demoHubRelease(mode);
    setHubRelease(access, view);
    return () => setHubRelease(undefined);
  }, [hub]);
  // ADR-0156 slice 2 (t-2155): every window may read a project's plan limits; the hub answers the owner and those who hold the project.
  useRegisterQuotaView(api?.command, link === 'live' && hubCapabilities.includes(QUOTA_VIEW_CAPABILITY), role === 'owner');
  // t-3741: Team chat's composer, while the hub offers it to this window (the owner's and members', never a viewer's).
  useRegisterTeamChatPost(api?.command, link === 'live' && role !== 'viewer' && hubCapabilities.includes(TEAM_CHAT_POST_CAPABILITY));
  // The demo window's composer under `?demo-team-post` or `?demo-mailbox` (screenshots): nothing is sent.
  useEffect(() => {
    if (hub || !demo || (!demo.demoTeamPost() && !demo.demoMailbox())) return undefined;
    setTeamChatPostAccess(demo.demoTeamChatPost);
    return () => setTeamChatPostAccess(undefined);
  }, [hub, demo]);
  const recordInForce = live?.hubRecord;
  const recordInForceKey = recordInForce ? `${String(recordInForce.epoch ?? 0)}/${String(recordInForce.serial ?? 0)}` : '';
  useEffect(() => {
    if (!recordOwner || !api) { setRecordDraft(undefined); return; }
    let stop = false;
    const ask = () => api.command('', { hubRecordDraft: {} })
      .then((ok) => { if (!stop) setRecordDraft(ok.hubRecordDraft?.record ?? undefined); }, () => { if (!stop) setRecordDraft(undefined); });
    void ask();
    const timer = setInterval(() => { void ask(); }, 10 * 60_000);
    return () => { stop = true; clearInterval(timer); };
  }, [api, recordOwner, recordInForceKey]);
  const recordDraftKey = recordDraft ? [recordDraft.groupId, String(recordDraft.epoch ?? 0), recordDraft.hubName, ...(recordDraft.addresses ?? []), recordDraft.caFingerprint].join('\u0000') : '';
  const recordToConfirm = recordToOffer(recordDraft, recordInForce, recordLater.has(recordDraftKey));
  const confirmRecord = async (): Promise<string | undefined> => {
    if (!api || !device || !recordDraft) return 'hub-record-failed';
    try {
      await api.command('', { hubRecordPublish: { record: await signHubRecord(device, recordDraft, hubNow()) } });
      return undefined;
    } catch (e) {
      const code = (e as { code?: string }).code;
      // Another window confirmed one first, or the addresses moved: ask for the draft again.
      if (code === 'hub.record_stale' || code === 'hub.record_conflict') {
        void api.command('', { hubRecordDraft: {} }).then((ok) => setRecordDraft(ok.hubRecordDraft?.record ?? undefined), () => undefined);
      }
      return hubRecordFailureKey(code);
    }
  };
  const signInOutcome = shownSignIn ? live?.signInsEnded?.find((x) => x.key === `${shownSignIn.node}/${shownSignIn.agentId}`)?.outcome : undefined;
  const sendSignIn = async (p: PendingSignIn, m: SignInMethodV): Promise<{ code?: string; params?: Record<string, string>; terminalId?: string }> => {
    if (!api || !device) return { code: 'protocol.capability_missing' };
    try {
      const s = await signSignIn(device, p, m);
      const ok = await api.command(p.node, { agentSignIn: s });
      setSigning(p);
      return { terminalId: ok.agentSignInAccepted?.terminalId ?? '' };
    } catch (e) { return { code: (e as { code?: string }).code ?? 'error', params: stringParams(e) }; }
  };
  const others: MyDevice[] = mine.filter((d) => d.deviceId && d.deviceId !== device?.id).map((d) => ({
    id: d.deviceId ?? '', name: d.name ?? '', fingerprint: prints.get(d.deviceId ?? '') ?? '', lastUsedMs: num(d.lastUsedMs),
    signIns: d.signIns ?? undefined, sameSignIn: d.sameSignIn ?? undefined,
    trustedOn: trustedBy(live?.trusted, d.deviceId ?? ''), waiting: num(d.approvalAskedMs) > 0, removed: num(d.revokedMs) > 0,
  }));
  const asked = num(mine.find((d) => d.deviceId === device?.id)?.approvalAskedMs) > 0;
  // This browser's device was removed by the owner: it can never be registered again (audit F493), so it may start again with a new key,
  // which then waits for approval like any new browser.
  const removedHere = !!device && num(mine.find((d) => d.deviceId === device.id)?.revokedMs) > 0;
  const startAgain = useCallback(async (): Promise<boolean> => {
    const store = indexedDbStore();
    if (!store) return false;
    try { setDevice(await newDevice(store)); return true; } catch { return false; }
  }, []);
  // ADR-0114 step 3: the plugins installed on the hub and this person's grants, read once this window is connected (again after a sign-in).
  useEffect(() => {
    if (!api) { void pluginStore.attachHub(undefined); return; }
    if (live !== undefined) void pluginStore.attachHub({ command: (body) => api.command('', body) });
  }, [api, live !== undefined]); // eslint-disable-line react-hooks/exhaustive-deps
  // F519014: a plugin grant change whose answer was lost is read again from the hub once the link is back.
  useEffect(() => { if (link === 'live') void pluginStore.linkBack(); }, [link]);
  // What the agents cost so far, asked for by the owner's window only (#1044).
  const usage = useUsageReport(api, live !== undefined, pairing.owner);
  // ADR-0113 decision 6: the theme editor asks this hub for its community theme catalog once the window has the hub's first view (a
  // question sent before the link is open is refused), and the demo window has a sample one.
  const viewed = live !== undefined;
  const onlineNodes = live ? machines(live).filter((m) => m.online).map((m) => m.id).join('\n') : '';
  const knownKinds = useKnownKinds(api, viewed, onlineNodes, loadKinds);
  // t-3816: the typing chips read their machine's grants again after the link or a machine comes back (a restart ends them).
  useGrantRereads(link, onlineNodes);
  // ADR-0122: Settings → Shared, for the owner once the hub's first view came; this device signs each publish and removal.
  const sharedSource = useMemo(() => (api && viewed && ownsMachines(role) && device
    ? sharedSourceFor((body) => api.command('', body as CommandBody) as Promise<Record<string, unknown>>, device) : undefined), [api, viewed, role, device]);
  const sharedProjects = useMemo(() => {
    const byId = new Map<string, string>();
    for (const p of live ? projectChoices(live) : []) if (!byId.has(p.projectId)) byId.set(p.projectId, (p.path ?? '').split(/[\\/]/).filter(Boolean).pop() ?? p.projectId);
    return [...byId].map(([projectId, label]) => ({ projectId, label })).sort((a, b) => a.label.localeCompare(b.label));
  }, [live]);
  const previewFrom = useRef<{ hash: string; node?: string }>({ hash: '#/' });
  // S7a (t-11055): the agent's screen the phone's Clipboard was opened from, where its Back returns (none after a reload: the list).
  const clipboardFrom = useRef<string | undefined>(undefined);
  const trail = useRef<Trail>({ at: hash });
  trail.current = followHash(trail.current, hash);
  const [consoleProject, selectConsoleProject] = useState<ConsoleProject>();
  useLayoutEffect(() => { selectConsoleProject(undefined); }, [hub?.url, hub?.token, role, device?.id]);
  // The phone's Preview route inherits the launch context. Resizing keeps it, navigating elsewhere replaces it.
  const previewContext = JSON.stringify([consoleProject?.id, hash === PHONE_PREVIEW ? previewFrom.current.hash : inPlace ? '#/' : hash || '#/']);
  const livePreviews = usePreviews(hub, api, live, role, device, onlineNodes, link === 'live' && hubCapabilities.includes(BOUND_PREVIEW_FEEDBACK), previewContext);
  const previews = livePreviews ?? (hub || !demo ? undefined : { state: demo.demoPreviewState, actions: demo.demoPreviewActions, machines: demo.demoMachines });
  // t-11886: the phone's More and its ⋯ link say what the window's More ⋯ says (phone/moreNews.ts).
  const offersNow = previews?.state.offers;
  const previewUnseenNow = !!previews?.state.unseen;
  useEffect(() => { publishMoreNews(offersNow ?? NO_OFFERS, previewUnseenNow); }, [offersNow, previewUnseenNow]);
  useEffect(() => { setCatalogSource(catalogAskFor(api, viewed, !!hub)); }, [api, viewed, hub]);
  // ADR-0113 step 4: the person's themes, packs and theme choice, read from this hub once the window has its first view and kept the same
  // on all their devices; read again whenever the window comes back into view (another device may have changed them).
  useEffect(() => { themeSync.attach(api && viewed ? (body) => api.command('', body) : undefined, !!hub); }, [api, viewed, hub]);
  // ADR-0140: the names the person gave agents, kept the same on their devices the same way.
  useEffect(() => { agentNamesSync.attach(api && viewed ? (body) => api.command('', body) : undefined, !!hub); }, [api, viewed, hub]);
  // ADR-0113 (frame colours): the colours chosen for machines and projects, the fifth settings key, on the same terms and under the same
  // switch as the themes (off: nothing is read or written).
  useEffect(() => { attachFrameColours(api && viewed ? (body) => api.command('', body) : undefined, !!hub); }, [api, viewed, hub]);
  // ADR-0157: the person's project list, the third settings key, on the same terms.
  useEffect(() => { projectsSync.attach(api && viewed ? (body) => api.command('', body) : undefined, !!hub); }, [api, viewed, hub]);
  // ADR-0096: the person's Helper presets, the fourth settings key, on the same terms.
  useEffect(() => { presetsSync.attach(api && viewed ? (body) => api.command('', body) : undefined, !!hub); }, [api, viewed, hub]);
  // ADR-0156 Amendment A: which machines the person called one account in Usage, on the same terms.
  useEffect(() => { accountsSync.attach(api && viewed ? (body) => api.command('', body) : undefined, !!hub); }, [api, viewed, hub]);
  // t-13484: what the person has read, on the same terms.
  useEffect(() => { readMarksSync.attach(api && viewed ? (body) => api.command('', body) : undefined, !!hub); }, [api, viewed, hub]);
  useEffect(() => {
    const back = () => { if (document.visibilityState === 'visible') { void themeSync.refresh(); void agentNamesSync.refresh(); void frameColoursSync.refresh(); void projectsSync.refresh(); void presetsSync.refresh(); void accountsSync.refresh(); } };
    // (A link that drops and comes back reads again too: below.)
    document.addEventListener('visibilitychange', back);
    // What was read (t-13484) also when the window only gains or loses the focus: a desk's window stays in view while the person reads on
    // their phone. Leaving sends what waits.
    const marks = () => { void readMarksSync.refresh(); };
    const on = ['focus', 'blur', 'visibilitychange'] as const;
    on.forEach((e) => window.addEventListener(e, marks));
    return () => { document.removeEventListener('visibilitychange', back); on.forEach((e) => window.removeEventListener(e, marks)); };
  }, []);
  // Only a return: the first time the link is live, the sign-in read above runs.
  const linkWas = useRef<'never' | 'live' | 'down'>('never');
  useEffect(() => {
    if (link === 'live' && linkWas.current === 'down' && viewed) { void themeSync.refresh(); void agentNamesSync.refresh(); void frameColoursSync.refresh(); void projectsSync.refresh(); void presetsSync.refresh(); void accountsSync.refresh(); void readMarksSync.refresh(); }
    if (link === 'live') linkWas.current = 'live';
    else if (linkWas.current === 'live') linkWas.current = 'down';
  }, [link, viewed]);
  useEffect(() => {
    if (!hub) return;
    // What can still have arrived of the session before (a late answer, an upload): another hub, or this one again, starts from nothing
    // (net/sessionMemory.ts; the rest went when that session ended, below).
    forgetSession('start');
    const bundle = watchBundle(bundleEntry(document));
    const c = connectLive({ url: hub.url, token: hub.token, onView: (v) => setLive(shown(v)),
      onState: (state) => { setLink(state); bundle.link(state === 'live'); }, onPair: pairing.dispatch, onRole: setRole, onPerson: (person) => { if (person) setDraftOwner(hub.url, person); setMyPersonId(person); setTellScope(person ? tellScope(hub.url, person) : undefined); }, onCapabilities: setHubCapabilities,
      onCloneProgress: (line) => cloneBoard.progress(line), onCloneFinished: (f) => cloneBoard.finished(f),
      onRejected: () => {
        forgetToken(hub.token);
        if (activeHub.current === hub) {
          clearReloadDrafts();
          setLive(undefined);
          setHub((current) => current === hub ? undefined : current);
        }
      },
      onGrantRequired: grants.request,
      onBehind: setBehind, measureLag: () => !phoneNow.current && document.visibilityState !== 'hidden' });
    setApi(c);
    // F518909: and when this session ends (Lock, a refused session, another hub), so nothing of it waits in memory behind the sign-in page;
    // F518910, F518911: nor what this window's state holds of it (a start window with its folder, kind, account and session, …).
    return () => { bundle.close(); c.close(); setApi(undefined); setRole('unspecified'); setHubCapabilities([]); setTellScope(undefined); forgetSession('end'); forgetSessionState(); };
  }, [hub, pairing.dispatch, grants.request]);
  // "Lock" in the title bar: this window's session ends at the hub and the sign-in screen comes back. Agents keep running.
  const lockNow = useCallback(() => {
    if (!hub) return;
    setLocked(true);
    clearReloadDrafts();
    copyHistory.clear();
    forgetToken(hub.token);
    setClipboardOpening(undefined);
    clipboardTarget.current = undefined;
    let finished = false;
    const finish = () => {
      if (finished) return;
      finished = true;
      void endSession(hub.token);
      if (activeHub.current === hub) {
        setLive(undefined);
        setHub((current) => current === hub ? undefined : current);
      }
    };
    if (!clipboard) { finish(); return; }
    // Give the signed clear a short chance to reach the hub before ending its session.
    const deadline = window.setTimeout(finish, 1000);
    void clipboard({ clear: {} }).catch(() => undefined).finally(() => {
      window.clearTimeout(deadline);
      finish();
    });
  }, [hub, clipboard]);
  // Signed in again (by a code, a passkey or an owner's approval): the next sign-in page is a plain one unless this window is locked again.
  useEffect(() => { if (hub) setLocked(false); }, [hub]);
  // t-6188: the history of copies belongs to the signed-in session: signing out (or losing the session) empties it.
  useEffect(() => { if (!hub) copyHistory.clear(); }, [hub]);
  // ADR-0067 rung 5: where this person is signed in, and ending one of those sessions. Stable per session, so the list loads once
  // when Settings opens and not at every live update.
  const token = hub?.token;
  const loadSessions = useCallback(() => (token ? listSessions(token) : Promise.resolve(undefined)), [token]);
  const endOwn = useCallback((id: string) => (token ? endOwnSession(token, id) : Promise.resolve('failed' as const)), [token]);
  // Settings › Sign-in's reach card reads when it opens and after a change, not at every render of the window (t-13635).
  const loadOwnReach = useCallback(() => (token ? loadReach(token) : Promise.resolve(undefined)), [token]);
  // Rung 4: while the hub is reachable at a public name the window says so, asked at sign-in and every minute after.
  const [publicNames, setPublicNames] = useState<readonly string[]>([]);
  useEffect(() => {
    setPublicNames([]);
    setPairListener(undefined);
    if (!token) return;
    let on = true;
    const ask = () => { void listSessions(token).then((r) => {
      if (!on || !r) return;
      setPublicNames((was) => (was.join('\n') === r.publicNames.join('\n') ? was : r.publicNames));
      setPairListener((was) => was?.token === token && was.loopbackOnly === r.loopbackOnly ? was : { token, loopbackOnly: r.loopbackOnly });
    }, () => {}); };
    ask();
    const timer = window.setInterval(ask, 60_000);
    return () => { on = false; window.clearInterval(timer); };
  }, [token]);
  // The idle lock does what Lock does: the session ends at the hub, so reloading the tab opens nothing; signing in again takes a code
  // (and the screen password from another machine) or a passkey.
  useEffect(() => {
    if (!hub || idle === 0) return;
    return watchIdle(idle, lockNow, window);
  }, [hub, idle, lockNow]);
  // ADR-0091: plan limits as the machines reported them (the demo data when there is no hub).
  const quotaList = useMemo(() => (hub ? (live ? quotaObs(live) : []) : demo?.demoQuota ?? []), [hub, live, demo]);
  const quotaMachines = useMemo(() => new Map((live ? machines(live) : hub ? [] : demo?.demoMachines ?? []).map((m) => [m.id, m.name] as const)), [hub, live, demo]);
  const readDefaultLogin = useMemo(() => api && device && role === 'owner' && link === 'live' ? async (node: string) => {
    const authorization = await signDirectory(device, node, 'default_login_kinds', '');
    const found = (await api.command(node, { agentDefaultLogin: { authorization } })).agentDefaultLogin;
    const accounts = [];
    const seen = new Set<string>();
    for (const tool of found?.tools?.slice(0, 64) ?? []) {
      const kind = tool.kind ?? '';
      if (!usableId(kind) || seen.has(kind)) continue;
      seen.add(kind);
      const name = tool.displayName || kind;
      try {
        const signed = await signDirectory(device, node, 'default_login', '', kind);
        const ok = await api.command(node, { agentDefaultLogin: { kind, authorization: signed } });
        accounts.push({ kind, name, login: ok.agentDefaultLogin ?? undefined });
      } catch {
        accounts.push({ kind, name, login: undefined });
      }
    }
    return accounts;
  } : undefined, [api, device, role, link]);
  const loginInventory = useMemo(() => JSON.stringify(live ? machines(live).map((m): LoginMachine => ({
    id: m.id, name: m.name, online: m.online, supported: m.capabilities?.includes('agent.default_login.v1') ?? false,
  })) : []), [live]);
  // The names the person gave agents in this window: a new one rebuilds everything named from `tiles()`.
  const agentNames = useAgentNamesVersion();
  const agents = useMemo(() => {
    if (!hub) return demo ? withOwnNames(demo.demoNoMail() ? demo.withDemoReach(demo.demoAgents) : demo.demoAgents, agentNames) : [];
    if (!live) return [];
    // ADR-0094: a kind's display name as its machine last reported it (Settings → Agents keeps that list), for "Claude Code in Shell".
    const kindOf = (node: string, kind: string) => knownKinds.get(node)?.kinds.find((k) => k.kind === kind);
    return tiles(live, (node, kind) => {
      const name = kindOf(node, kind)?.name;
      return name ? plainText(name, 40) : undefined;
    }, (node, kind) => kindOf(node, kind)?.provider, (node, kind) => { const level = kindOf(node, kind)?.level; return level ? runsAs(level) : undefined; });
  }, [hub, live, knownKinds, agentNames, demo]);
  // Keyed by the hub-wide agent id `<node>/<agent>`, the same string as `machineKey(agent)` + '/' + the node's own id that an upload names
  // (composerImagesFor). An agent whose kind of view is not known yet counts as a terminal: the question then asks typing, and the machine
  // still asks the prompt OK for the message itself (agent-249's read: it fails safe).
  const chatAgentSet = useMemo(() => new Set(agents.filter((a) => a.terminal === false).map((a) => a.id)), [agents]);
  chatAgents.current = chatAgentSet;
  const everyone = useMemo<EveryoneAccess | undefined>(() => {
    if (!live || !api || !canMessageEveryone(role, link === 'live', hubCapabilities)) return undefined;
    return { fleet: agents, machines: liveMachines, runs: live.agents, history: live.everyone ?? [], post: everyonePost(api.command) };
  }, [live, api, role, link, hubCapabilities, agents, liveMachines]);
  // ADR-0150: "Copy last reply", offered where the agent's machine publishes the capability and said its kind has a reply reader. Every
  // role may read it (it is text the person could already read on screen); the machine answers whoever may watch the agent.
  const lastReplyAccess = useMemo((): LastReplyAccess | undefined => {
    // The development page's demo window: its terminal agents answer with a sample reply (nothing is sent).
    if (!hub && import.meta.env.DEV) return { offered: (a) => a.terminal !== false && !a.closed && !!a.machineId, read: async () => ({ text: loadedDemo().demoLastReply, cut: false }) };
    if (!hub || !api || !live) return undefined;
    const caps = new Map(machines(live).map((m) => [m.id, m.capabilities]));
    return {
      offered: (a) => offersLastReply(a, (node) => caps.get(node), (node, kind) => !!knownKinds.get(node)?.kinds.find((k) => k.kind === kind)?.lastReply),
      read: async (a) => {
        if (!a.machineId) return { code: 'agent.not_found' };
        const agentId = a.id.slice(a.id.indexOf('/') + 1);
        try {
          const ok = await api.command(a.machineId, { agentLastReply: { agentId } });
          return { text: ok.agentLastReply?.text ?? '', cut: !!ok.agentLastReply?.cut };
        } catch (e) { return { code: (e as { code?: string }).code ?? 'hub.unreachable' }; }
      },
    };
  }, [hub, api, live, knownKinds]);
  // ADR-0168 (t-5520 S3): a Chat view beside a terminal agent's Terminal, offered where its machine publishes the capability and said its
  // kind has a session file it reads. The machine answers whoever may watch the agent, as for its terminal.
  const transcriptOffer = useMemo((): ((a: AgentTileModel) => boolean) | undefined => {
    // The development page's demo window: its terminal agents show a sample conversation (`demoChatOf`; nothing is read).
    if (!hub && import.meta.env.DEV) return (a) => a.terminal !== false && !a.closed && !!a.machineId;
    if (!hub || !api || !live) return undefined;
    const caps = new Map(machines(live).map((m) => [m.id, m.capabilities]));
    return (a) => offersTranscript(a, (node) => caps.get(node), (node, kind) => !!knownKinds.get(node)?.kinds.find((k) => k.kind === kind)?.transcript);
  }, [hub, api, live, knownKinds]);
  // ADR-0095 step 2: "Give to an agent" on a Backlog task, from its board card or the command palette (a hub window only).
  // Step 3: "Start a new agent for this task" opens the ordinary start window with the same choices and the same signed command.
  const locations = useMemo(() => live ? projectLocations(live) : [], [live]);
  const [anchorWorkspaces, setAnchorWorkspaces] = useState<ReadonlyMap<string, string>>(() => new Map());
  const anchorWorkspaceKeys = useMemo(() => {
    if (!live || ![...live.tasks.values()].some(task => task.anchor?.context?.workspaceId)) return '';
    return JSON.stringify([...new Set([...live.workspaces.keys(), ...live.worktrees.keys()])].sort());
  }, [live]);
  useEffect(() => {
    let current = true;
    if (!anchorWorkspaceKeys || !globalThis.crypto?.subtle) {
      setAnchorWorkspaces(new Map());
      return;
    }
    const ids: string[] = JSON.parse(anchorWorkspaceKeys);
    void Promise.all(ids.map(async id => {
      const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(`task-workspace-v1\0${id}`));
      const key = Array.from(new Uint8Array(digest), b => b.toString(16).padStart(2, '0')).join('');
      return [key, id] as const;
    })).then(entries => { if (current) setAnchorWorkspaces(new Map(entries)); }, () => {
      if (current) setAnchorWorkspaces(new Map());
    });
    return () => { current = false; };
  }, [anchorWorkspaceKeys]);
  // The development page and #/demo show sample boards (t-3703); a hub's window shows only its own.
  const boardList = useMemo(() => { void agentNames; return live ? boards(live, anchorWorkspaces) : hub ? [] : demo?.demoBoards ?? []; }, [live, hub, agentNames, anchorWorkspaces, demo]);
  // ADR-0130: the owner and members read accepted-task notices from their visible Review-enabled projects.
  const noticesOwner = !!api && role === 'owner';
  const noticeList = useProjectNotices(api?.command, live, role === 'owner' || role === 'member', link === 'live');
  // ADR-0130 Amendment B: every person's own notices (tasks they gave that were accepted), read by every role, as rows in Team chat too,
  // and (ADR-0169 Amendment B) the flows' messages to them.
  const personalList = usePersonalNotices(api?.command, live, link === 'live');
  const noticeRowList = useMemo(
    () => [
      ...noticeRows(noticeList, boardList), ...personalRows(personalList.notices, boardList), ...flowRows(personalList.flows, boardList),
      ...(hub || !demo ? [] : demo.demoFlowMessages()),
    ].sort((a, b) => b.atMs - a.atMs),
    [noticeList, personalList, boardList, hub, demo],
  );
  const readNotices = useMemo(() => (api && noticesOwner ? (projectId: string) => readNoticeSettings(api.command, projectId) : undefined), [api, noticesOwner, link === 'live']); // eslint-disable-line react-hooks/exhaustive-deps
  const boardNotices = useMemo<BoardNoticesApi | undefined>(() => (api && readNotices ? {
    channels: (projectId) => (live ? projectChannels(live, projectId) : []),
    read: readNotices,
    save: link === 'live' ? (projectId, read, channel, dispatcher) => saveNoticeChannel(api.command, projectId, read, channel, dispatcher) : undefined,
  } : undefined), [api, readNotices, live, link]);
  // ADR-0131: automatic pickup, the owner's on each Review-enabled board card and on its open tasks.
  const readPickupFor = useMemo(() => (api && noticesOwner ? (projectId: string) => readPickup(api.command, projectId) : undefined), [api, noticesOwner, link === 'live']); // eslint-disable-line react-hooks/exhaustive-deps
  const boardPickup = useMemo<BoardPickupApi | undefined>(() => (api && readPickupFor ? {
    machines: (projectId) => {
      const folders = projectBoard(boardList, projectId)?.folders ?? [];
      return [...new Map(folders.map((f) => [f.nodeId, { id: f.nodeId, name: f.machine }])).values()];
    },
    kinds: (projectId) => pickupAgentKinds(agents, projectId),
    read: readPickupFor,
    save: link === 'live' ? (projectId, next) => savePickup(api.command, projectId, next) : undefined,
    mark: link === 'live' ? (projectId, taskId, eligible) => markPickup(api.command, projectId, taskId, eligible) : undefined,
  } : undefined), [api, readPickupFor, boardList, agents, link]);
  // ADR-0125 Amendment C (t-6479): the owner turns a shared board's Review on or off, where the hub answers it (offered to that window only).
  const reviewSwitch = !!api && role === 'owner' && hubCapabilities.includes(REVIEW_SET_CAPABILITY);
  const boardReviewSwitch = useMemo<BoardReviewSwitchApi | undefined>(() => (api && reviewSwitch ? {
    ...(link === 'live' ? { set: (projectId: string, enabled: boolean) => setReview(api.command, projectId, enabled) } : {}),
  } : undefined), [api, reviewSwitch, link]);
  // ADR-0163 (t-6186, t-6360): the machines whose own board takes the owner's edits, as keys, so the edit API changes only when those sets do.
  const stageNodesKey = useMemo(() => live ? machines(live).filter((m) => m.capabilities?.includes(BOARD_STAGE_CAPABILITY)).map((m) => m.id).sort().join('\n') : '', [live]);
  const finishNodesKey = useMemo(() => live ? machines(live).filter((m) => m.capabilities?.includes(BOARD_FINISH_CAPABILITY)).map((m) => m.id).sort().join('\n') : '', [live]);
  // t-6381 (#1279): and the machines that read a card on their own board for a window, so its details open there (the owner's and a member's).
  const readNodesKey = useMemo(() => live ? machines(live).filter((m) => m.capabilities?.includes(TASK_READ_LOCAL_CAPABILITY)).map((m) => m.id).sort().join('\n') : '', [live]);
  // ADR-0195 (t-12065): and the machines that keep the review-dependency rule on their own board, so Accept waits there as on the hub's.
  const reviewDepsNodesKey = useMemo(() => live ? machines(live).filter((m) => m.capabilities?.includes(BOARD_REVIEW_DEPS_CAPABILITY)).map((m) => m.id).sort().join('\n') : '', [live]);
  const boardEditing = useMemo(() => {
    if (!api || link !== 'live' || (role !== 'owner' && role !== 'member')) return undefined;
    const nodes = (key: string) => new Set(key ? key.split('\n') : []);
    const stage = role === 'owner' ? stageNodesKey : '';
    const finish = role === 'owner' ? finishNodesKey : '';
    // ADR-0163 Amendment B: a finish on a machine's own board is signed by this window's device; without one it offers none there.
    const signer = device ? { device, hubSigned: hubCapabilities.includes(BOARD_FINISH_SIGNED_CAPABILITY) } : undefined;
    return { ...boardEditApi(api.command, hubCapabilities, role),
      ...(stage || finish || readNodesKey ? { machine: machineBoardEditApi(api.command, nodes(stage), nodes(finish), nodes(readNodesKey), signer, nodes(reviewDepsNodesKey)) } : {}) };
  }, [api, link, role, hubCapabilities, stageNodesKey, finishNodesKey, readNodesKey, reviewDepsNodesKey, device]);
  // F518994: over a dropped link an open task dialog goes on with the last live edits of this session, refused unsent (net/overLink.ts).
  const boardEditHeld = useHeldOverLink(boardEditing, hub, link === 'live', !!live, awayBoardEdit);
  const boardEditAway = boardEditing ? undefined : boardEditHeld;
  // ADR-0039 Amendment E: the hub offers `board.recover.v1` to the owner of the whole hub alone.
  const boardRecover = useMemo(() => api && link === 'live' && role === 'owner'
    ? boardRecoverApi(api.command, hubCapabilities) : undefined, [api, link, role, hubCapabilities]);
  // ADR-0039 Amendment F: every other person on a live hub may ask only whether a board of their project could not be read.
  const boardNotice = useMemo(() => api && link === 'live' ? boardNoticeApi(api.command, hubCapabilities) : undefined, [api, link, hubCapabilities]);
  // ADR-0155: the Team tab, once the hub speaks `team.v1` (its `Welcome`): it routes a local board's team commands to that board's node
  // only when the node offers it, so the window never reads node capabilities for the team.
  // t-6005: flows. The demo window (`?demo-flow`) has its own source; a live window's offers a board's flow once its writer offers
  // `flow.v1` (S5b). Only the owner, with a device key, sets one up or stops it (the writer checks both).
  const demoFlowSource = useDemoFlowSource(!hub && demoFlowOn());
  const [flowsHidden, setFlowsHidden] = useState<ReadonlyMap<string, string>>(() => new Map());
  const liveFlowSourceValue = useMemo<FlowSource | undefined>(() => {
    if (!hub || !live || link !== 'live') return undefined;
    const owner = !!api && role === 'owner' && !!device;
    return liveFlowSource({
      changes: live.flows, boards: boardList, hubCapabilities, machines: machines(live), teams: live.teams, agents, owner,
      version: live.flows?.size ?? 0, dismissed: flowsHidden, quota: quotaList,
      dismiss: (key: string, which: string) => setFlowsHidden((held) => new Map(held).set(key, which)),
      ...(device ? { device: { id: device.id, name: browserName() } } : {}),
      ...(api && owner ? { send: (r: { node: string; body: CommandBody }) => api.command(r.node, r.body) } : {}),
      ...(device && owner ? {
        sign: (r: FlowEnableRequestFields) => signFlowEnable(device, r, r.issuedAtMs ?? hubNow()),
        signSpecialist: (r: SpecialistEnableRequest) => signSpecialistFlowEnable(device, r, r.issuedAtMs ?? hubNow()),
      } : {}),
      ...(api && owner && hubCapabilities.includes(REVIEW_SET_CAPABILITY)
        ? { setReview: (projectId: string, enabled: boolean) => setReview(api.command, projectId, enabled) } : {}),
    });
  }, [hub, live, link, api, role, device, boardList, hubCapabilities, agents, flowsHidden, quotaList]);
  // F518993: over a dropped link the flows keep the last live source of this session, with nothing it may send (flows/flowSource.ts).
  const flowOverLink = useFlowSourceOverLink(liveFlowSourceValue, hub, link === 'live', !!live);
  const flowSource = demoFlowSource ?? flowOverLink;
  const teamSource = useMemo<TeamSource | undefined>(() => {
    if (!hub || !live || link !== 'live') return undefined;
    const list = machines(live);
    const online = new Set(list.filter((m) => m.online).map((m) => m.id));
    return {
      teams: live.teams, agents, online,
      // t-2128 follow-up: whom each machine trusts, so the leader's permission names the machines that keep it out.
      ...(live.trusted ? { trusted: live.trusted } : {}),
      // ADR-0174: the machines that keep a newer shared team than the hub's (only the owner's full window receives it).
      ...(live.teamRefusals ? { refusals: live.teamRefusals } : {}),
      // Only the owner changes a team (the writer checks it too).
      ...(api && role === 'owner' ? { send: (request: { node: string; body: CommandBody }) => api.command(request.node, request.body) } : {}),
      speaks: () => hubCapabilities.includes(TEAM_CAPABILITY),
      // A local board's writer is checked by team_target on the owner read.
      specialists: hubCapabilities.includes('team.specialists.v1'),
      // ADR-0155 point 11: the Team tab offers the Agora guide where Settings → Shared with agents is (the owner, with a device key).
      ...(sharedSource ? { shared: sharedSource } : {}),
      // ADR-0155 slice 2: the owner signs the leader's permission with this device's key, for a writer that keeps it.
      ...(api && role === 'owner' && device ? { grants: {
        offered: (board: { writer?: { id: string } }) => grantOffered(board, hubCapabilities, list),
        movesOnQuota: (board: { writer?: { id: string } }) => moveOnQuotaOffered(board, hubCapabilities, list),
        sign: (request: GrantRequest) => signTeamGrant(device, request),
      } } : {}),
    };
  }, [hub, live, link, agents, hubCapabilities, api, role, sharedSource, device]);
  // F518996: over a dropped link the Team tab and an open Start keep the last live source of this session, changes refused unsent.
  const teamOverLink = useHeldOverLink(teamSource, hub, link === 'live', !!live, awayTeamSource);
  const giveApi = useMemo<GiveApi | undefined>(() => {
    if (!hub || !api || !live || !changes) return undefined;
    const list = machines(live);
    return {
      agents, online: new Set(list.filter((m) => m.online).map((m) => m.id)),
      replacementNodes: new Set(list.filter(m => m.capabilities?.includes(BOARD_HISTORY_CAPABILITY) && m.capabilities.includes('task.dispatch_ref.v1')).map(m => m.id)),
      transferNodes: new Set(list.filter(m => m.online && TRANSFER_TARGET_CAPABILITIES.every(c => m.capabilities?.includes(c))).map(m => m.id)),
      machines: list.map((m) => ({ id: m.id, name: m.name })), send: (agent, task) => giveTask(api.command, agent, task),
      tasksFor: (agent) => tasksForAgent(boardList, agent, new Set(list.filter((m) => m.online).map((m) => m.id))),
      start: {
        projects: projectChoices(live), machines: list, trust: device ? { id: device.id, key: device.publicKeyHex } : undefined,
        askApproval: device ? { can: (node) => canBeApprovedOn(live.trusted, node, mine, device.id), ask: askApproval } : undefined,
        loadKinds, loadAccounts, inspect: inspectDirectory, list: listDirectory, launch: launchAgent,
      },
    };
  }, [hub, api, live, changes, agents, device, mine, askApproval, loadKinds, loadAccounts, inspectDirectory, listDirectory, launchAgent, boardList]);
  // Add a project to the left list (t-2306): where this window may start agents; a viewer gets none. The development page adds demo folders.
  const projectAdding = useMemo<ProjectAdding | undefined>(() => {
    if (hub && api && live && changes) return { machines: machines(live), known: projectChoices(live), inspect: inspectDirectory, list: listDirectory, ...(role === 'owner' ? { forgetFolder } : {}) };
    if (!hub && import.meta.env.DEV && demo) return {
      machines: demo.demoMachines, known: demo.demoProjects, list: async (_n, path) => demo.demoList(path),
      inspect: async (_n, path) => ({ path, projectId: `demo-${path.split(/[\\/]/).filter(Boolean).pop() ?? 'root'}`, gitRoot: path, branch: 'main', portable: false, previousProjectId: '' }),
    };
    return undefined;
  }, [hub, api, live, changes, inspectDirectory, listDirectory, role, forgetFolder, demo]);
  // docs/ux/sidebar-projects.md (t-2307): a project row's + and its menu's start entries, where this window may start agents. The start is
  // `launchAgent`'s with the start window's defaults; the start window opens, filled in, whenever something is not clear.
  const projectStarting = useMemo<ProjectStarting | undefined>(() => {
    // The development page: the demo machines; a start stays "Starting…" (no agent comes).
    if (!hub && import.meta.env.DEV && projectAdding && demo) return {
      machines: demo.demoMachines, known: demo.demoProjects, inspect: projectAdding.inspect, loadKinds: async () => DEMO_KINDS,
      launch: async () => ({ agentId: 'demo-starting' }),
      openStart: (at) => { startedAsTerminal.current = false; setStarting({ ...at }); },
    };
    if (!(hub && api && live && changes)) return undefined;
    return {
      machines: machines(live), known: projectChoices(live), inspect: inspectDirectory, loadKinds,
      launch: async (node, info, kind, settings) => {
        const r = await launchAgent(node, info, kind, false, false, { ids: [], confirmed: [], settings });
        // t-606: the machine keeps this start for its sign-in, on its card.
        if ('failure' in r && r.failure === SIGN_IN_CARD) { setSignInLater(new Set()); return undefined; }
        return r;
      },
      openStart: (at) => { startedAsTerminal.current = false; setStarting({ ...at }); },
    };
  }, [hub, api, live, changes, inspectDirectory, loadKinds, launchAgent, projectAdding]);
  const projectStarter = useProjectStarter(projectStarting, agents);
  const projectList = useProjectList();
  const giving = useGiveAsk();
  // What was heard of machines that do not take tasks belongs to one connection, and to a machine until it goes offline (an update restarts it).
  useEffect(() => { if (link === 'live') forgetGiveSupport(); }, [link]);
  useEffect(() => { if (giveApi?.online) forgetOffline(giveApi.online); }, [giveApi?.online]);
  // ADR-0132: what the hub publishes of each machine's link decides before any answer does.
  useEffect(() => { if (live) noteCapabilities(machines(live)); }, [live]);
  const giveSupport = useGiveSupport(); // machines heard not to take tasks drop out of the palette too
  const current = hash.startsWith('#/agent/') ? decodeHash(hash.slice('#/agent/'.length)) : undefined;
  const approvalsNow = live ? approvalList(live) : hub ? [] : demo?.demoApprovals ?? [];
  // F518533: once the request is closed on its machine, by this answer or another way, an answer nobody confirmed needs no more words.
  useEffect(() => { if (link === 'live' && live && noticeOver(notice, approvalList(live))) setNotice(undefined); }, [link, live, notice]);
  // F518660: that an answer came too late is said where it was given, not on every place the person goes to next.
  useEffect(() => { setNotice((n) => (n?.answered ? undefined : n)); }, [hash]);
  // On a phone a notice's link to an approval opens the agent that asks (ADR-0046, ADR-0067); answered already, the list.
  const redirect = phone ? approvalRedirect(phoneScreen(hash), approvalsNow, !hub || live !== undefined) : undefined;
  useEffect(() => { if (redirect) window.location.replace(redirect); }, [redirect]);

  // An agent's id here is the hub-wide key `<node>/<local id>`; its terminal is `t-<local id>` on that node.
  const terminal: TerminalSource | undefined = useMemo(() => {
    const at = current?.indexOf('/') ?? -1;
    if (!api || !current || at < 1) return undefined;
    return api.terminal(current.slice(0, at), `t-${current.slice(at + 1)}`);
  }, [api, current]);

  // One source per agent, kept for as long as the agent is on the wall, so a terminal keeps its connection when others change.
  const sources = useRef(new Map<string, TerminalSource>());
  useEffect(() => { sources.current.clear(); }, [api]);
  const terminalFor = useCallback((id: string): TerminalSource => {
    let s = sources.current.get(id);
    if (!s) {
      const at = id.indexOf('/');
      s = api && at > 0 ? api.terminal(id.slice(0, at), `t-${id.slice(at + 1)}`) : demoSource(agents.find((a) => a.id === id)?.preview ?? '');
      sources.current.set(id, s);
    }
    return s;
  }, [api, agents]);

  // A Changes view left open keeps its folder fresh on the machine (net/openChanges.ts).
  useEffect(() => { attachOpenChanges(api ? (node, body) => api.command(node, body) : undefined); return () => attachOpenChanges(undefined); }, [api]);
  const loadDiff = useCallback(async (a: AgentTileModel, path = ''): Promise<DiffSource> => {
    if (!api || !a.workspaceRef) return '';
    const ok = await api.command(a.workspaceRef.node, a.workspaceRef.directory ? { workspaceQuery: { workspaceId: a.workspaceRef.id, operation: 'diff', path } } : { gitDiff: { worktreeId: a.workspaceRef.id, path } });
    return diffSource(ok.gitDiff);
  }, [api]);

  // File access per workspace, kept stable so an open file browser does not reload when the fleet updates.
  const fileAccess = useRef(new Map<string, WorkspaceFiles>());
  useEffect(() => { fileAccess.current.clear(); }, [api]);
  const filesOf = useCallback((a: AgentTileModel): WorkspaceFiles | undefined => {
    const w = a.workspaceRef;
    if (!api || !w) return undefined;
    const key = `${w.node}/${w.id}`;
    let f = fileAccess.current.get(key);
    if (!f) {
      f = {
        list: async (path) => {
          const ok = await api.command(w.node, w.directory ? { workspaceQuery: { workspaceId: w.id, operation: 'list', path } } : { filesList: { worktreeId: w.id, path } });
          return (ok.filesList?.entries ?? []).map((e) => ({ name: e.name ?? '', isDir: !!e.isDir, size: Number(e.sizeBytes ?? 0), ...(e.secret ? { secret: true } : {}) }));
        },
        read: async (path) => (await api.command(w.node, w.directory ? { workspaceQuery: { workspaceId: w.id, operation: 'read', path } } : { filesRead: { worktreeId: w.id, path } })).filesRead?.data ?? new Uint8Array(),
      };
      fileAccess.current.set(key, f);
    }
    return f;
  }, [api]);

  // ADR-0090: an agent whose node answered a prompt in the rich form (`AgentPromptResult`, capability `chat.rich`) is remembered, so the
  // window offers Stop turn for it. A node without the capability answers with nothing and adds none.
  const [rich, setRich] = useState<ReadonlySet<string>>(() => new Set());
  // F518911: this window's state that belongs to one session (a person's data, or a window or question they opened), forgotten when the
  // session ends, beside forgetSession('end') (Lock, a refused session, another hub; never over a dropped link of the same session).
  // appSessionState.test.ts lists every useState of App: a new one goes here, or among the kept ones there with why.
  const forgetSessionState = () => {
    setShareFailures([]);
    setCardDesigns(false); setPalette(false); setClipboardOpening(undefined); setClipboardEnrollment(undefined); setClipboardDenied(false);
    setPluginsOpen(false); setBehind(false); setPairListener(undefined);
    setDirectory({ devices: [] }); setPrints(new Map()); setLater(new Set()); setSignInLater(new Set());
    setRecordDraft(undefined); setRecordLater(new Set()); setSigning(undefined); setProven(new Set()); setNotice(undefined);
    setUntrustedApprovals(new Map()); setStarting(false); setPublicNames([]); setAnchorWorkspaces(new Map());
    setFlowsHidden(new Map()); setFlowAsked(undefined); setRich(new Set());
  };
  // ADR-0199 step 2b: `attachmentIds` names images the composer uploaded to this agent's machine; set only when there are some (a composer
  // offers images only for a machine with `agent.attach.v1`, which reads the field).
  const sendPrompt = useCallback(async (a: AgentTileModel, text: string, attachmentIds?: readonly Uint8Array[], key?: string): Promise<PromptResult> => {
    if (!api || !a.workspaceRef) return { ok: false };
    try {
      const ok = await api.command(a.workspaceRef.node, { agentPrompt: { agentId: a.id.slice(a.id.indexOf('/') + 1), text,
        ...(attachmentIds && attachmentIds.length > 0 ? { attachmentIds: [...attachmentIds] } : {}) } }, key);
      const r = ok.agentPrompt;
      if (r) setRich((s) => (s.has(a.id) ? s : new Set(s).add(a.id)));
      return { ok: true, queued: !!r?.queued };
    } catch (e) { return { ok: false, code: (e as { code?: string }).code, params: stringParams(e), unanswered: answerLost(e as { code?: string; unanswered?: boolean }) }; }
  }, [api]);

  // ADR-0096: a ready agent's instruction, sent as its first message once it is in the view and between turns (readyAgent/instruction.ts).
  // Addressed by the agent's hub-wide key (`<node>/<agent>`), so a tile that does not know its workspace yet is still reached.
  const sendFirst = useCallback(async (key: string, text: string, requestKey?: string): Promise<FirstResult> => {
    const to = agentTarget(key);
    if (!api || !to) return { reached: false };
    try { await api.command(to.node, { agentPrompt: { agentId: to.agentId, text } }, requestKey); return { reached: true }; } catch (e) {
      return firstFailure((e ?? {}) as { code?: string; params?: Record<string, string>; unanswered?: boolean });
    }
  }, [api]);
  useEffect(() => {
    if (!live || link !== 'live') return;
    forgetMissingInstructions(agents);
    const run = () => {
      for (const { agent, text, key } of takeDue(agents)) {
        void sendFirst(agent.id, text, key).then(r => settleInstruction(agent.id, r.reached, Date.now(), r.typed, r.unanswered,
          { key, offline: r.offline, refused: r.refused }));
      }
    };
    run();
    return onInstructionDue(run);
  }, [agents, sendFirst, link, live]);

  // ADR-0090: the agent's own settings (model, mode, effort, ...) and ending its turn. Both are the user's own commands, addressed by the
  // hub-wide key the choice was made for; a node without the capability answers `protocol.capability_missing`, which reads as "no".
  const setConfig = useCallback(async (agentKey: string, configId: string, value: string): Promise<ActionResult> => {
    const to = agentTarget(agentKey);
    if (!api || !to) return false;
    try { await api.command(to.node, { agentSetConfig: { agentId: to.agentId, configId, value } }); return true; } catch (e) { return failure(to.node, e); }
  }, [api]);
  const cancelTurn = useCallback(async (agentKey: string, dropQueue: boolean): Promise<ActionResult | Refusal> => {
    const to = agentTarget(agentKey);
    if (!api || !to) return false;
    try { await api.command(to.node, { agentCancelTurn: { agentId: to.agentId, dropQueue } }); return true; } catch (e) { return refusalOf(e) ?? false; }
  }, [api]);
  // The approvals that wait now (hub-wide keys), so a control that sent a switch knows when its card is gone.
  const waitingApprovals = useMemo<ReadonlySet<string>>(() => new Set(live ? [...live.approvals.keys()] : []), [live]);
  // ADR-0197 (t-12005): a machine's jobs: reading a job's output (the hub lets the owner and a grant of the job's project), and the owner's
  // cancel (not signed: it only narrows).
  const jobActions = useMemo<JobActions>(() => (hub && api && link === 'live' ? {
    tail: async (node, jobId) => { const r = (await api.command(node, { jobTailRead: { nodeId: node, jobId: jobIdBytes(jobId) } })).jobTail; return { tail: r?.tail ?? '', cut: !!r?.cut }; },
    ...(ownsMachines(role) ? { cancel: async (node: string, jobId: string) => { await api.command(node, { jobCancel: { nodeId: node, jobId: jobIdBytes(jobId) } }); } } : {}),
  } : {}), [hub, api, link, role]);
  const chatActions = useMemo<ChatActions>(() => (hub && api && changes ? { setConfig, cancelTurn, rich, approvals: waitingApprovals } : {}), [hub, api, changes, setConfig, cancelTurn, rich, waitingApprovals]);

  // ADR-0058: the user's own switch of a chat agent's mode or model, among what the agent offered.
  // ADR-0058: the user's own switch of a chat agent's mode or model, among what the agent offered. Addressed by the hub-wide key the
  // choice was made for (never by whichever agent is on screen when the request goes out).
  const chooseOption = useCallback(async (agentKey: string, kind: 'mode' | 'model', id: string): Promise<ActionResult> => {
    const to = agentTarget(agentKey);
    if (!api || !to) return false;
    try {
      await api.command(to.node, kind === 'mode' ? { agentSetMode: { agentId: to.agentId, mode: id } } : { agentSetModel: { agentId: to.agentId, model: id } });
      return true;
    } catch (e) { return failure(to.node, e); }
  }, [api]);

  const loadHistory = useCallback(async (a: AgentTileModel): Promise<CommitItem[]> => {
    if (!api || !a.workspaceRef) return [];
    const ok = await api.command(a.workspaceRef.node, a.workspaceRef.directory ? { workspaceQuery: { workspaceId: a.workspaceRef.id, operation: 'history' } } : { gitLog: { worktreeId: a.workspaceRef.id, limit: 0 } });
    return commitsOf(ok.gitLog?.commits);
  }, [api]);

  // One conversation source per agent, kept stable so the transcript does not reload when the fleet updates.
  const chats = useRef(new Map<string, ChatSource>());
  useEffect(() => { chats.current.clear(); }, [api]);
  const chatOf = useCallback((a: AgentTileModel): ChatSource | undefined => {
    if (!api || !a.workspaceRef) return undefined;
    let c = chats.current.get(a.id);
    if (!c) {
      c = api.chat(a.workspaceRef.node, a.id.slice(a.id.indexOf('/') + 1));
      chats.current.set(a.id, c);
    }
    return c;
  }, [api]);

  // The demo window's conversations (ADR-0168 screenshots): a sample, loaded only on the development page, one source per agent.
  const demoChats = useRef(new Map<string, ChatSource>());
  const demoChatOf = useCallback((a: AgentTileModel): ChatSource | undefined => {
    if (!import.meta.env.DEV) return undefined;
    let c = demoChats.current.get(a.id);
    if (!c) {
      c = { connect(onLines) { let open = true; void import('./demoChat').then((m) => { if (open) onLines(m.demoTerminalConversation(), true); }); return { close() { open = false; } }; } };
      demoChats.current.set(a.id, c);
    }
    return c;
  }, []);

  const selectedAgent = agents.find(a => a.id === current);
  // The conversation of the agent shown full size (the Focus page, the phone): a chat agent's, or a terminal agent's where the window
  // offers one (ADR-0168), which then switches between its Terminal and its Conversation.
  const fullChatPick = selectedAgent && pageChat(selectedAgent, !!transcriptOffer?.(selectedAgent));
  const fullChat = !selectedAgent || !fullChatPick ? undefined : fullChatPick === 'chat' ? chatOf(selectedAgent) : (hub ? chatOf : demoChatOf)(selectedAgent);
  // The agent a grant question names: its tile's name, or its id before the list has it.
  const grantAgentId = grantAsk?.ask.scope.startsWith('agent:') ? `${grantAsk.node}/${grantAsk.ask.scope.slice('agent:'.length)}` : '';
  const grantAgentName = agents.find((a) => a.id === grantAgentId)?.name ?? grantAgentId.slice(grantAgentId.indexOf('/') + 1);
  // t-3818: the restore card offers only the grants the person's own devices signed (typingGrant.ts `ownLost`); since t-5452 only those
  // this device signed itself, exactly as it signed them (terminal/signedHere.ts).
  const restoring = ownLost(lostGrants, mineSet, (machine, g) => signedAs({ machine, ...g }));
  // Its words for a grant's agent (its tile's name) or project (its name as the agents there show it).
  const restoreName = (machine: string, scope: string) => {
    if (scope.startsWith('agent:')) {
      const id = scope.slice('agent:'.length);
      return agents.find((a) => a.id === `${machine}/${id}`)?.name ?? id;
    }
    const project = foldProjectId(scope.slice('project:'.length));
    const shown = agents.find((a) => a.projectId && foldProjectId(a.projectId) === project);
    return shown?.project || scope.slice('project:'.length);
  };

  const open = useCallback((id: string) => go(`#/agent/${encodeURIComponent(id)}`), [go]);
  const next = useCallback(() => {
    const n = nextNeedingMe(agents, current);
    if (n) open(n.id);
  }, [agents, current, open]);

  // ADR-0155 Amendment B (t-10723): gives the leader made that wait for the owner's OK to type into their agent (the owner's full window is
  // the only one sent them). Allow typing asks the grant question with nothing to send again: the leader gives again.
  const giveMachineName = useCallback((node: string) => live?.nodes.get(node)?.hostname || node, [live]);
  const giveNoticeList = useGiveNotices({ view: live, refusals: live?.giveRefusals, agents, boards: boardList, machineName: giveMachineName, grantReads });
  const giveNoticesUi = useMemo<GiveNoticesUi>(() => ({
    notices: giveNoticeList,
    ...(api && signHere && owner && link === 'live'
      ? { onAllow: (n) => grants.ask(n.refusal.node, { scope: `agent:${n.refusal.agentId}`, commands: ['terminal.input'], kind: 'typing' }) } : {}),
    onDismiss: (n) => dismissGiveRefusal(n.refusal),
  }), [giveNoticeList, api, signHere, owner, link, grants.ask]);
  // What needs the person (the one list the console, the panel and the phone bar show), for the attention layer's card, banner and notice.
  // t-15686: the owner's flows that end soon or have ended come last: nothing is answered on them.
  const flowEndList = useFlowEnds(flowSource, boardList);
  const [flowAsked, setFlowAsked] = useState<FlowEndsUi['asked']>();
  const flowEndsUi = useMemo<FlowEndsUi>(() => ({ ends: flowEndList, asked: flowAsked, onLanded: () => setFlowAsked(undefined), onOpen: (end) => {
    const { projectId } = end;
    setFlowAsked(end);
    if (phone) go(phoneProjectHash(projectId, 'flow')); else { if (!atWindow) go('#/'); requestPlace('board', projectId, { section: 'flow' }); }
  } }), [flowEndList, flowAsked, phone, go, atWindow]);
  const attention = useMemo<NoticeItem[]>(() => [...attentionList(approvalsNow, agents, pairing.ui?.cards ?? []), ...flowEndList.map((end) => ({ kind: 'flow' as const, key: end.key, end }))],
    [approvalsNow, agents, pairing.ui?.cards, flowEndList]);
  // The full-size view and the phone's agent screen show one agent: it is the one on screen (the window's panes say theirs in Console).
  useOnScreen(current, current === undefined ? [] : [current]);
  // T44 (#1048): one set of answer holds for the whole window, so a request answered on one surface (a pane's card, the side panel, Home,
  // the attention dialog, a switch's card) is held on every other; an answer that went is forgotten when its request leaves this list.
  const heldIds = useMemo(() => approvalsNow.map((x) => x.id), [approvalsNow]);
  const reviewAttention = useCallback((it: (typeof attention)[number]) => {
    // My machines shows every request to join in full: reviewing one there brings its card into view instead of leaving the page.
    const card = it.kind === 'pair' && isMachinesHash(hash) ? document.getElementById(`pair-request-${it.card.id}`)?.closest<HTMLElement>('section') : undefined;
    if (card) { card.scrollIntoView?.({ block: 'center' }); card.focus({ preventScroll: true }); return; }
    // t-3703: under the shell a request's one home is the Needs you place, with the request chosen there; an agent that waits opens in
    // Agents, and a request to join goes to Home, where the window for new machines is.
    if (shellDrawn) {
      if (!atWindow) go('#/');
      if (it.kind === 'approval') requestPlace('home', homeNeedsItem(it.approval.id));
      else if (it.kind === 'agent') requestPlace('agents', it.agent.id);
      else requestPlace('home');
      return;
    }
    const agent = it.kind === 'pair' || it.kind === 'flow' ? undefined : it.agent;
    if (agent) { open(agent.id); return; }
    go('#/');
  }, [go, open, phone, hash, shellDrawn, atWindow]);
  // The editor is a detail of Appearance on either layout. Keep the demo address intact.
  const editTheme = useCallback(() => {
    if (!phone && hash === '#/demo') requestPlace('settings', 'appearance/editor');
    else go('#/settings/appearance/editor');
  }, [go, hash, phone]);
  // Home is what Console / PhoneHome draw (the chain below); any other page gets requests as queued floating cards.
  // The board, Team chat and Usage: screens of their own on a phone (the side panel holds them on a larger screen).
  const screenNow = phoneScreen(hash);
  // The phone bar's Home count (S7a, t-11055): what Needs you lists, as Home counts it.
  const phoneNeeds = needsYou(approvalsNow, agents).length + (pairing.ui?.cards.length ?? 0) + giveNoticeList.length + flowEndList.length;
  const phonePreview = phone && screenNow.kind === 'preview';
  const openPhonePreview = () => {
    if (phonePreview) return;
    previewFrom.current = { hash: hash || '#/', node: selectedAgent?.machineId };
    go(PHONE_PREVIEW);
  };
  const phoneDetails = phone && screenNow.kind === 'details' ? screenNow.tab : undefined;
  // The 3D Office from the phone's Tools (option (b)): a screen of its own whose Answer opens the agent's screen.
  // `#/machines/map` is its flat map (t-12473), unless a machine has that very id.
  const phoneOffice = phone && screenNow.kind === 'office' && !(screenNow.flat && (live ? machines(live) : shownDemoMachines).some((m) => m.id === 'map'));
  const phoneFlatMap = phoneOffice && !!screenNow.flat;
  // ADR-0172 (t-6009): the GitHub tab's connect on demo data, the review surface for its screenshots; treated as the Settings demo is.
  const githubDemo = hash === '#/gallery/github';
  const settingsDemo = hash === '#/gallery/settings' || hash.startsWith('#/gallery/settings/') || githubDemo || hash === '#/gallery/first-message';
  const openSettingsFlow = useCallback(() => {
    const id = shownBoard(boardList, consoleProject?.id);
    requestPlace('board', id, { section: id ? 'flow' : undefined });
  }, [boardList, consoleProject?.id]);
  // The phone keeps its own history. The shell replaces legacy links and keeps a section or row in the address.
  const settingsPage = phone && address?.place === 'settings';
  const settingsPath = address?.item ?? '';
  const flowFromAddress = useRef(openSettingsFlow);
  flowFromAddress.current = openSettingsFlow;
  useEffect(() => {
    const own = ownAddress(hash);
    if (!shellDrawn || !address || own) return;
    let { place, item } = address;
    if (place === 'settings') {
      if (item === 'updates') {
        window.location.replace('#/machines');
        return;
      }
      const selected = settingsSelection(item);
      if (selected && 'place' in selected) {
        if (selected.place === 'board') {
          flowFromAddress.current();
          return;
        }
        place = selected.place;
        item = undefined;
      } else {
        item = selected?.row ? `${selected.section}/${selected.row}` : selected?.section;
      }
    }
    if (place === 'board') {
      requestPlace(place, item, { section: address.section, replace: true });
      return;
    }
    writeAddress(addressOfPlace(place, item), true);
    requestPlace(place, item);
  }, [address, hash, shellDrawn]);
  // S3: in the window `#/machines…` is the Machines place's address; the Machines page is the phone's.
  const machinesPage = isMachinesHash(hash) && !shellDrawn && !phoneOffice;
  const showsHome = current === undefined && hash !== '#/gallery' && !settingsDemo && !settingsPage && !machinesPage && !phoneDetails && !phonePreview && !phoneOffice;
  const phonePlace = !phone ? undefined : machinesPage ? 'machines'
    : phoneDetails === 'board' ? 'projects'
    : phoneDetails === 'messages' && screenNow.kind === 'details' && screenNow.item === undefined ? 'chat'
    : showsHome ? (screenNow.kind === 'agents' || screenNow.kind === 'more' ? screenNow.kind : 'home') : undefined;
  // Away from Home and My machines, requests to join share the floating card slot (below).
  const floatingPairs = floatingPairsOf(pairing.ui?.cards, showsHome, machinesPage);
  // "Allow a new machine to join": back to Home, where the window for new machines is; its own button asks, this only brings it into view.
  const pairingFocusTimer = useRef<number | undefined>(undefined);
  useEffect(() => () => { if (pairingFocusTimer.current !== undefined) window.clearTimeout(pairingFocusTimer.current); }, []);
  const showPairing = useCallback(() => {
    go('#/');
    if (shellDrawn) requestPlace('home');
    if (pairingFocusTimer.current !== undefined) window.clearTimeout(pairingFocusTimer.current);
    pairingFocusTimer.current = window.setTimeout(() => {
      pairingFocusTimer.current = undefined;
      document.querySelector<HTMLElement>('.pair-window button:not(:disabled)')?.focus();
    }, 50);
  }, [go, phone, shellDrawn]);
  // Back to the window (the panes live there); from the window itself (the demo included) nothing moves.
  const toWindow = useCallback(() => { if (!atWindow) go('#/'); }, [atWindow, go]);
  // The palette's searchable objects beside the commands: machines and projects by name (paletteExtras), and its three actions, which are
  // commands here (machines.allow, window.lock, go.settings) offered exactly where paletteExtras offers them.
  const extras = paletteExtras({ machines: live ? machines(live) : shownDemoMachines, projects: projectsOf(agents), hub: !!hub, phone, passwordSet: info.passwordSet, canPair: !!pairing.ui?.onOpen, go,
    showProject: (id) => { go('#/'); requestProject(id); }, showPairing, lock: hub ? lockNow : undefined });
  const extra = (id: string): Handler | false => { const it = extras.find((x) => x.id === id); return it ? { run: it.run } : false; };
  // The window's commands this part runs (docs/ux/keybindings.md); the window, the side panel and plugins register theirs.
  useCommands({
    'palette.open': { run: () => {
      if (palette) { paletteOrigin.current = undefined; setPalette(false); } else openPalette();
    } },
    'clipboard.open': hub ? { run: () => {
      if (!clipboard) { setNotice({ key: 'clipboard-window-local-only' }); return; }
      clipboardTarget.current = palette ? paletteOrigin.current : focusedClipboardTarget();
      paletteOrigin.current = undefined;
      setClipboardDenied(false);
      setClipboardOpening({ owner: clipboard });
    } } : false,
    'attention.next': { run: next },
    'go.home': { run: () => { go('#/'); if (shellDrawn) requestPlace('home'); } },
    'agent.start': hub && changes ? { run: () => { toWindow(); openStart(); } } : false,
    // ADR-0096: "Start Helper" with the default ready agent (Settings → Helper); without a usable preset it is not offered.
    'helper.start': hub && changes && helperPreset ? { run: () => { toWindow(); openReady(helperPreset); }, label: t('palette-start-ready', { name: readyName(helperPreset) }) } : false,
    // The tools open as panes of the window, beside the agent in focus (not on a phone, which has no panes).
    ...Object.fromEntries(TOOL_PANELS.map((panel) => [`tool.${panel}`, phone ? false : { run: () => { toWindow(); requestTool({ panel }); } }])),
    ...Object.fromEntries(GLOBAL_PANEL_COMMANDS.map(({ id }) => {
      if (!panelAvailable(id, !!previews)) return [`panel.${id}`, false];
      if (!phone) return [`panel.${id}`, { run: () => { toWindow(); requestPanel(id); } }];
      if (id === 'preview') return [`panel.${id}`, { run: openPhonePreview }];
      // A phone has no panes: Projects, Team chat and Usage open its own screens, the others are not offered there.
      if (id === 'tasks' || id === 'messages' || id === 'usage') return [`panel.${id}`, { run: () => go(PHONE_DETAILS[id === 'tasks' ? 'board' : id]) }];
      return [`panel.${id}`, false];
    })),
    'terminal.new': !phone && hub && changes ? { run: () => { toWindow(); openStart(undefined, true); } } : false,
    'go.machines': { run: () => go('#/machines') },
    'machines.allow': extra('pair'),
    'window.lock': extra('lock'),
    'link.reconnect': { run: () => { api?.retry(); }, available: !!hub && !!api && link !== 'live' },
    // Under the shell, Settings is a place of the window (t-3703); This device's page stays for old links and the phone.
    'go.settings': shellDrawn ? { run: () => { toWindow(); requestPlace('settings'); } } : extra('settings'),
    'go.keyboard': { run: () => go('#/device/keyboard') },
    'go.audit': hub && role === 'owner' ? { run: () => go('#/audit') } : false,
    // The language, here as in Settings (the title bar has no picker of its own: visual pass 2026-11, finding 13).
    ...Object.fromEntries((['system', 'en', 'tr'] as const).map((l) => [`language.${l}`, { run: () => { chooseLanguage(l); } }])),
    'theme.editor': { run: editTheme },
    'chat.everyone': everyone ? { run: () => {
      if (phone) go(chatHash('everyone'));
      else { toWindow(); requestPlace('chat', 'everyone'); }
    } } : false,
    'cards.editor': { run: openCardDesigns },
    // t-10730: the manual of the hub's release, on its release page, in a new tab.
    'help.manual': { run: () => { window.open(manualAddress(signInMachines.find((m) => m.hubLocal)?.build || AGORA_VERSION), '_blank', 'noopener,noreferrer'); } },
    // Plugins loaded from a local file, and safe mode (ADR-0114): the safe-mode key itself is heard before anything else (plugins/safe.ts),
    // so its command is here for the palette and its keys are fixed.
    'plugins.open': { run: () => setPluginsOpen(true) },
    'gallery.open': SAFE ? false : { run: () => go('#/catalog') },
    'window.safe-mode': SAFE ? false : { run: () => loadAddress(safeAddress(location.href)) },
    // t-3985: the desktop app's zoom steps, only inside the app (a browser zooms on its own); in safe mode too, as the app's zoom keys.
    ...Object.fromEntries(ZOOM_COMMANDS.map(({ id, step }) => [id, { run: () => { askDesktopZoom(step); }, available: inDesktopApp() }])),
    // Sounds on or off for this browser (never in safe mode or where the browser makes no sound); turning them on is the person's act, so
    // the audio may start.
    'sounds.toggle': { run: () => { const on = !soundPrefs.get().on; if (on) unlockSounds(); soundPrefs.set({ on }); }, available: canPlaySounds(), label: t(soundPrefs.get().on ? 'palette-sounds-off' : 'palette-sounds-on') },
  });
  const keymap = useKeymap();
  const commandsVersion = useCommandsVersion();
  const items: PaletteItem[] = useMemo(() => {
    // Every command on screen that can act now, with its key; in the order the palette listed them before rung 4, then the rest in the
    // registry's order.
    const placed = new Set<string>();
    const cmd = (id: string): PaletteItem[] => {
      placed.add(id);
      const def = commandById(id);
      const h = handlerOf(id);
      if (!def || def.notInPalette || !h || h.available === false) return [];
      return [{ id, label: h.label ?? commandLabel(def), run: () => { runCommand(id); }, group: def.group, icon: def.icon, keys: shownKey(keymap, id), ariaKeys: ariaKey(keymap, id), ...(def.movesFocus ? { movesFocus: true } : {}), ...(def.plugin ? { plugin: { dev: def.plugin.dev }, label: commandLabel(def) } : {}) }];
    };
    const objects = extras.filter((x) => !['pair', 'lock', 'settings'].includes(x.id));
    return [
      ...cmd('attention.next'), ...cmd('go.home'), ...cmd('chat.everyone'), ...cmd('agent.start'), ...cmd('helper.start'),
      // The person's other ready agents, each by its name (the default one is "helper.start" above).
      ...(hub && changes ? presets.presets.filter((p) => p.id !== helperPreset?.id).map((p) => ({ id: `ready-${p.id}`, label: t('palette-start-ready', { name: readyName(p) }), run: () => { toWindow(); openReady(p); }, group: 'actions' as const, icon: 'plus' as const })) : []),
      // docs/ux/sidebar-projects.md (t-2307): "Start an agent in <project>" for each project of the left list, doing what its + does.
      ...(projectStarting ? (() => {
        const rows = sidebarProjects(agents.filter((a) => !a.closed || !!a.interrupted), projectList);
        return [...rows.pinned, ...rows.recent].filter((row) => projectStarter.planOf(row).act !== 'off').map((row) => ({
          id: `project-start-${row.key}`, label: t('project-start-in', { project: visible(row.name) || t('fleet-no-project') }),
          run: () => { toWindow(); projectStarter.plus(row); }, group: 'actions' as const, icon: 'plus' as const,
        }));
      })() : []),
      ...TOOL_PANELS.flatMap((p) => cmd(`tool.${p}`)), ...GLOBAL_PANEL_COMMANDS.flatMap(({ id }) => cmd(`panel.${id}`)), ...cmd('terminal.new'), ...cmd('go.machines'),
      ...objects, ...cmd('machines.allow'), ...cmd('window.lock'), ...cmd('link.reconnect'), ...cmd('go.settings'), ...cmd('go.audit'),
      ...(['system', 'en', 'tr'] as const).flatMap((l) => cmd(`language.${l}`)), ...cmd('theme.editor'), ...cmd('cards.editor'), ...cmd('plugins.open'), ...cmd('window.safe-mode'), ...ZOOM_COMMANDS.flatMap(({ id }) => cmd(id)),
      ...themeStore.names().map((x) => ({ id: `theme-${x.id}`, label: t('palette-theme', { name: themeName(x) }), run: () => themeStore.choose(x.id), group: 'appearance' as const, icon: 'sun' as const })),
      ...agents.map((a) => ({ id: `agent-${a.id}`, label: t('palette-open-agent', { name: a.name }), run: () => open(a.id), group: 'agents' as const, agent: paletteAgent(a) })),
      // Close agent: opens that agent and asks for the confirm there; nothing is closed from the palette itself. Its rows sit under Actions
      // with the Stop sign, apart from the agent's own rows, so they do not read as one more way to open it (t-5394).
      ...(hub && api && changes ? agents.filter((a) => !a.closed && a.machineId).map((a) => ({ id: `close-${a.id}`, label: t('palette-close-agent', { name: a.name }), run: () => { open(a.id); closeAsk.ask(a.id, 'pane'); }, group: 'actions' as const, icon: 'single' as const })) : []),
      // ADR-0150: Copy last reply: opens that agent and shows its last reply there; nothing is copied before Copy.
      ...(lastReplyAccess ? agents.filter((a) => lastReplyAccess.offered(a)).map((a) => ({ id: `reply-${a.id}`, label: t('palette-last-reply', { name: a.name }), run: () => { open(a.id); lastReplyAsk.ask(a.id); }, group: 'agents' as const, agent: paletteAgent(a) })) : []),
      // A Backlog task is a searchable object: choosing it opens "Give to an agent" for it (the dialog asks before anything is sent).
      ...(giveApi ? givableTasks(boardList, giveApi.agents, giveApi.online, undefined, (id, writer) => !!giveApi.start && canStartFor(giveApi.start.projects, giveApi.start.machines, id, writer)).map((task) => ({ id: `give-${task.key}`, label: t('palette-give-task', { title: plainProse(task.title, 80) || t('board-task-untitled') }), run: () => giveAsk.ask(task), group: 'tasks' as const, icon: 'board' as const })) : []),
      ...allCommands().filter((c) => !placed.has(c.id)).flatMap((c) => cmd(c.id)),
    ];
  }, [api, agents, hub, link, changes, open, language, palette, live, info.passwordSet, pairing.ui, giveApi, boardList, giveSupport, keymap, commandsVersion, phone, presets, lastReplyAccess, projectStarting, projectStarter, projectList]); // eslint-disable-line react-hooks/exhaustive-deps

  // t-10886: a task by its number ("t-6641", "6641"), from the board its project's Board shows: the Board opens on that project, and the
  // task's details open over its columns. Only the window's shell has the Board place to open.
  const paletteTasks = useMemo(() => shellDrawn ? (query: string): PaletteItem[] => tasksByNumber(boardList, query).map(({ board, task, number, project }) => ({
    id: `task-number-${boardKey(board)}-${task.id}`,
    label: t(project === undefined ? 'palette-open-task' : 'palette-open-task-in', { id: number, title: plainProse(task.title, 80) || t('board-task-untitled'), project: visible(project ?? '') }),
    run: () => openFoundTask({ board, task }), group: 'tasks' as const, icon: 'board' as const, movesFocus: true,
  })) : undefined, [shellDrawn, boardList]);
  // The same tasks for a number written in text: Team chat, an agent's reply, a task's details (TaskRef.tsx).
  const taskRefs = useMemo(() => shellDrawn ? taskRefLookup(boardList) : undefined, [shellDrawn, boardList]);

  // The one key listener of the window (docs/ux/keybindings.md): the keys in force, looked up on every key press.
  useEffect(() => listenForKeys({ map: () => keyStore.state().map, mac: IS_MAC }), []);

  // ADR-0061: a machine that reported whom it trusts, and not this browser; one that has not reported is not called untrusted.
  const untrustedOn = hub && device && live?.trusted ? (node: string) => { const ids = live.trusted?.get(node); return !!ids && !ids.includes(device.id); } : undefined;
  useEffect(() => {
    if (!device || !live?.trusted || untrustedApprovals.size === 0) return;
    setUntrustedApprovals((m) => stillUntrusted(m, device.id, live.trusted));
  }, [device, live?.trusted, untrustedApprovals.size]);
  const approvalTrustMap = useMemo<ReadonlyMap<string, TrustHintProps> | undefined>(() => {
    if (untrustedApprovals.size === 0) return undefined;
    const map = new Map<string, TrustHintProps>();
    for (const [id, { node }] of untrustedApprovals) {
      const m = live?.nodes.get(node);
      map.set(id, {
        machine: m?.hostname || node,
        os: m?.os,
        binary: m?.binary || undefined,
        fingerprint: deviceFingerprint,
        askApproval: device && canBeApprovedOn(live?.trusted, node, mine, device.id) ? askApproval : undefined,
      });
    }
    return map;
  }, [untrustedApprovals, live?.nodes, live?.trusted, device, mine, deviceFingerprint, askApproval]);
  const addAgent = () => { setStarting(false); go('#/device/agents'); };
  // ADR-0154: "Go to it" for an earlier conversation an agent of the machine holds: that agent, as a start opens the one it started.
  const openStartedAgent = (node: string, agentId: string) => { setStarting(false); window.location.hash = `#/agent/${encodeURIComponent(`${node}/${agentId}`)}`; };
  const startWindow = !hub && import.meta.env.DEV && starting ? <StartAgent initialNode={starting.node} initialPath={starting.path} initialKind={starting.kind} ready={starting.ready} onAddAgent={addAgent} projects={demoStartProjects()} machines={withFolderActions(demoStartMachines())} folders={demoFolderActions} forgetFolder={async () => undefined}
    loadKinds={async () => DEMO_KINDS}
    loadAccounts={async (node) => { const accounts = loadedDemo().demoAccounts; rememberAccounts(node, accounts); return accounts; }}
    loadSessions={async (_n, _p, kind) => demoSessionsOf(kind)} onOpenAgent={openStartedAgent}
    list={demoListOn} inspect={async (_n, path) => demoInspect(path)} onStart={async () => { setStarting(false); return undefined; }} onClose={() => setStarting(false)} /> : starting && live ? <StartAgent prompts={sharedSource} initialNode={starting ? starting.node : undefined} initialPath={starting ? starting.path : undefined} initialKind={starting ? starting.kind : undefined} ready={starting ? starting.ready : undefined} again={starting ? starting.again : undefined} onAddAgent={addAgent} trust={device ? { id: device.id, key: device.publicKeyHex } : undefined}
    askApproval={device ? { can: (node) => canBeApprovedOn(live.trusted, node, mine, device.id), ask: askApproval } : undefined} projects={projectChoices(live)} machines={machines(live)} inspect={inspectDirectory} list={listDirectory} folders={folderActions} forgetFolder={role === 'owner' ? forgetFolder : undefined} loadKinds={loadKinds} loadAccounts={loadAccounts} loadSessions={loadAgentSessions} onOpenAgent={openStartedAgent} onStart={startAgent} onClose={() => setStarting(false)} /> : undefined;

  // Served by the hub (a production build) and not signed in: ask for the code. Development keeps the demo data.
  const needsSignIn = (!hub || locked) && !import.meta.env.DEV && urlHash !== '#/gallery' && !sample && !settingsDemo;
  // Keep the claim across routes with app headers. Sign-in and standalone demos keep the system frame.
  const ownsFrame = useOwnFrame(window, !needsSignIn && hash !== '#/gallery' && !settingsDemo);
  if (needsSignIn) {
    return <SignInPage onSubmit={trySignIn} onPasskey={passkeysSupported() ? trySignInPasskey : undefined} notice={signInNotice ? t(signInNotice) : undefined} passwordRequired={info.passwordRequired} key={linkCode ?? ''} initialCode={linkCode} locked={locked} approval={signInApproval} onAsk={() => { void askOwner(); }} onAskAgain={() => { void askOwner(); }} />;
  }

  // Settings' data, for its page (#/device) and for the shell's Settings place, which draws one section at a time (t-3703).
  const deviceProps: Omit<ComponentProps<typeof DevicePage>, 'only'> = {
    hubOwner: !!hub && role === 'owner',
    device: device,
    onTheme: editTheme,
    onAddPasskey: hub && passkeysSupported() ? (password) => addPasskey(hub.token, undefined, password) : undefined,
    passkeyNeedsPassword: info.passwordRequired,
    fingerprint: device ? prints.get(device.id) : undefined,
    machines: live ? machines(live) : undefined,
    trustedOn: trustedOn,
    others: hub ? others : undefined,
    loadKinds: hub && api && live ? loadKinds : undefined,
    linkLive: link === 'live',
    installs: hub && changes && ownsMachines(role) ? installActions : undefined,
    installsFinished: live?.installsFinished,
    selfUpdates: hub && changes && ownsMachines(role) && selfUpdateActions
      ? { actions: selfUpdateActions, log: live?.selfUpdateLog, finished: live?.selfUpdatesFinished } : undefined,
    shared: sharedSource ? { source: sharedSource, projects: sharedProjects, canSign: true, linkLive: link === 'live',
      onLateFailure: failure => { if (activeHub.current === hub) setShareFailures(list => [...list, failure].slice(-5)); },
    } : undefined,
    asked: asked,
    onAsk: hub && api ? askApproval : undefined,
    removed: removedHere,
    onStartAgain: hub && api ? startAgain : undefined,
    onRemove: hub && api && changes ? removeDevice : undefined,
    security: hub ? <ScreenPasswordSettings passwordSet={info.passwordSet} idle={idle} onIdle={(m) => setIdleMinutes(m)}
      onSet={async (password, current) => { const r = await setPassword(hub.token, password, current); void refreshInfo(); return r; }} /> : undefined,
    sessions: hub ? <>
      <SignedInSettings load={loadSessions} end={endOwn} />
      {role === 'owner' && <ReachSettings load={loadOwnReach} address={openAddress()} toggle={device ? setAccess : undefined} sendProxy={device ? sendProxy : undefined} linkLive={link === 'live'} />}
    </> : undefined,
  };
  // t-5518 step 2: a machine's page (#/machines/<id>) runs its agents' own updaters, with what Settings → Agents had for them.
  const agentUpdates: AgentUpdates | undefined = deviceProps.loadKinds && ownsMachines(role)
    ? { loadKinds: deviceProps.loadKinds, loadVersions: loadAgentVersions, selfUpdates: deviceProps.selfUpdates }
    : !hub && demoAgentUpdates() ? demoAgentUpdatesHere : undefined;
  // The Machines page's parts (the phone's #/machines) and the Machines place's tabs (ADR-0024 Amendment C, S3) take one
  // set of machines and actions, so the two never differ.
  const machinesProps = {
    owner: !hub || ownsMachines(role),
    confirmAddressFirst: !!live && !recordInForce,
    machines: live ? machines(live) : shownDemoMachines,
    agents: agents,
    onForget: hub && ownsMachines(role) ? forgetMachines : undefined,
    rename: hub && ownsMachines(role) && hubCapabilities.includes('node.rename.v1') ? renameMachine : (!hub && demo?.demoRenamed() ? demo.demoRenameMachine : undefined),
    restart: hub && changes && ownsMachines(role) ? restartMachine : (!hub && demo?.demoRestart() ? demo.demoRestartMachine : undefined),
    pauses: hub && changes && device ? pauseActions : (!hub && demo?.demoPause() !== undefined ? demo?.demoPauseActions : undefined),
    hubCanPlainRestart: hub ? hubCapabilities.includes(HUB_RESTART_PLAIN_CAPABILITY) : !!demo?.demoRestart(),
    workspaces: hub && changes && ownsMachines(role) ? workspaceActions : undefined,
    updates: (hub && changes && ownsMachines(role)) || (!hub && demoUpdate()) ? updateActions : undefined,
    heldGrants: hub && api ? heldGrants : undefined,
    live: !hub || link === 'live',
    revokeHeld: hub && changes ? revokeHeld : undefined,
    agentUpdates: agentUpdates,
    pairing: pairing.ui,
    onStart: hub && api && live && changes ? (node: string) => { toWindow(); openStart(node); } : undefined,
    onNewTerminal: hub && api && live && changes ? (node: string) => { toWindow(); openStart(node, true); } : undefined,
  };
  const pauseAccess = { machines: machinesProps.machines, live: machinesProps.live, actions: machinesProps.pauses };
  const machineHost: ShellHost['machine'] = (id, part) => (id === undefined
    ? <NetworkView {...machinesProps} hubName={window.location.host} fleetLines />
    : <NetworkView {...machinesProps} hubName={window.location.host} focus={id} part={part} />);
  const settingsHost: SettingsHost = {
    openFlow: openSettingsFlow,
    openUpdates: () => go('#/machines'),
    reach: { hub: !!hub, audit: !!hub && role === 'owner', agents: !!deviceProps.loadKinds, shared: !!deviceProps.shared },
    waiting: deviceProps.others?.filter((d) => d.waiting && !d.removed).length ?? 0,
    // Only a section Settings knows reaches the page; any other word draws nothing.
    draw: (section) => {
      const to = settingsTarget(section);
      if (!to || !('section' in to)) return;
      if (to.section === 'audit') return hub && role === 'owner' ? <AuditPage load={(who) => loadAudit(hub.token, who)} /> : null;
      return <DevicePage {...deviceProps} only={to.section} />;
    },
  };

  return (
    <WindowFrame.Provider value={ownsFrame}>
    <TypingOkContext.Provider value={giveTypingOk}>
    <PaneImagesContext.Provider value={paneImages}><ComposerImagesContext.Provider value={composerImages}>
    <TypingOwnerContext.Provider value={owner}>
    <PauseAccess.Provider value={pauseAccess}>
    <TypingGrantsContext.Provider value={typingGrants}>
    <MachineTypingContext.Provider value={machineTyping}>
    <AnswerHoldsProvider listed={heldIds}>
    <DefaultLoginAccess.Provider value={readDefaultLogin ? { read: readDefaultLogin, inventory: loginInventory } : undefined}>
    <QuotaProvider obs={quotaList} machines={quotaMachines}>
    <CloseAgentContext.Provider value={hub && api && changes ? closeAgent : undefined}>
    <RestartAgentContext.Provider value={restartAgent}>
    <ClipboardShare.Provider value={clipboardOwnerNow && clipboardEnrollment?.owner === clipboardOwnerNow ? offerClipboard : undefined}>
    <LastReplyContext.Provider value={lastReplyAccess}>
    <TranscriptContext.Provider value={transcriptOffer}>
    <ChatActionsContext.Provider value={chatActions}><JobActionsContext.Provider value={jobActions}>
    <AcknowledgeHandoffContext.Provider value={api && ownsMachines(role) ? async (deliveryId) => {
      await api.command('', { acknowledgeTaskHandoff: { deliveryId } });
    } : undefined}>
    <TaskAnchorAccess.Provider value={api && link === 'live' ? {
      conversation: async (node, agentId, conversationId, beforeEntryId) => {
        const response = await api.command(node, { taskAnchorConversationRead: { agentId, conversationId, beforeEntryId, limit: 100 } });
        const page = response.chatHistory;
        return { lines: (page?.entries ?? []).map(chatLine).reverse(), more: !!page?.more, archiveVersion: new Uint8Array() };
      },
      files: filesOf,
      history: async (agent, head) => {
        const w = agent.workspaceRef;
        if (!w) return [];
        const response = await api.command(w.node, { workspaceQuery: { workspaceId: w.id, operation: 'history_at', path: head, limit: 30 } });
        const commits = commitsOf(response.gitLog?.commits);
        return commits[0]?.id === head ? commits : [];
      },
    } : undefined}>
    <BoardReviewContext.Provider value={api ? {
      read: async (request) => {
        const response = await api.command('', { taskReviewRead: request });
        if (!response.taskReviewReport) throw new Error('task.review_stale');
        return response.taskReviewReport;
      },
      decide: ownsMachines(role) && link === 'live' ? async (request) => {
        await api.command('', { taskReviewDecide: request });
      } : undefined,
      readLocal: async (writer, request) => {
        const response = await api.command(writer, { localTaskReviewRead: request });
        if (!response.taskReviewReport) throw new Error('task.review_stale');
        return response.taskReviewReport;
      },
      localGrantPending: (writer, request) => isLocalReviewGrantPending(grantAsk, writer, request),
      decideLocal: ownsMachines(role) && link === 'live' && device ? async (writer, request) => {
        await api.command(writer, { localTaskReviewDecide: await authorizeLocalReview(device, writer, request) });
      } : undefined,
    } : undefined}>
    <ShowAcceptedTasks.Provider value={role === 'owner'}>
    <BoardNoticesContext.Provider value={boardNotices}>
    <TaskRefContext.Provider value={taskRefs}>
    <BoardReviewSwitchContext.Provider value={boardReviewSwitch}>
    <BoardPickupContext.Provider value={boardPickup}>
    <BoardEditContext.Provider value={boardEditing}><BoardEditAwayContext.Provider value={boardEditAway}>
    <BoardRecoverContext.Provider value={boardRecover}>
    <BoardNoticeContext.Provider value={boardNotice}>
    <ProjectGitHubContext.Provider value={projectGitHub}>
    <PublicNames.Provider value={publicNames}>
    <MemberStartTrust.Provider value={role === 'member'}>
    <ShellAnnouncesRequests.Provider value={shellDrawn && showsHome}>
    <ApprovalTrustProvider value={approvalTrustMap}>
    <Everyone.Provider value={everyone}>
    <ChannelNotices.Provider value={noticeRowList}>
    <GiveNotices.Provider value={giveNoticesUi}><FlowEnds.Provider value={flowEndsUi}>
    <GiveContext.Provider value={giveApi}>
    <OpenCardDesigns.Provider value={openCardDesigns}>
    <InitialConnection.Provider value={initialConnection}>
    <WindowCutOff.Provider value={!!hub && link !== 'live'}>
    <CardBoards.Provider value={boardList}><CardSessionSource.Provider value={loadAgentSessions}>
    <TeamContext.Provider value={teamOverLink}><LeaderMenu boards={boardList}><FlowContext.Provider value={flowSource}>
    <ProjectAddContext.Provider value={projectAdding}><ProjectStartContext.Provider value={projectStarting ? projectStarter : undefined}>
    <DemoNavigation.Provider value={go}>
    <PhonePlaces current={phonePlace} needs={phoneNeeds} link={phone && hub ? initialConnection ?? link : 'live'} cached={live?.snapshotAtMs !== undefined} onRetry={api?.retry}>
      {/* The Start window is drawn by Home only: My machines goes to the window first, as the palette does, so it opens at once. */}
      {hash === '#/gallery' || settingsDemo ? <GalleryRoute hash={hash} onBack={() => go('#/gallery')} /> : machinesPage ? <MachinesPage {...machinesProps} focus={machineOfHash(hash)} part={machinePartOfHash(hash)} onBack={() => go('#/')} /> : settingsPage ? <SettingsScreens path={settingsPath} host={settingsHost} go={go} base="#/settings" />
        : phoneDetails ? <PhoneDetails conversationAvailable={!!api && link === 'live'} tab={phoneDetails} onCommand={openPalette} agents={agents} machines={live ? machines(live) : shownDemoMachines} boards={boardList} messages={live ? recentMessages(live) : hub ? [] : demo?.demoMessages ?? []} onOpen={open} onBack={() => go(phoneDetails === 'clipboard' && clipboardFrom.current ? clipboardFrom.current : backOf(screenNow) ?? '#/')}
          {...(screenNow.kind === 'details' && screenNow.item !== undefined ? { item: screenNow.item } : {})}
          {...(screenNow.kind === 'details' && screenNow.message !== undefined ? { message: screenNow.message } : {})} onChat={(item, message) => go(chatHash(item, message))}
          {...(screenNow.kind === 'details' && screenNow.project !== undefined ? { project: screenNow.project } : {})}
          {...(screenNow.kind === 'details' && screenNow.page !== undefined ? { page: screenNow.page } : {})} approvals={approvalsNow}
          heldMessages={live ? recentMessages(live, HELD_MESSAGES) : hub ? [] : demo?.demoMessages ?? []}
          // t-4269, S7a (t-11055): Projects and Team chat's folders are places of the phone's bottom bar.
          bottom={phonePlace === 'projects' || phonePlace === 'chat'} />
        : phoneOffice ? <PhoneOffice key={phoneFlatMap ? 'flat' : 'office'} flat={phoneFlatMap} onBack={() => go(phoneFlatMap ? trail.current.mapFrom ?? '#/machines' : backOf(screenNow) ?? '#/')} loadHistory={hub && api ? loadHistory : undefined} state={{
          fleet: agents, machines: live ? machines(live) : shownDemoMachines, approvals: approvalsNow, boards: boardList,
          messages: live ? recentMessages(live) : hub ? [] : demo?.demoMessages ?? [], link: hub ? link : 'live', locations, notice: noticeShown,
        }} />
        : phonePreview ? <PhonePreview onBack={() => go(previewFrom.current.hash)} previews={previews} machines={live ? machines(live) : shownDemoMachines} agents={agents} preferredNode={previewFrom.current.node} />
        : current !== undefined && phone
        ? <PhoneAgent agent={selectedAgent} agents={agents} approvals={approvalsNow} boards={boardList} loadDiff={hub && api ? loadDiff : !hub ? demoLoadDiff : undefined} filesOf={hub && api ? filesOf : !hub ? demoFilesOf : undefined} machines={live ? machines(live) : shownDemoMachines} onResolve={answerRequest} untrusted={untrustedOn} notice={noticeShown}
          source={terminal} chatSource={fullChat} sendPrompt={hub && api && changes ? sendPrompt : undefined} chooseOption={hub && api && changes ? chooseOption : undefined} link={hub ? link : 'live'} onOpen={open} onBack={() => go('#/')}
          helperGrants={hub && api ? helperGrants : undefined} revokeGrant={hub && api && changes ? revokeGrant : undefined}
          onResume={hub && api && changes ? resumeAgent : (!hub && import.meta.env.DEV ? async () => undefined : undefined)}
          {...(previews ? { previews, onPreview: openPhonePreview } : {})}
          onClipboard={() => { clipboardFrom.current = hash; go(PHONE_DETAILS.clipboard); }} />
        : current !== undefined
        ? <Focus agent={selectedAgent} approvals={live ? approvalList(live) : hub ? [] : demo?.demoApprovals ?? []} onResolve={answerRequest} notice={noticeShown} stale={hub ? link !== 'live' : false} machineAway={!!live && !!selectedAgent && machines(live).find((m) => m.id === selectedAgent.machineId)?.online === false} machineSeenMs={live && selectedAgent ? machines(live).find((m) => m.id === selectedAgent.machineId)?.lastSeenMs : undefined}
          cpuCount={live && selectedAgent ? machines(live).find((m) => m.id === selectedAgent.machineId)?.machine?.cpuCount ?? 0 : 0} chatSource={fullChat} sendPrompt={hub && api && changes ? sendPrompt : undefined} chooseOption={hub && api && changes ? chooseOption : undefined} source={terminal}
          helperGrants={hub && api ? helperGrants : undefined} revokeGrant={hub && api && changes ? revokeGrant : undefined}
          helpers={selectedAgent ? agents.filter((c) => c.parentId === selectedAgent.id && !c.closed).length : 0} onBack={() => go('#/')}
          onResume={hub && api && changes ? resumeAgent : (!hub && import.meta.env.DEV ? async () => undefined : undefined)}
          {...(previews ? { previews, machines: live ? machines(live) : shownDemoMachines, onPreview: () => { toWindow(); requestPanel('preview'); } } : {})} />
        : phone
        ? <PhoneHome view={screenNow.kind === 'needs' || screenNow.kind === 'agents' || screenNow.kind === 'more' ? screenNow.kind : 'home'} agents={agents} machines={live ? machines(live) : shownDemoMachines} approvals={approvalsNow} boards={boardList} onResolve={answerRequest} untrusted={untrustedOn} notice={noticeShown}
          link={hub ? initialConnection ?? link : 'live'} onOpen={open} onCommand={openPalette} onLock={hub ? lockNow : undefined} onPreview={previews ? openPhonePreview : undefined} previewUnseen={!!previews?.state.unseen} start={startWindow} pairing={pairing.ui} guest={pairing.owner === 'no'} watching={!changes}
          onStart={hub && api && live && changes ? () => openStart() : (!hub && import.meta.env.DEV ? () => openStart() : undefined)}
          onResume={hub && api && changes ? resumeAgent : (!hub && import.meta.env.DEV ? async () => undefined : undefined)} />
        : <Console agents={agents} machines={live ? machines(live) : shownDemoMachines} usage={usage} projects={live && usage ? costByProject(live, usage.perAgent) : []}
          approvals={live ? approvalList(live) : hub ? [] : demo?.demoApprovals ?? []} messages={live ? recentMessages(live) : hub ? [] : demo?.demoMessages ?? []} heldMessages={live ? recentMessages(live, HELD_MESSAGES) : hub ? [] : demo?.demoMessages ?? []} boards={boardList} locations={locations} terminalFor={terminalFor} chatOf={hub && api ? chatOf : !hub && import.meta.env.DEV ? demoChatOf : undefined} sendPrompt={hub && api && changes ? sendPrompt : undefined} chooseOption={hub && api && changes ? chooseOption : undefined} loadDiff={hub && api ? loadDiff : !hub ? demoLoadDiff : undefined} loadHistory={hub && api ? loadHistory : undefined} filesOf={hub && api ? filesOf : !hub ? demoFilesOf : undefined} onOpen={open}
          onResolve={answerRequest} helperGrants={hub && api ? helperGrants : undefined} revokeGrant={hub && api && changes ? revokeGrant : undefined} notice={noticeShown} link={hub ? initialConnection ?? link : 'live'} behind={!!hub && behind} onRetry={api ? api.retry : undefined}
          onStart={hub && api && live && changes ? (node) => openStart(node) : (!hub && import.meta.env.DEV ? (node) => openStart(node) : undefined)}
          onNewTerminal={hub && api && live && changes ? (node) => openStart(node, true) : (!hub && import.meta.env.DEV ? (node) => openStart(node, true) : undefined)} onCommand={openPalette} onForget={hub && api && changes ? forgetAgent : undefined} onResume={hub && api && changes ? resumeAgent : (!hub && import.meta.env.DEV ? async () => undefined : undefined)} onLock={hub ? lockNow : undefined} workspaces={hub && changes && ownsMachines(role) ? workspaceActions : undefined}
          start={startWindow} pairing={pairing.ui} guest={pairing.owner === 'no'} watching={!changes} previews={previews}
          projectScope={{ selected: consoleProject, select: selectConsoleProject }} settings={settingsHost} machine={machineHost}
          updateAllAgents={agentUpdates && machinesProps.live && <UpdateAllAgentsButton machines={machinesProps.machines.filter((m) => m.online)} updates={agentUpdates} />}
          initialProjectAddress={address?.place === 'board' ? address : undefined} />}
    </PhonePlaces>
    </DemoNavigation.Provider>
      {grantAsk && <GrantDialog machine={live?.nodes.get(grantAsk.node)?.hostname || grantAsk.node} agent={grantAgentName} kind={grantAsk.ask.kind} busy={grantAsk.busy} failed={grantAsk.failed} reason={grantAsk.reason} onAllow={() => void grants.allow()} onClose={grants.dismiss} />}
      {/* The demo Settings page shows Settings only: no demo requests over it. Join, attention and address cards share one slot. */}
      <div className="window-notices">
        <UpdatedNotice live={!hub || link === 'live'} agents={agents} onOpen={open} />
        <CopyRefusedNotice />
        <PasteRefusedNotice />
        <SavedNotice />
        {/* Keep the last five failures. Closing one shows the next. */}
        {shareFailures[0] && <div role="alert" className="updated-notice">
          <Icon name="warn" className="updated-notice__icon" />
          <span className="updated-notice__text break-words">
            <a href="#/device/shared" className="font-medium text-accent underline" onClick={closeShareFailure}>
              {t('shared-late-title', { name: visible(shareFailures[0].name) })}
            </a> {t(shareFailures[0].key)}
          </span>
          <button type="button" className="ide-iconbtn" aria-label={t('app-updated-close')} onClick={closeShareFailure}><Icon name="close" /></button>
        </div>}
        {(hub ? link === 'live' : !!demoRelease()) && !releaseShownInline(hash) && <ReleaseToast />}
      </div>
      <AgentAlerts agents={agents} attention={attention} ready={!hub || live !== undefined} />
      <AttentionLayer items={settingsDemo && !hub ? [] : attention} stale={hub ? link !== 'live' : false} phone={phone} quiet={shellDrawn && showsHome} onResolve={answerRequest} onReview={reviewAttention}
        before={floatingPairs.map((request) => ({ key: `pair:${request.id}`, render: (more, done) => <PairRequest request={request} offline={pairing.ui?.offline} trust={pairing.ui?.canTrust} moreWaiting={more} onLater={() => done()}
          onAnswer={async (approve, replace, alsoTrust) => { const result = await pairing.ui!.onAnswer(request, approve, replace, alsoTrust); if (result === 'ok') done(true); return result; }} /> }))}
        after={recordOwner && changes && !waiting[0] && !shownSignIn && recordToConfirm ? { key: `address:${recordDraftKey}`, render: (more, done) => <HubRecordCard draft={recordToConfirm} current={recordInForce ?? undefined} moreWaiting={more}
          onConfirm={async () => { const result = await confirmRecord(); if (result === undefined) done(true); return result; }} onLater={() => { setRecordLater((l) => new Set(l).add(recordDraftKey)); done(); }} /> } : undefined} />
      {clipboardOwnerNow && clipboardOpening?.owner === clipboardOwnerNow && device && <ClipboardDialog
        key={`${device.id}:${clipboardOpening.draft ? 'offer' : 'clipboard'}`} deviceId={device.id} send={clipboardOwnerNow}
        initialDraft={clipboardOpening.draft} paste={clipboardTarget.current} denied={clipboardDenied} onEnrollment={(enrolled) => {
          if (clipboardOwner.current === clipboardOwnerNow) setClipboardEnrollment(enrolled ? { owner: clipboardOwnerNow } : undefined);
        }} onRefused={() => {
          if (clipboardOwner.current !== clipboardOwnerNow) return;
          setClipboardDenied(true);
          setClipboardOpening({ owner: clipboardOwnerNow });
        }} close={() => { clipboardTarget.current = undefined; setClipboardOpening(undefined); void sharedClipboard.refresh(); }} />}
      {cardDesigns && <CardDesignDialog fleet={agents} machines={live ? machines(live) : shownDemoMachines}
        approvals={approvalsNow} close={() => setCardDesigns(false)} />}
      {palette && <CommandPalette more={needsSignIn ? undefined : paletteTasks} items={needsSignIn ? items : [...items, ...settingsPaletteEntries({
        reach: settingsHost.reach,
      }, (path) => go(`#/device/${path}`))]} onClose={(chosen) => {
        if (chosen?.id !== 'clipboard.open') paletteOrigin.current = undefined;
        setPalette(false);
      }} />}
      {/* t-3729: the one right-click menu open now, from any part of the window. */}
      <ContextMenuHost />
      <ColourDialogHost />
      <LastReplyDialog agents={agents} access={lastReplyAccess} />
      {pluginsOpen && <PluginsDialog onClose={() => setPluginsOpen(false)} />}
      {SAFE && <SafeModeNote />}
      {giving && giveApi && <GiveDialog key={giving.key} task={giving} give={giveApi} onClose={giveAsk.cancel} />}
      {hub && live && changes && waiting[0] && <DeviceRequest key={waiting[0].deviceId ?? ''}
        request={{ id: waiting[0].deviceId ?? '', name: deviceLabel(waiting[0].name, waiting[0].deviceId ?? ''), fingerprint: prints.get(waiting[0].deviceId ?? '') ?? '' }}
        machines={machines(live).filter((m) => trustedOn.includes(m.id)).map((m) => ({ id: m.id, name: m.name }))}
        onApprove={(nodes) => approveDevice(waiting[0]!, nodes)}
        onLater={() => setLater((l) => new Set(l).add(waiting[0]?.deviceId ?? ''))} />}
      {hub && live && giveTypingOk && typingGrants && !waiting[0] && !shownSignIn && restoring && <TypingRestoreCard key={restoring.machine}
        machine={restoring.machine} machineName={live.nodes.get(restoring.machine)?.hostname || restoring.machine} lost={restoring.lost}
        nameOf={(scope) => restoreName(restoring.machine, scope)} give={giveTypingOk} list={typingGrants.list}
        onDone={() => forgetLost(restoring.machine)} onLater={() => forgetLost(restoring.machine)} />}
      {hub && live && changes && !waiting[0] && shownSignIn && <SignInRequest key={`${shownSignIn.node}/${shownSignIn.agentId}`} request={shownSignIn}
        machine={signInMachines.find((m) => m.id === shownSignIn.node)?.name || shownSignIn.node} outcome={signInOutcome}
        agentName={knownKinds.get(shownSignIn.node)?.kinds.find((k) => k.kind === shownSignIn.kind)?.name}
        onSignIn={(m) => sendSignIn(shownSignIn, m)} terminal={api ? (id) => api.terminal(shownSignIn.node, id) : undefined}
        onLater={() => { if (signing) setSigning(undefined); else setSignInLater((l) => new Set(l).add(`${shownSignIn.node}/${shownSignIn.agentId}`)); }} />}
    </ProjectStartContext.Provider></ProjectAddContext.Provider>
    </FlowContext.Provider></LeaderMenu></TeamContext.Provider>
    </CardSessionSource.Provider></CardBoards.Provider>
    </WindowCutOff.Provider>
    </InitialConnection.Provider>
    </OpenCardDesigns.Provider>
    </GiveContext.Provider>
    </FlowEnds.Provider></GiveNotices.Provider>
    </ChannelNotices.Provider>
    </Everyone.Provider>
    </ApprovalTrustProvider>
    </ShellAnnouncesRequests.Provider>
    </MemberStartTrust.Provider>
    </PublicNames.Provider>
    </ProjectGitHubContext.Provider>
    </BoardNoticeContext.Provider>
    </BoardRecoverContext.Provider>
    </BoardEditAwayContext.Provider></BoardEditContext.Provider>
    </BoardPickupContext.Provider>
    </BoardReviewSwitchContext.Provider>
    </TaskRefContext.Provider>
    </BoardNoticesContext.Provider>
    </ShowAcceptedTasks.Provider>
    </BoardReviewContext.Provider>
    </TaskAnchorAccess.Provider>
    </AcknowledgeHandoffContext.Provider>
    </JobActionsContext.Provider></ChatActionsContext.Provider>
    </TranscriptContext.Provider>
    </LastReplyContext.Provider>
    </ClipboardShare.Provider>
    </RestartAgentContext.Provider>
    </CloseAgentContext.Provider>
    </QuotaProvider>
    </DefaultLoginAccess.Provider>
    </AnswerHoldsProvider>
    </MachineTypingContext.Provider>
    </TypingGrantsContext.Provider>
    </PauseAccess.Provider></TypingOwnerContext.Provider>
    </ComposerImagesContext.Provider></PaneImagesContext.Provider>
    </TypingOkContext.Provider>
    </WindowFrame.Provider>
  );
}

// The demo window (no hub): the login-fix workspace of the demo agents, so the review screen, the file browser and the tool panes can be
// seen and tested. Another demo workspace is a clean, empty folder.
const demoLoadDiff = async (a: AgentTileModel, path?: string) => (a.workspaceRef?.id === 'login-fix' ? demoDiff(path) : '');
const emptyFiles: WorkspaceFiles = { list: async () => [], read: async () => { throw new Error('not found'); } };
const demoFilesOf = (a: AgentTileModel) => (a.workspaceRef ? (a.workspaceRef.id === 'login-fix' ? demoFiles : emptyFiles) : undefined);

export function pickupAgentKinds(
  agents: ReadonlyArray<{ projectId?: string; kind?: string }>,
  projectId: string,
): string[] {
  return [...new Set(agents.flatMap((a) => (a.projectId && sameProject(a.projectId, projectId) && a.kind ? [a.kind] : [])))];
}

export function isLocalReviewGrantPending(
  grantAsk: {
    node?: string | null;
    body?: {
      localTaskReviewDecide?: {
        projectId?: string | null;
        taskId?: string | null;
        reportRevision?: { toString(): string } | string | number | bigint | null;
      } | null;
    } | null;
  } | null | undefined,
  writer: string,
  request: {
    projectId?: string | null;
    taskId?: string | null;
    reportRevision?: { toString(): string } | string | number | bigint | null;
  },
): boolean {
  const held = grantAsk?.body?.localTaskReviewDecide;
  return !!held && grantAsk?.node === writer && !!held.projectId && !!request.projectId
    && sameProject(held.projectId, request.projectId) && held.taskId === request.taskId
    && held.reportRevision?.toString() === request.reportRevision?.toString();
}
