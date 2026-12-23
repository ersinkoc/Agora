import { SidebarNeeds } from '../office/sidebarNeeds';
import { LinkChip, LinkNotice } from './LinkChip';
import type { ActionResult } from '../net/refusal';
import { copyOrSay } from '../net/copyRefused';
import { useToastRoom } from '../shell/toastRoom';
import { BoardTaskNavigation, currentTaskTarget, type TaskContextAction, type TaskContextActions, type TaskContextTarget } from './boardTaskNavigation';
import { canCleanWorkspaces } from '../net/workspaces';
import { WorkspaceCleanup, type WorkspaceActions } from './WorkspaceCleanup';
import { asksUnderHeader } from '../net/chatView';
import { Arrangement, requestShown, useAnswerGuard, type AnswerResult } from './useAnswerGuard';
import { useCallback, useContext, useEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from 'react';
import { t } from '../i18n';
import { askKind } from './ApprovalRequest';
import { agentDoing } from '../office/model';
import { type AgentTileModel, machineKey, needsAttention, sortFleet, type ResumeAction } from '../model';
import type { UsageSummary } from '../net/usage';
import type { ApprovalModel, BoardModel, MachineModel, MessageModel, ProjectCost, ProjectLocation } from '../net/view';
import { projectBoard } from '../net/view';
import { visible } from '../net/hidden';
import type { TerminalSource } from '../terminal/source';
import { TypingGrantsStatus } from '../terminal/TypingGrantChip';
import { DiffDialog } from './DiffDialog';
import type { PromptSend } from './chatActions';
import type { ChatSource } from '../net/chat';
import { FilesDialog } from './FilesDialog';
import { HistoryDialog } from './HistoryDialog';
import { foldProjectId, sameProject } from '../terminal/typingGrant';
import type { CommitItem } from '../net/history';
import type { DiffSource } from '../net/diff';
import type { WorkspaceFiles } from '../net/files';
import { heldFiles } from '../net/fileview';
import { Explorer } from './Explorer';
import { Button, EmptyState } from './kit';
import type { PairingUi } from './Pairing';
import { HeaderLinks } from './HeaderLinks';
import { Icon, type IconName } from './Icon';
import { BrandMark } from './kit/BrandMark';
import { PublicReach } from './SignedIn';
import { Inspector } from './Inspector';
import { saveGroupBy } from '../net/fleetPrefs';
import { projectSpread } from '../net/fleet';
import { loadRailTab, saveRailTab, type RailTab } from './rail';
import { ThemePicker } from './ThemePicker';
import { dismiss, dismissedIds, subscribeDismissed } from '../net/dismissed';
import { loadLayout, saveLayout } from '../net/layout';
import { forgetWords } from '../net/forget';
import type { Refusal } from '../net/errorText';
import { Resizer } from './Resizer';
import type { StartChoice } from './StartApproval';
import type { HelperGrant } from './HelperGrants';
import { type Action, type Workspace as WorkspaceState, PRESETS, closeTargets, findPane, reduce, tabsOf, visiblePanes, workspaceOf } from '../layout/engine';
import { hasClosed, rememberClosed, subscribeClosed, takeClosed } from '../layout/closed';
import { AgentMenuContext, type AgentMenuActions } from './agentMenu';
import { machinesHash } from '../net/paletteExtras';
import { useCommands } from '../keys/registry';
import { shownKey, useKeymap } from '../keys/view';
import { loadWorkspace, saveWorkspace } from '../layout/store';
import { useOnScreen } from '../net/onScreen';
import { MORE_ROWS, waitingElsewhere } from '../net/openUrl';
import { soundPrefs } from '../net/sounds';
import { canPlaySounds } from './chime';
import { useSoundPrefs } from './SoundSettings';
import { agentOf, assignAttention } from '../layout/streams';
import { LAYOUT_VERSION, bindOf, followOf, panesOf } from '../layout/tree';
import { Workspace } from '../layout/Workspace';
import { arrangementKey } from '../layout/geometry';
import { useLayoutMenu } from '../layout/LayoutMenu';
import { subscribePanelRequests, subscribePlaceRequests, subscribeProjectRequests, subscribeToolRequests, takePanelRequest, takePlaceRequest, takeProjectRequest, takeToolRequests, type ToolRequest } from '../layout/requests';
import { type ToolPanel, changedFolders, isToolPanel, soleTarget, toolTarget } from '../net/paneTools';
import { Menu, type MenuItem } from '../layout/Menu';
import { BUILTIN_REGISTRY, type HostActions } from '../layout/builtinPanels';
import { usePlugins } from '../plugins/usePlugins';
import { SafeModeNote } from '../plugins/PluginsDialog';
import { SAFE } from '../plugins/safe';
import { withPlugins } from '../plugins/registry';
import { PluginPresentation } from '../plugins/PluginPresentation';
import { GLOBAL_PANEL_COMMANDS, TOOL_PANELS, panelAvailable, type PanelSources, type PanelState, type PreviewActions, type PreviewState } from '../layout/panels';
import { CloseAgentContext } from './CloseAgent';
import { LastReplyContext } from './LastReply';
import { TranscriptContext } from '../net/transcriptView';
import { ChatActionsContext } from './chatActions';
import { setChatFocus } from './chatFocus';
import { GiveContext } from './GiveTask';
import { Shell } from '../shell/Shell';
import { PLACES } from '../shell/places';
import { addressOfPlace } from '../net/placeAddress';
import { RAIL_PX, barWidth, endFits, isNarrow, loadItem, loadPlace, loadSidebarChoices, parsePlace, savePlace, saveSidebarChoices, writeAddress, shownSideWidth, sideCap, sideMax, subscribeNarrow, useBarVariant, useCanvasInset, useSideWidth, useWindowHeight, useWindowWidth, type SidebarChoices } from '../shell/nav';
import { mainNeeds, sidebarHasNews, withoutMain } from '../shell/sidebarShown';
import { homeNeedsItem } from '../net/homeItem';
import { endedInSide, panelClick, sideForm } from '../shell/homeSide';
import { EndedInSideContext } from '../shell/sideShown';
import { ALL_BOARDS, type PlaceId, type PlaceProps, type SettingsHost, type ShellHost } from '../shell/place';

const MAX_AUTO_PINNED = 4;
// The tools' and panels' icons in the menus (t-3977), as the palette draws them (keys/commands.ts).
const TOOL_MENU_ICON: Record<(typeof TOOL_PANELS)[number], IconName> = { terminal: 'terminal', changes: 'diff', files: 'files', manager: 'folder' };
const PANEL_MENU_ICON: Partial<Record<string, IconName>> = { fleet: 'home', approvals: 'bell', tasks: 'board', messages: 'chat', usage: 'gauge', preview: 'monitor', map: 'map', theme: 'palette' };
// The icon rail of the right panel (rem, so it grows with the text size like the rail itself, `w-11`), always there; the panel's own width comes on top when it is open.
// The workspace without its agents-overview (Home) panes: what the shell draws of it.
function withoutHomePanes(ws: WorkspaceState): WorkspaceState {
  let next = ws;
  for (const p of panesOf(ws.layout.root)) if (p.panel === 'fleet') next = reduce(next, { type: 'close', pane: p.id });
  return next;
}
const homeWorkspace = () => workspaceOf({ version: LAYOUT_VERSION, root: { type: 'pane', id: 'p1', panel: 'fleet' } });
const wideFrom = (px: number) => typeof window === 'undefined' || !window.matchMedia || window.matchMedia(`(min-width: ${px}px)`).matches;
const wide = () => wideFrom(1024);
// Below this width the panes are tabs of one group (no tiling on a phone; ADR-0068).

export interface ConsoleProject { id: string; name: string }

/** The top bar's More (⋯): Preview, the addresses agents asked to open, Layout, Tools and the theme (ADR-0024 Amendment D move 3). */
function TopMore({ items, preview, open, onOpen }: { items: () => MenuItem[]; preview?: boolean; open?: boolean; onOpen?: () => void }) {
  // The dot: a preview suggestion the Preview pane has not shown yet (ADR-0088 Amendment B, t-10930), or an address an agent not on
  // screen asked to open that More has not listed yet (ADR-0196 (C), t-11453); said in the button's name too, both counted as one name.
  const label = preview && open ? t('shell-top-more-new-both') : preview ? t('shell-top-more-new-preview') : open ? t('shell-top-more-new-open') : t('shell-top-more');
  return <Menu label={label} items={items} className="ide-iconbtn" onOpen={onOpen}>
    <Icon name="more" />{(preview || open) && <span className="ide-iconbtn__dot" {...(preview ? { 'data-preview-unseen': '' } : {})} {...(open ? { 'data-open-new': '' } : {})} aria-hidden />}
  </Menu>;
}

// The one window, laid out like an editor: the agents on the left as a tree, the terminals you are watching as tabs in the
// middle (or side by side), details on the right, and a status bar. Everything is derived from props.
export function Console({ agents, machines, usage, projects = [], approvals, messages, heldMessages, boards = [], locations, terminalFor, chatOf, sendPrompt, chooseOption, loadDiff, loadHistory, filesOf, onOpen, onStart, onNewTerminal, onCommand, onForget, onResume, start, onResolve, helperGrants, revokeGrant, notice, link, behind = false, onLock, onRetry, pairing, guest, watching, previews, projectScope, workspaces, settings, machine, updateAllAgents, initialProjectAddress }: {
  agents: readonly AgentTileModel[];
  machines: readonly MachineModel[];
  usage?: UsageSummary;
  projects?: readonly ProjectCost[];
  approvals: readonly ApprovalModel[];
  messages: readonly MessageModel[];
  /** Every message the window holds (at most 50), for the Team chat place; `messages` is the 5 newest (t-4360). */
  heldMessages?: readonly MessageModel[];
  boards?: readonly BoardModel[];
  locations?: readonly ProjectLocation[];
  terminalFor: (agentId: string) => TerminalSource;
  chatOf?: (agent: AgentTileModel) => ChatSource | undefined;
  sendPrompt?: PromptSend;
  chooseOption?: (agentKey: string, kind: 'mode' | 'model', id: string) => Promise<ActionResult>;
  loadDiff?: (agent: AgentTileModel, path?: string) => Promise<DiffSource>;
  loadHistory?: (agent: AgentTileModel) => Promise<CommitItem[]>;
  filesOf?: (agent: AgentTileModel) => WorkspaceFiles | undefined;
  onOpen: (agentId: string) => void;
  onStart?: (machine?: string) => void;
  // "New terminal": starts a plain terminal on a machine; it opens as a Terminal pane of this window.
  onNewTerminal?: (machine?: string) => void;
  onCommand?: () => void;
  // Ask the hub to forget a closed agent for every client (ADR-0053); false when it could not (an older hub), and it is only hidden here.
  onForget?: (agentId: string) => Promise<string | Refusal | undefined>;
  // ADR-0060: resume an interrupted agent (or start it again in its folder); undefined when it did, else the error code.
  onResume?: (agent: AgentTileModel, action: ResumeAction) => Promise<string | undefined>;
  start?: ReactNode;
  // Left out in a viewer's window (ADR-0106): every request is shown read-only, with no answers.
  onResolve?: (a: ApprovalModel, approved: boolean, choice?: StartChoice, always?: boolean) => AnswerResult;
  // ADR-0057: what an agent may still start without asking, and taking that back.
  helperGrants?: (agent: AgentTileModel) => Promise<HelperGrant[]>;
  revokeGrant?: (agent: AgentTileModel, grant: HelperGrant) => Promise<void>;
  notice?: string;
  link: 'connecting' | 'live' | 'offline';
  // t-5406: the link is live but this window is behind what the hub sends it (net/behind.ts). Never drawn with "Connecting".
  behind?: boolean;
  // ADR-0067: sign this window out (its session ends at the hub); agents keep running.
  onLock?: () => void;
  // Try the hub now instead of after the wait, offered while it is unreachable.
  onRetry?: () => void;
  // ADR-0065: machines asking to join, for an owner's session.
  pairing?: PairingUi;
  // The hub said this session is not the owner's: an empty window says no project is theirs yet (#904).
  guest?: boolean;
  // ADR-0106: the hub said this person is a viewer; the window only watches.
  watching?: boolean;
  // ADR-0088: the previews this window may show, and its paths to open, close and enter one.
  previews?: { state: PreviewState; actions: PreviewActions; machines?: readonly MachineModel[] };
  projectScope?: { selected?: ConsoleProject; select: (project?: ConsoleProject) => void };
  /** ADR-0064 decision 3: the owner's workspace clean-up, for Remove workspace on a closed agent. */
  workspaces?: WorkspaceActions;
  /** t-3703: one Settings section as the shell's Settings place draws it (the app's Settings page, that section only). */
  settings?: SettingsHost;
  /** ADR-0024 Amendment C (S3): one part of a machine's details, for the Machines place (`ShellHost.machine`). */
  machine?: ShellHost['machine'];
  updateAllAgents?: ShellHost['updateAllAgents'];
  /** A Projects link takes precedence over the remembered place on this mount, even before its board arrives. */
  initialProjectAddress?: { item?: string; section?: string };
}) {
  const cleared = useSyncExternalStore(subscribeDismissed, dismissedIds, dismissedIds);
  // What was cleared stays hidden only while the agent is closed: one that runs again (a new run under the same id) is back in the list.
  const fleet = useMemo(() => sortFleet(agents.filter((a) => !(a.closed && cleared.has(a.id)))), [agents, cleared]);
  const spread = useMemo(() => projectSpread(fleet), [fleet]);
  const [now, setNow] = useState(Date.now());
  useEffect(() => { const id = setInterval(() => setNow(Date.now()), 15000); return () => clearInterval(id); }, []);
  const saved = useRef(loadLayout()).current;
  // The panes (ADR-0068): a tree of splits, tab groups and panes, kept for this visit and in this browser.
  const [stored, setStored] = useState(() => {
    // A window nobody has arranged opens on Home, the fleet console; agents opened for you wait in tabs beside it.
    const cur = loadWorkspace();
    return !cur.touched && panesOf(cur.ws.layout.root).every((p) => p.panel === 'empty') ? { ws: homeWorkspace(), touched: false } : cur;
  });
  const narrow = useSyncExternalStore(subscribeNarrow, isNarrow, () => false);
  // t-4151: when the link last stopped being live, so the shell's offline card says how old the view is; back to live forgets it.
  const [offlineSince, setOfflineSince] = useState<number | undefined>(undefined);
  useEffect(() => { setOfflineSince((was) => (link === 'live' ? undefined : was ?? Date.now())); }, [link]);
  // Home is a place, so the Overview pane a window nobody arranged opens on (`homeWorkspace`) is hidden. t-11609: one the person put
  // in their own layout (Show…, the + menu, the palette, or a layout they arranged before) is drawn, beside the place.
  const ws = useMemo(() => (stored.touched ? stored.ws : withoutHomePanes(stored.ws)), [stored]);
  // Every layout change goes through the reducer. One the user makes (not focusing or switching tabs) marks the window as
  // arranged by them: agents stop opening on their own.
  // The panes a close takes are noted first, for Reopen closed tab (t-3729), from the workspace as it is now (never inside the updater,
  // which React may run twice).
  const wsNow = useRef(ws);
  wsNow.current = ws;
  // A change acts on the workspace as drawn, so the hidden Overview pane of a window nobody arranged goes once anything changes.
  const dispatch = useCallback((a: Action, byUser = true) => { rememberClosed(wsNow.current, a); setStored((cur) => {
    const base = cur.touched ? cur.ws : withoutHomePanes(cur.ws);
    const next = reduce(base, a);
    if (next === base) return cur;
    const touched = cur.touched || (byUser && a.type !== 'focus' && a.type !== 'activate');
    return { ws: next, touched };
  }); }, []);
  useEffect(() => { saveWorkspace(stored, undefined, 200); }, [stored]);
  const [shellAt, setShellAt] = useState<{ place: PlaceId; item?: string; section?: string }>(() =>
    initialProjectAddress ? { place: 'board', item: initialProjectAddress.item, section: initialProjectAddress.section } : { place: loadPlace(), item: loadItem() });
  const lastProjectTab = useRef(shellAt.place === 'board' && shellAt.item && shellAt.item !== ALL_BOARDS
    ? { item: shellAt.item, section: shellAt.section } : undefined);
  // ADR-0024 Amendment C (S2): every move to a place or an item writes its address, so Back, a reload and a link come back to it; the
  // place first shown (remembered from the last visit) replaces the bare window address instead of adding a step to Back.
  const goPlace = useCallback((place: PlaceId, item?: string, replace = false, section?: string) => {
    // Returning by the icon bar keeps the last project and tab for this visit. A bare external address keeps its default.
    const remembered = place === 'board' && !item && !replace ? lastProjectTab.current : undefined;
    const at = { place, item, section, ...remembered };
    if (place === 'board' && at.item && at.item !== ALL_BOARDS) {
      lastProjectTab.current = { item: at.item, section: at.section };
    }
    setShellAt(at); savePlace(place, at.item);
    writeAddress(addressOfPlace(place, at.item, at.section), replace);
  }, []);
  // A panel asked for from outside the window (the command palette, This device, the full-size view's Preview), also one asked for just
  // before it opened. It opens in the panes, and the panes are the Agents place: go there too (from Settings it stayed unseen, t-11453).
  useEffect(() => {
    const take = () => {
      const r = takePanelRequest();
      if (!r) return;
      goPlace('agents');
      dispatch({ type: 'show', panel: r.panel, ...(r.zoom ? { zoom: true } : {}) });
    };
    take();
    return subscribePanelRequests(take);
  }, [dispatch, goPlace]);
  useEffect(() => {
    if (['', '#/'].includes(window.location.hash)) writeAddress(addressOfPlace(shellAt.place, shellAt.item), true);
    // Only when the shell comes up: later moves write their own address. A place's address the window opens on (a link, or a phone
    // widening into the window: the phone's cut-off is the shell's narrow one, 699 px) is App's to open.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const [selection, setSelection] = useState<string | undefined>();
  const [localProject, setLocalProject] = useState('');
  const selectedProject = projectScope?.selected;
  const projectFilter = projectScope ? selectedProject?.id ?? '' : localProject;
  const projectOptions = useMemo(() => {
    const groups = new Map<string, { name: string; machines: Set<string>; agents: number }>();
    for (const a of fleet) if (a.projectId) { const key = foldProjectId(a.projectId); const group = groups.get(key) ?? { name: a.project || a.projectId, machines: new Set<string>(), agents: 0 }; group.machines.add(machineKey(a)); if (!a.closed) group.agents++; groups.set(key, group); }
    // Keep an explicit project selected while a reconnect or a finished agent leaves the fleet without it.
    if (selectedProject) {
      const key = foldProjectId(selectedProject.id);
      if (!groups.has(key)) groups.set(key, { name: selectedProject.name, machines: new Set(), agents: 0 });
    }
    return [...groups.entries()];
  }, [fleet, selectedProject]);
  useEffect(() => {
    if (localProject && !projectOptions.some(([id]) => sameProject(id, localProject))) setLocalProject('');
  }, [localProject, projectOptions]);
  const chooseProject = (id: string) => {
    if (projectScope) {
      const option = projectOptions.find(([projectId]) => sameProject(projectId, id));
      projectScope.select(option ? { id, name: option[1].name } : undefined);
    } else setLocalProject(id);
    // The first view of a project opens its agents, so there is something of it to watch.
    if (id && !shownAgents.some((key) => fleet.some((a) => a.id === key && a.projectId !== undefined && sameProject(a.projectId, id)))) {
      for (const a of fleet.filter((x) => x.projectId !== undefined && sameProject(x.projectId, id)).slice(0, MAX_AUTO_PINNED)) dispatch({ type: 'open', agent: a.id, background: true });
    }
  };
  // A project asked for from outside (the command palette): its agents are shown, as when it is chosen in the list.
  const chooseProjectRef = useRef(chooseProject);
  chooseProjectRef.current = chooseProject;
  useEffect(() => {
    const take = () => { const id = takeProjectRequest(); if (id) { setShowAgents(true); chooseProjectRef.current(id); } };
    take();
    return subscribeProjectRequests(take);
  }, []);
  const [, textSize] = useState(0); // the size buttons follow the stored choice
  useEffect(() => { const on = () => textSize((n) => n + 1); window.addEventListener('agora-terminal-size', on); return () => window.removeEventListener('agora-terminal-size', on); }, []);
  const [showAgents, setShowAgents] = useState(saved?.showAgents ?? wide());
  // The right panel starts open on a wide window; in the shell from 1280 px, since the icon bar and the second area take room too (at
  // 1200 px six panes were 171 px wide, too narrow for a chat's log and its message box: e2e-pane-composer).
  const [showDetails] = useState(saved?.showDetails ?? wideFrom(1280));
  // The right panel's rail: which subject it opens on, remembered in this browser (whether it is open is part of the saved layout).
  const [railTab, setRailTabState] = useState<RailTab>(() => loadRailTab() ?? 'needs');
  const setRailTab = useCallback((x: RailTab, remember = true) => { setRailTabState(x); if (remember) saveRailTab(x); }, []);
  const [leftWidth] = useState(saved?.leftWidth ?? 272);
  const [rightWidth, setRightWidth] = useState(saved?.rightWidth ?? 320);
  // t-6494: the window's toasts keep clear of the right column (its rail or the open panel), whatever width it has.
  const shellEnd = useRef<HTMLDivElement>(null);
  useToastRoom(shellEnd, true);
  // t-4132 (agent-191, after white/agent-85's WebView2 check): in the shell the panes keep MAIN_MIN beside the icon bar, the second area
  // and the right sidebar. While they would not, the right sidebar folds to its rail by itself (the person's choice stays open, and the
  // rail says why); it opens again by itself once there is room. Opened from its rail while folded for room, it shows as the person asked.
  const windowWidth = useWindowWidth();
  // The bar and Nightfall's canvas gaps: room beside the list and the panes that neither gets.
  const frameBar = barWidth(useBarVariant(), useWindowHeight()) + useCanvasInset();
  const sideDragged = useSideWidth();
  const sideShown = showAgents ? shownSideWidth(sideDragged, sideMax(windowWidth)) : 0;
  const endRoom = endFits(windowWidth, frameBar, sideShown, rightWidth);
  const [overFloor, setOverFloor] = useState(false);
  useEffect(() => { if (endRoom) setOverFloor(false); }, [endRoom]);
  // t-4267 (UI round 3, R3-6): in the shell whether the right sidebar is open is remembered per place once the person opens or folds it
  // there. Settings and Team chat start folded, and other places with no choice follow the window's sidebar default (t-3974).
  const [placeSidebar, setPlaceSidebar] = useState<SidebarChoices>(() => loadSidebarChoices());
  // Home's sidebar starts open again (the maintainer's Q5, 2026-12-20, t-11691; t-11053 had folded it), as the quiet "Changes · Finished"
  // column (ADR-0024 Amendment D, move 2); its subjects, without Needs you (Home's list is the queue), are the panel icon's next click.
  // The person's own choice on Home still wins.
  const placeDefault = shellAt.place !== 'settings' && shellAt.place !== 'chat';
  const showHere = placeSidebar[shellAt.place] ?? (placeDefault && showDetails);
  const detailsShown = showHere && (endRoom || overFloor);
  const foldedForRoom = showHere && !detailsShown;
  const setDetailsOpen = useCallback((open: boolean) => {
    setOverFloor(open && !endRoom);
    setPlaceSidebar((cur) => { const next = { ...cur, [shellAt.place]: open }; saveSidebarChoices(next); return next; });
  }, [endRoom, shellAt.place]);
  // ADR-0024 Amendment D, move 2 (the maintainer's "evet", 2026-12-20): on Home the open sidebar is a quiet "Changes · Finished" column
  // until the person asks for its subjects (the panel icon's second click, a subject's key or rail button). For this visit only: Home
  // opens on the column again. Opening the sidebar from folded starts on the column.
  const [homeTabs, setHomeTabs] = useState(false);
  useEffect(() => { if (shellAt.place !== 'home') setHomeTabs(false); }, [shellAt.place]);
  const quietSide = sideForm(shellAt.place, homeTabs) === 'quiet';
  const endedSide = endedInSide(shellAt.place, detailsShown, homeTabs);
  const openSide = useCallback((open: boolean) => { if (open && !detailsShown) setHomeTabs(false); setDetailsOpen(open); }, [detailsShown, setDetailsOpen]);
  const clickPanel = () => { const next = panelClick(shellAt.place, detailsShown, homeTabs); setDetailsOpen(next.open); setHomeTabs(next.tabs); };
  // t-4478 (R6-4): while the shell's right sidebar is open it draws the requests, so the Office's campus column points to it instead of
  // listing them again; the way there opens the sidebar on Needs you.
  const sidebarNeeds = useMemo(() => (detailsShown ? () => { setRailTab('needs'); setDetailsOpen(true); } : undefined), [detailsShown, setRailTab, setDetailsOpen]);
  const [reviewing, setReviewing] = useState<string | undefined>();
  const [browsing, setBrowsing] = useState<string | undefined>();
  const [history, setHistory] = useState<string | undefined>();

  // Until the user arranges the window, watch the first few agents (those that need you come first). A new agent joins while there
  // is room; one that is gone leaves (its tab closes, a pane of its own stays empty). Nothing is reordered, so a terminal never jumps.
  useEffect(() => {
    // Before the first snapshot there is no fleet to compare with: keep what was open rather than dropping it.
    if (fleet.length === 0) return;
    setStored((cur) => {
      let next = reduce(cur.ws, { type: 'prune', alive: new Set(fleet.map((a) => a.id)) });
      if (!cur.touched) {
        const shown = new Set(panesOf(next.layout.root).map(bindOf).filter((x): x is string => !!x));
        const room = fleet.filter((a) => !a.closed && a.state !== 'finished' && a.state !== 'unknown' && !shown.has(a.id)).slice(0, Math.max(0, MAX_AUTO_PINNED - shown.size));
        for (const a of room) next = reduce(next, { type: 'open', agent: a.id, background: true });
      }
      return next === cur.ws ? cur : { ...cur, ws: next };
    });
  }, [fleet, stored.touched]);

  // Panes that follow attention each show a different agent that needs you, oldest first, and keep it while it still does.
  const attentionPanes = useMemo(() => panesOf(ws.layout.root).filter((p) => followOf(p) === 'attention').map((p) => p.id), [ws.layout]);
  const waiting = useMemo(() => needsAttention(fleet).map((a, i) => [a, i] as const).sort(([a, i], [b, j]) => (a.since ?? Infinity) - (b.since ?? Infinity) || i - j).map(([a]) => a.id), [fleet]);
  const lastAttention = useRef<ReadonlyMap<string, string>>(new Map());
  const attentionMap = useMemo(() => assignAttention(attentionPanes, lastAttention.current, waiting), [attentionPanes, waiting]);
  useEffect(() => { lastAttention.current = attentionMap; }, [attentionMap]);
  const bindings = useMemo(() => ({ selection, attention: attentionMap }), [selection, attentionMap]);
  const allPanes = useMemo(() => panesOf(ws.layout.root), [ws.layout.root]);
  const shownAgents = [...new Set(allPanes.map((p) => agentOf(p, bindings)).filter((x): x is string => !!x))];
  const focusedPane = findPane(ws.layout, ws.focus);
  const current = focusedPane ? fleet.find((a) => a.id === agentOf(focusedPane, bindings)) : undefined;
  const previewMachine = useRef<string | undefined>(undefined);
  if (current?.machineId) previewMachine.current = current.machineId;
  // What is on screen for the sounds and the finished mark: the agents whose own view (the agent or its terminal) is in a visible pane, and
  // the focused pane's agent when that pane is one of them.
  const viewPanes = visiblePanes(ws, narrow).filter((p) => p.panel === 'agent' || p.panel === 'terminal');
  useOnScreen(focusedPane && viewPanes.some((p) => p.id === focusedPane.id) ? agentOf(focusedPane, bindings) : undefined, viewPanes.map((p) => agentOf(p, bindings)).filter((x): x is string => !!x));
  // The tools (Terminal, Changes, Files, File manager) as panes beside the agent in focus. A pane that already shows that tool for that
  // agent comes to the front instead of a second one; a terminal for an agent that is already on screen brings that agent forward.
  const openTool = (panel: ToolPanel, agentId?: string) => {
    const agent = agentId ?? toolTarget(panel, current) ?? soleTarget(panel, fleet);
    const shown = panel === 'terminal' && agent ? allPanes.find((p) => bindOf(p) === agent && (p.panel === 'agent' || p.panel === 'terminal')) : undefined;
    if (shown) dispatch({ type: 'activate', pane: shown.id });
    else dispatch({ type: 'show', panel, ...(agent ? { bind: { agent } } : {}) });
  };
  // Requests from outside (the command palette, a terminal just started): one for an agent the fleet does not hold yet waits for it.
  const toolRef = useRef(openTool);
  toolRef.current = openTool;
  const fleetIds = useRef(new Set<string>());
  fleetIds.current = new Set(fleet.map((a) => a.id));
  const waitingTools = useRef<(ToolRequest & { at: number })[]>([]);
  // The tool opens in the panes, and the panes are the Agents place: go there as a panel does (t-11999, the t-11453 follow-up), and not
  // when already there, so the agent it shows and Back stay as they are. One that waits for its agent goes when it opens.
  const placeNow = useRef(shellAt.place);
  placeNow.current = shellAt.place;
  const runTools = useCallback(() => {
    const all = [...waitingTools.current, ...takeToolRequests().map((r) => ({ ...r, at: Date.now() }))];
    waitingTools.current = [];
    for (const r of all) {
      if (r.wait && r.agent && !fleetIds.current.has(r.agent)) { if (Date.now() - r.at < 30_000) waitingTools.current.push(r); continue; }
      if (!isToolPanel(r.panel)) continue;
      if (placeNow.current !== 'agents') { placeNow.current = 'agents'; goPlace('agents'); }
      toolRef.current(r.panel, r.agent);
    }
  }, [goPlace]);
  useEffect(() => { runTools(); return subscribeToolRequests(runTools); }, [runTools]);
  useEffect(() => { if (waitingTools.current.length > 0) runTools(); }, [fleet, runTools]);
  useEffect(() => { saveLayout({ pinned: shownAgents, active: current?.id, layout: 'single', touched: stored.touched, showAgents, showDetails, leftWidth, rightWidth }); },
    [shownAgents.join('\n'), current?.id, stored.touched, showAgents, showDetails, leftWidth, rightWidth]); // eslint-disable-line react-hooks/exhaustive-deps

  // The tree: selecting an agent shows it in a pane that follows the selection; else it opens in the pane in focus (as a tab) or
  // comes to the front where it is shown; selecting the one in focus closes it.
  const select = (id: string) => {
    setSelection(id);
    if (allPanes.some((p) => followOf(p) === 'selection')) return;
    if (focusedPane && bindOf(focusedPane) === id && visiblePanes(ws, narrow).some((p) => p.id === focusedPane.id)) dispatch({ type: 'close', pane: focusedPane.id });
    else dispatch({ type: 'open', agent: id });
  };
  const presetAgents = () => [...new Set([...shownAgents, ...fleet.filter((a) => !a.closed).map((a) => a.id)])];
  const resetLayout = () => setStored({ ws: homeWorkspace(), touched: false });

  // Where the panes are drawn and what they show (#1048): a move, a split, a resize, another tab in front or a pane that shows another
  // agent restarts the dwell of every request card in this window (`Arrangement`), the side panel's and Home's included; never a pane
  // taking the focus.
  const arrangement = useMemo(() => arrangementKey(ws, narrow, [showAgents ? leftWidth : 0, showDetails ? rightWidth : 0], (p) => agentOf(p, bindings)), [ws, narrow, showAgents, leftWidth, showDetails, rightWidth, bindings]);
  // T44 (`useAnswerGuard`, as Home's queue): one guard for every card above a terminal or a composer in this window's panes. Its layout is
  // every request with what its card shows and where the panes are, so a card that comes, goes or changes in any pane, or a pane that moves,
  // restarts the dwell everywhere; a request is answered once, whichever pane (or other surface: the window's holds) it was answered in.
  const banners = useAnswerGuard(approvals.map((x) => x.id), (status) => JSON.stringify([arrangement, approvals.map((x) => { const a = fleet.find((f) => f.id === x.agentId); return [requestShown(x, a), a ? asksUnderHeader(a) : null, status(x.id)]; })]), link !== 'live');
  // The command paths the app installs for the whole window (closing an agent, an agent's settings, giving a task): the panes' panels
  // get them through their actions.
  const closeAgent = useContext(CloseAgentContext);
  const chatActions = useContext(ChatActionsContext);
  const give = useContext(GiveContext);
  const lastReply = useContext(LastReplyContext);
  const transcript = useContext(TranscriptContext);
  const attention = needsAttention(fleet);
  const changed = changedFolders(fleet, projectFilter);
  const find = (id?: string) => fleet.find((a) => a.id === id);

  // The window's commands (docs/ux/keybindings.md). Editor habits by default: Alt+1…9 picks a tab of the group in focus (or a pane, when
  // it has no tabs), Ctrl/⌘+B hides or shows the agent list; the layout menu's and the pane bar's actions have no keys until the person
  // gives them some in Settings > Keyboard.
  const tabTargets = (!narrow && !ws.zoom ? tabsOf(ws.layout, ws.focus) : undefined) ?? (narrow ? panesOf(ws.layout.root) : visiblePanes(ws, narrow));
  const paneCount = panesOf(ws.layout.root).length;
  const closedWaiting = useSyncExternalStore(subscribeClosed, hasClosed, () => false);
  const soundsOn = useSoundPrefs().on && canPlaySounds();
  useCommands({
    'window.agents': { run: () => setShowAgents((v) => !v) },
    ...Object.fromEntries(Array.from({ length: 9 }, (_, i) => {
      const target = tabTargets[i];
      return [`pane.tab-${i + 1}`, { run: () => { if (target) dispatch({ type: 'activate', pane: target.id }); }, available: !!target }];
    })),
    ...Object.fromEntries(PRESETS.map((p) => [`layout.preset-${p}`, { run: () => dispatch({ type: 'preset', preset: p, agents: presetAgents() }), available: !narrow || p === '1x1' }])),
    'layout.maximize': { run: () => { if (ws.zoom) dispatch({ type: 'restore' }); else if (ws.focus) dispatch({ type: 'maximize', pane: ws.focus }); }, available: !!ws.zoom || (!!ws.focus && paneCount > 1) },
    'layout.split-right': { run: () => { if (ws.focus) dispatch({ type: 'split', pane: ws.focus, direction: 'row' }); }, available: !!ws.focus && !narrow },
    'layout.split-down': { run: () => { if (ws.focus) dispatch({ type: 'split', pane: ws.focus, direction: 'column' }); }, available: !!ws.focus && !narrow },
    'layout.close-pane': { run: () => { if (ws.focus) dispatch({ type: 'close', pane: ws.focus }); }, available: !!ws.focus },
    // t-3729: closing many at once, from the tab in focus; closing only closes the views, the agents keep running.
    ...Object.fromEntries((['others', 'after', 'group'] as const).map((which) => {
      const ids = ws.focus && !narrow && tabsOf(ws.layout, ws.focus) ? closeTargets(ws.layout, ws.focus, which) : [];
      return [`tabs.close-${which}`, { run: () => dispatch({ type: 'close-many', panes: ids, ...(which === 'group' ? {} : { keep: ws.focus }) }), available: ids.length > 0 }];
    })),
    'layout.close-all': { run: () => { if (ws.focus) dispatch({ type: 'close-many', panes: closeTargets(ws.layout, ws.focus, 'all') }); }, available: !!ws.focus && panesOf(ws.layout.root).some((p) => p.panel !== 'empty') },
    'layout.reopen': { run: () => { const c = takeClosed((id) => fleet.some((x) => x.id === id)); if (c) dispatch({ type: 'reopen', pane: c }); }, available: closedWaiting },
    'layout.move-out': { run: () => { if (ws.focus) dispatch({ type: 'detach', pane: ws.focus }); }, available: !narrow && (tabsOf(ws.layout, ws.focus)?.length ?? 0) > 1 },
    'agent.copy-name': { run: () => { if (current) void copyOrSay(current.name); }, available: !!current,
      label: current ? t('agent-copy-name-of', { name: current.name }) : undefined },
    'layout.reset': { run: () => resetLayout() },
    // The focused pane's agent's sounds, muted or not, while sounds are on (the agent's menu has the same choice).
    'agent.mute-sounds': { run: () => { if (current) soundPrefs.setMuted(current.id, !soundPrefs.isMuted(current.id)); }, available: soundsOn && !!current && !current.closed,
      label: current ? t(soundPrefs.isMuted(current.id) ? 'palette-agent-unmute' : 'palette-agent-mute', { name: current.name }) : undefined },
  });
  const keymap = useKeymap();
  const paletteKey = shownKey(keymap, 'palette.open', ' ');

  // Removing closed agents from the list: for every client when the hub can forget them. A hub that does not know the command can only
  // hide them here; any other refusal (permission, the agent running again) is shown with its reason and nothing is hidden.
  const [forgetError, setForgetError] = useState<string | Refusal | undefined>();
  const forgetGen = useRef(0);
  useEffect(() => { forgetGen.current++; setForgetError(undefined); }, [onForget]);
  useEffect(() => () => { forgetGen.current++; }, []);
  const removeClosed = (ids: string[]) => {
    if (!onForget) { dismiss(ids); return; }
    const gen = ++forgetGen.current;
    setForgetError(undefined);
    for (const id of ids) {
      void onForget(id).then((refused) => {
        const code = typeof refused === 'object' ? refused.code : refused;
        if (forgetGen.current !== gen || !refused || !code) return;
        if (code === 'protocol.invalid_message' || code === 'protocol.capability_missing') dismiss([id]);
        else setForgetError(refused);
      }, () => { if (forgetGen.current === gen) setForgetError('hub.unreachable'); });
    }
  };

  // ADR-0060: Resume or Start again, and why it did not happen, per agent.
  const [resumeError, setResumeError] = useState<{ id: string; code: string } | undefined>();
  const [resuming, setResuming] = useState<string | undefined>();
  const resumeGen = useRef(0);
  // The agent whose resume runs: a second click on it is ignored (audit F381), while another agent's click takes over, as before
  // (its tile's buttons are not disabled, so ignoring it would leave the click without an answer).
  const resumingRef = useRef<string | undefined>(undefined);
  useEffect(() => { resumeGen.current++; resumingRef.current = undefined; setResuming(undefined); setResumeError(undefined); }, [onResume]);
  useEffect(() => () => { resumeGen.current++; resumingRef.current = undefined; }, []);
  const resume = onResume ? (a: AgentTileModel, action: ResumeAction) => {
    if (resumingRef.current === a.id) return;
    resumingRef.current = a.id;
    const gen = ++resumeGen.current;
    setResumeError(undefined);
    setResuming(a.id);
    void onResume(a, action).then(
      (code) => { if (resumeGen.current !== gen) return; resumingRef.current = undefined; setResuming(undefined); if (code) setResumeError({ id: a.id, code }); },
      () => { if (resumeGen.current === gen) { resumingRef.current = undefined; setResuming(undefined); } },
    );
  } : undefined;

  const showPanel = (panel: string) => dispatch({ type: 'show', panel });
  const toolItems = (includePreview: boolean): MenuItem[] => [
    ...TOOL_PANELS.map((p) => ({ label: t(`palette-open-${p}`), icon: TOOL_MENU_ICON[p], command: `tool.${p}`, run: () => openTool(p) })),
    ...GLOBAL_PANEL_COMMANDS.filter(({ id }) => panelAvailable(id, includePreview && !!previews))
      .map(({ id, label }, i) => ({ label: t(label), icon: PANEL_MENU_ICON[id] ?? 'layout', command: `panel.${id}`, divider: i === 0, run: () => showPanel(id) })),
  ];
  // The + of a tab group offers the same panels as the launcher, together with the start actions.
  const plusItems = (): MenuItem[] => [
    ...(onStart ? [{ label: t('action-start-agent'), run: () => onStart() }] : []),
    ...(onNewTerminal ? [{ label: t('pane-new-terminal'), run: () => onNewTerminal() }] : []),
    ...toolItems(true).map((item, i) => i === 0 && (onStart || onNewTerminal) ? { ...item, divider: true } : item),
  ];
  // Home: the fleet console. A tile opens its agent like the tree does.
  const openFromFleet = (id: string) => {
    setSelection(id);
    if (allPanes.some((p) => followOf(p) === 'selection')) return;
    dispatch({ type: 'open', agent: id });
  };
  // A place asked for from outside the shell (App: a notification's click, the palette's Home); an agent asked for there opens as from Home.
  useEffect(() => {
    const take = () => {
      const r = takePlaceRequest();
      const place = parsePlace(r?.place);
      if (!r || !place) return;
      if (place === 'agents' && r.item) openFromFleet(r.item);
      goPlace(place, r.item, r.replace, r.section);
    };
    take();
    return subscribePlaceRequests(take);
  });
  // What the panes' panels may see and do (ADR-0068 rung 3, layout/panels.ts): read-only slices of this window's state, the reads the
  // window can make, and its own paths for every command (those the app installs as context included). The panels get nothing else.
  const [removing, setRemoving] = useState<AgentTileModel>();
  // What each agent is doing, for line two of its card in the Agents list (as the Office's desk labels say it): what it asks you, else
  // the board task it holds, else what it is doing now (ADR-0161).
  const doingOf = useMemo(() => {
    const asking = new Map(approvals.map((approval) => [approval.agentId, approval]));
    const tasksOf = buildTasksByProject(boards);
    return (a: AgentTileModel): string | undefined => {
      const ask = a.state === 'needs-you' ? asking.get(a.id) : undefined;
      if (ask) return t(`office-asks-${askKind(ask)}`);
      return agentDoing(a, tasksForProject(tasksOf, a.projectId), a, 60);
    };
  }, [approvals, boards]);
  const panelState: PanelState = Object.freeze({ fleet, machines, approvals, attention, changed, messages, boards, locations, usage, projects, now, link, notice, guest, watching, forgetError, resumeError, resuming, previews: previews?.state, previewMachine: previewMachine.current, previewMachines: previews?.machines });
  const panelSources: PanelSources = Object.freeze({ chatOf, filesOf, loadDiff, loadHistory, helperGrants });
  // A closed agent's Remove workspace: offered for a worktree Agora made (its `agent/` branch) on a machine that answers the clean-up.
  const removeWorkspaceOf = workspaces ? (a: AgentTileModel) => {
    const m = machines.find((x) => x.id === a.machineId);
    return a.closed && a.worktree?.branch.startsWith('agent/') && m && canCleanWorkspaces(m) ? () => setRemoving(a) : undefined;
  } : undefined;
  const panelActions: HostActions = Object.freeze({
    openAgent: onOpen, openFromHome: openFromFleet, openTool, review: setReviewing, history: setHistory, browse: setBrowsing,
    showNeeds: () => { setRailTab('needs'); setDetailsOpen(true); }, showChanges: () => { setRailTab('changes'); setDetailsOpen(true); },
    showMessages: (id: string) => { setChatFocus(id); setRailTab('messages'); setDetailsOpen(true); },
    dismiss, forget: onForget ? removeClosed : undefined, resume, start: onStart, newTerminal: onNewTerminal ? () => onNewTerminal() : undefined, retry: onRetry,
    resolve: onResolve, sendPrompt, chooseOption, revokeGrant, answers: banners, pairing, closeAgent, lastReply, transcript, chat: chatActions, give,
    previews: previews?.actions, removeWorkspaceOf, showPreview: previews ? () => showPanel('preview') : undefined,
  });
  // In the shell the old right panel's subjects are places: what asked for one goes there, and an agent opens in Agents' panes.
  const shellActions: HostActions = Object.freeze({
    ...panelActions,
    openAgent: (id: string) => { openFromFleet(id); goPlace('agents', id); },
    openFromHome: (id: string) => { openFromFleet(id); goPlace('agents', id); },
    openTool: (panel: ToolPanel, agentId?: string) => { openTool(panel, agentId); goPlace('agents'); },
    showNeeds: () => goPlace('home'), showChanges: () => goPlace('board', ALL_BOARDS, false, 'changes'),
    showMessages: (id: string) => { setChatFocus(id); goPlace('chat', id); },
    showPreview: previews ? () => { goPlace('agents'); showPanel('preview'); } : undefined,
  });
  // In the shell, Home is a place of its own: the panes hold agents and tools, never a second Home, and an empty window says to pick an agent.
  const welcome = fleet.length
    ? <EmptyState icon="agents" title={t('shell-agents-empty')} line={t('shell-agents-empty-hint')} />
    : <EmptyState icon="agents" title={t('sidebar-no-agents')}
        line={t(onStart ? 'fleet-firstrun-text' : 'fleet-watch-text')}
        action={onStart && <Button variant="primary" onClick={() => onStart()}>{t('action-start-agent')}</Button>} />;
  // The panels: the built-ins, then the panels of the plugins this browser loaded and the person granted (ADR-0114; none in safe mode).
  const plugins = usePlugins();
  const panels = useMemo(() => withPlugins(BUILTIN_REGISTRY, plugins.plugins), [plugins]);

  const taskTarget = (target: TaskContextTarget, action: TaskContextAction) => {
    if (!currentTaskTarget(boards, target, action)) return;
    const agent = find(target.agentId);
    if (agent?.projectId && sameProject(agent.projectId, target.projectId) && !agent.closed && agent.workspaceRef) return agent;
  };
  const taskNavigation: TaskContextActions = link === 'live' ? {
    conversation: chatOf ? (target) => {
      const agent = taskTarget(target, 'conversation');
      if (!agent || agent.terminal !== false) return false;
      dispatch({ type: 'show', panel: 'conversation', bind: { agent: agent.id } });
      return true;
    } : undefined,
    files: filesOf ? (target) => {
      const agent = taskTarget(target, 'files');
      if (!agent) return false;
      openTool('files', agent.id);
      return true;
    } : undefined,
    history: loadHistory ? (target) => {
      const agent = taskTarget(target, 'history');
      if (!agent || agent.git === false) return false;
      setHistory(agent.id);
      return true;
    } : undefined,
  } : {};

  // t-3729: what an agent's right-click menu can do here (its row, its tile on Home, its pane's header). One object for the whole visit
  // that calls through to this render's actions, so a tile drawn earlier (Home's tiles are memoized) never acts on an old layout.
  const agentMenuNow: AgentMenuActions = {
    // Shown, never closed (selecting the agent in focus closes it; the menu's Open does not).
    open: (id) => { if (!find(id)) return; setSelection(id); if (!allPanes.some((p) => followOf(p) === 'selection')) dispatch({ type: 'open', agent: id }); goPlace('agents', id); },
    openInNewPane: (id) => { if (ws.focus && !narrow) dispatch({ type: 'split', pane: ws.focus, direction: 'row', panel: 'agent', bind: { agent: id } }); else dispatch({ type: 'open', agent: id }); goPlace('agents', id); },
    ...(resume ? { restart: resume } : {}),
    // In the shell the board is a place of its own (t-3703).
    showBoard: () => goPlace('board'),
    showMachine: (a) => { if (a.machineId) location.hash = machinesHash(a.machineId); },
  };
  const agentMenuRef = useRef(agentMenuNow);
  agentMenuRef.current = agentMenuNow;
  const canRestart = !!resume;
  const agentMenu = useMemo((): AgentMenuActions => ({
    open: (id) => agentMenuRef.current.open?.(id),
    openInNewPane: (id) => agentMenuRef.current.openInNewPane?.(id),
    ...(canRestart ? { restart: (a, action) => agentMenuRef.current.restart?.(a, action) } : {}),
    showBoard: () => agentMenuRef.current.showBoard?.(),
    showMachine: (a) => agentMenuRef.current.showMachine?.(a),
  }), [canRestart]);
  const workspaceView = (actions: HostActions) => <Workspace ws={ws} dispatch={dispatch} fleet={fleet} bindings={bindings} narrow={narrow} panels={panels}
    state={panelState} sources={panelSources} actions={actions} terminalFor={terminalFor} plusItems={plusItems} welcome={welcome} />;
  // t-3974 (2): the shell's top bar offers the layout menu too, as a button and inside its "More" menu, with one set of dialogs.
  const shellLayout = useLayoutMenu({ ws, dispatch, agents: presetAgents, onReset: resetLayout, narrow });
  const [themeAsked, setThemeAsked] = useState(0);
  // t-4267: the shell's right sidebar never repeats what needs you that the main area shows (Home's first request, Needs you's chosen one
  // or, with none chosen, all of them): it lists the others, or says nothing else waits.
  const shownInMain = mainNeeds(shellAt.place, approvals, fleet, pairing?.cards ?? []);
  const sideNeeds = withoutMain(shownInMain, { approvals, attention, pairing });
  const inspector = <Inspector fleet={fleet} machines={machines} now={now} pairing={sideNeeds.pairing} attention={sideNeeds.attention} approvals={sideNeeds.approvals}
          calm={shownInMain ? t('shell-sidebar-nothing-else') : undefined} without={shellAt.place === 'home' ? 'needs' : undefined} notice={notice} changed={changed} boards={boards} messages={messages} {...(heldMessages ? { heldMessages } : {})} usage={usage} projects={projects} onOpen={onOpen}
          onResolve={onResolve} stale={link !== 'live'} onReview={loadDiff ? setReviewing : undefined}
          onRequest={(id) => goPlace('home', homeNeedsItem(id))} onPane={loadDiff ? (id) => openTool('changes', id) : undefined} open={detailsShown} onOpenChange={openSide} quiet={quietSide} onTabsAsked={() => setHomeTabs(true)} tab={railTab} onTab={setRailTab} foldedNote={foldedForRoom ? t('shell-sidebar-folded-for-room') : undefined} />
  // A tool, a preset or the preview opens in the panes, and the panes are the Agents place: go there first.
  const inAgents = (items: MenuItem[]): MenuItem[] => items.map((item) => ({
    ...item, ...(item.run ? { run: () => { goPlace('agents'); item.run?.(); } } : {}), ...(item.items ? { items: inAgents(item.items) } : {}),
  }));
  const showPreview = () => { goPlace('agents'); showPanel('preview'); };
  // ADR-0196 (C): an address an agent the window does not show asked to open. More lists the agent, newest first, and its row brings the
  // agent, where the pane's line has Open; the menu never opens an address itself.
  // On screen here is an agent whose view is in a visible pane of the Agents place: the panes are drawn only there. (The sounds' `onScreen`
  // keeps the panes' agents in every place, so it is not read here.)
  const drawnHere = new Set(shellAt.place === 'agents' ? viewPanes.map((p) => agentOf(p, bindings)).filter((x): x is string => !!x) : []);
  const elsewhere = waitingElsewhere(previews?.state.offers ?? [], drawnHere);
  // The dot means new: an offer More has listed (the menu was opened while it waited) no longer lights it; the row stays while it lives.
  const offerKey = (o: { agentId: string; offerId: string }) => `${o.agentId}\n${o.offerId}`;
  const [offersListed, setOffersListed] = useState<ReadonlySet<string>>(() => new Set());
  const newOffer = elsewhere.some((o) => !offersListed.has(offerKey(o)));
  const listOffers = () => { if (newOffer) setOffersListed(new Set(elsewhere.map(offerKey))); };
  // A row is the agent's name, and its host as the muted hint, cut short first (a sentence would lose its verb to the cut in Turkish). The
  // host is plain ASCII (the machine refuses any other, agora-node open_url.rs). The whole sentence is the row's title and name.
  const offerRows: MenuItem[] = elsewhere.slice(0, MORE_ROWS).map((o) => {
    const name = visible(agents.find((a) => a.id === o.agentId)?.name ?? o.agentId);
    return {
      label: name, hint: o.host, hintFirst: true, title: t('open-url-more-row', { agent: name, address: o.host }), icon: 'globe' as const,
      run: () => onOpen(o.agentId),
    };
  });
  // The agents past the rows: one row that counts them and opens the Agents place.
  const offersPast = elsewhere.length - offerRows.length;
  if (offersPast > 0) offerRows.push({ label: t('open-url-more-rest', { count: offersPast }), icon: 'agents', run: () => goPlace('agents') });
  const moreItems = (): MenuItem[] => {
    // t-4268 (the t-4232 gap audit): More is always there with Preview and Layout. ADR-0024 Amendment D move 3 (the maintainer's "evet",
    // 2026-12-20): Tools ▾ and the theme button left the top bar for More, with the same rows, commands and keys, at every width.
    // The map, Settings and Machines are places of the icon bar, so neither the bar nor More repeats them. Retry is not here (t-5390):
    // while the link is down it is offered once, in the offline banner of Home or of the Agents list.
    return [
      ...(previews ? [{ label: t('preview-panel'), icon: 'monitor' as const, command: 'panel.preview', run: showPreview, ...(previews.state.unseen ? { hint: t('preview-suggestion-new') } : {}) }] : []),
      ...offerRows,
      { label: t('layout-menu'), icon: 'layout', items: inAgents(shellLayout.items()) },
      { label: t('layout-tools'), icon: 'terminal' as const, items: inAgents(toolItems(false)) },
      { label: t('theme-chooser-open'), icon: 'palette' as const, run: () => setThemeAsked((n) => n + 1) },
    ];
  };
  const shellProps: PlaceProps = {
    state: panelState, sources: panelSources, actions: shellActions,
    // In Agents the item is the agent in the focused pane, so the breadcrumb follows the panes.
    nav: { place: shellAt.place, item: shellAt.place === 'agents' ? current?.id ?? shellAt.item : shellAt.item, section: shellAt.section, go: goPlace },
    host: {
      workspace: () => workspaceView(shellActions),
      panel: (id) => { const def = panels.get(id); return def?.render ? def.render({ pane: `shell-${id}`, panel: id, state: panelState, sources: panelSources, actions: { ...shellActions, rebind: () => {} } }) : undefined; },
      ...(settings ? { settings } : {}),
      ...(machine ? { machine, updateAllAgents } : {}),
      project: { id: projectFilter, choose: chooseProject },
      ...(offlineSince !== undefined ? { offlineSince } : {}),
      ...(heldMessages ? { heldMessages } : {}),
      agentList: (by) => <Explorer embedded stale={link !== 'live'} doingOf={doingOf} watching={watching} by={by} onBy={saveGroupBy} spread={spread} fleet={projectFilter ? fleet.filter((a) => a.projectId !== undefined && sameProject(a.projectId, projectFilter)) : fleet} machines={machines} projects={projectOptions} project={projectFilter} onProject={chooseProject} open={shownAgents} current={current?.id} onToggle={select} onStart={onStart} onCollapse={() => {}} onDismiss={removeClosed} everyone={!!onForget} forgetError={forgetError} onResume={resume} resuming={resuming} resumeError={resumeError} />,
    },
  };
  return (
    <BoardTaskNavigation.Provider value={taskNavigation}>
    <Arrangement.Provider value={arrangement}>
    <AgentMenuContext.Provider value={agentMenu}>
    <SidebarNeeds.Provider value={sidebarNeeds}>
    <EndedInSideContext.Provider value={endedSide}>
      <LinkNotice state={link} />
      <Shell places={PLACES} props={shellProps} side={showAgents} onSide={setShowAgents} sideRoom={sideCap(windowWidth, frameBar, detailsShown ? rightWidth : RAIL_PX)}
        aside={<div ref={shellEnd} className="shell-end" data-open={detailsShown} style={{ ['--shell-end-w' as string]: `${rightWidth}px` }}>
          {detailsShown && <div className="shell-end__resize"><Resizer side="end" value={rightWidth} min={260} max={560} reset={320} onChange={setRightWidth} /></div>}
          {inspector}
        </div>}
        start={<button type="button" onClick={() => goPlace('home')} aria-label={t('home-title')} title={t('home-title')} className="flex-none rounded-xs"><BrandMark /></button>}
        search={<button type="button" onClick={onCommand} disabled={!onCommand} className="shell-search flex h-8 w-full min-w-0 items-center gap-2 rounded-s border border-line bg-surface-0 px-3 text-start text-muted transition-colors duration-150 hover:border-accent hover:text-ink">
          <Icon name="search" className="size-3.5" /><span className="min-w-0 flex-1 truncate">{t('ide-command')}</span>{paletteKey && <kbd className="ide-kbd shell-search__kbd">{paletteKey}</kbd>}
        </button>}
        end={<>
          {/* t-4151 (shell-chrome.md, top bar item 3): one short word, its sentence as the tooltip, so the bar never wraps. */}
          {link !== 'live' && <LinkChip state={link} />}
          {link === 'live' && behind && <LinkChip state="behind" />}
          {/* ADR-0024 Amendment D move 3: Tools and the theme are rows of More (before: Tools ▾ and the theme button, t-3974 (2)). The
              icon bar's places (the map, Settings, Machines) are not repeated here. */}
          <span className="shell-top__more">
            <TopMore items={moreItems} preview={!!previews?.state.unseen} open={newOffer} onOpen={listOffers} />
          </span>
          {shellLayout.dialogs}
          {themeAsked > 0 && <ThemePicker key={themeAsked} trigger={false} open onOpenChange={(open) => { if (!open) setThemeAsked(0); }} />}
          {/* The right sidebar's switch (docs/ux/shell-chrome.md, top bar item 7): pressed while it is open. */}
          {/* On Home it walks folded → the quiet column → its subjects → folded (move 2): it says "Show details", not pressed, until the
              subjects show. */}
          <button type="button" className="ide-iconbtn" data-sidebar-switch aria-pressed={detailsShown && !quietSide} onClick={clickPanel}
            aria-label={t(detailsShown && !quietSide ? 'ide-hide-panel' : 'ide-show-details')} title={t(detailsShown && !quietSide ? 'ide-hide-panel' : 'ide-show-details')}><Icon name="panelRight" /></button>
          {/* One of the top bar's quiet end icons (ADR-0024 Amendment D decision 4): its word is its name, its sentence the tooltip. */}
          {onLock && <button type="button" className="ide-iconbtn" onClick={onLock} aria-label={t('lock-now')} title={t('lock-now-hint')}><Icon name="lock" /></button>}
        </>}
        status={<>
          {forgetError && <span role="alert" className="truncate text-danger">{forgetWords(forgetError)}</span>}
          {/* t-4403: a typing grant for a whole project or machine, once here rather than in every pane it covers. */}
          <TypingGrantsStatus machines={machines} projects={fleet} />
          <PublicReach variant="bar" />
          <PluginPresentation plugins={plugins.plugins} panes={allPanes} openPane={(id) => {
            goPlace('agents');
            if (ws.zoom && ws.zoom !== id) dispatch({ type: 'restore' });
            dispatch({ type: 'activate', pane: id });
          }} narrow={narrow} />
          {SAFE && <span className="flex-1" />}
          {SAFE && <SafeModeNote bar />}
        </>} />
      {start}
      {history && loadHistory && find(history) && <HistoryDialog agent={find(history) as AgentTileModel} load={loadHistory} onClose={() => setHistory(undefined)} />}
      {browsing && filesOf && find(browsing) && filesOf(find(browsing) as AgentTileModel) && <FilesDialog agent={find(browsing) as AgentTileModel} files={filesOf(find(browsing) as AgentTileModel) as WorkspaceFiles} load={loadDiff} held={heldFiles(boards, find(browsing) as AgentTileModel)} onClose={() => setBrowsing(undefined)} />}
      {removing && workspaces && <WorkspaceCleanup machine={{ id: removing.machineId ?? '', name: removing.machine }} actions={workspaces} only={{ branch: removing.worktree?.branch ?? '', folder: removing.worktree?.path ?? '' }} onClose={() => setRemoving(undefined)} />}
      {reviewing && loadDiff && find(reviewing) && <DiffDialog agent={find(reviewing) as AgentTileModel} load={loadDiff} read={filesOf?.(find(reviewing) as AgentTileModel)?.read} onClose={() => setReviewing(undefined)} />}
    </EndedInSideContext.Provider>
    </SidebarNeeds.Provider>
    </AgentMenuContext.Provider>
    </Arrangement.Provider>
    </BoardTaskNavigation.Provider>
  );
}

export function buildTasksByProject(boards: readonly BoardModel[]): Map<string, BoardModel['tasks']> {
  return new Map(
    boards
      .filter((board) => projectBoard(boards, board.projectId) === board)
      .map((board) => [foldProjectId(board.projectId), board.tasks]),
  );
}

export function tasksForProject(
  tasksOf: ReadonlyMap<string, BoardModel['tasks']>,
  projectId: string | undefined,
): BoardModel['tasks'] {
  return (projectId && tasksOf.get(foldProjectId(projectId))) || [];
}
