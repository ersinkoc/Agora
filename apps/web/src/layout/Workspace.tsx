import { AboutAgent, aboutItem, ChatSlot, HeadFrame, HeaderWarnings } from '../components/AgentHeader';
import { PreviewNotice, previewItems } from '../components/PreviewNotice';
import { PromptInfo } from '../components/PromptInfo';
import { historyAsk, searchAsk } from '../net/historyAsk';
import { AgentMenuArea } from '../components/agentMenu';
import { openTasks } from '../net/agentTasks';
import { useDecides } from '../components/taskDecides';
import { QuietNote, StateAvatar } from '../components/StateAvatar';
import { copyOrSay } from '../net/copyRefused';
import { Fragment, useContext, useEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent as ReactKeyboardEvent, type MouseEvent as ReactMouseEvent, type PointerEvent as ReactPointerEvent, type ReactNode } from 'react';
import { customVar, isCustom } from '../themes/custom';
import { assignMachineColours, knownMachineIds, machineColourVar, swatchColour, useMachineColours, type MachineColour } from '../net/machineColour';
import { t } from '../i18n';
import { endedWithError, type AgentTileModel } from '../model';
import { Icon, type IconName } from '../components/Icon';
import { RoleBadge, StatusMark, StatusPill } from '../components/kit';
import { AgentQuotaButton } from '../components/Quota';
import { ProjectFolder } from '../components/ProjectMark';
import { folderNameOf } from '../net/fleet';
import { useProjectColourOf } from '../net/projectColour';
import { setHeadView, useHeadView } from './headView';
import { useAgentRoles } from '../components/useAgentRole';
import { shownState, StateMark } from '../components/StateBadge';
import { NoAskBadge } from '../components/NoAskBadge';
import { FinishedMark } from '../components/FinishedMark';
import { type Action, type CloseMany, type Place, type Workspace as WorkspaceState, closeTargets, displayRoot, visiblePanes } from './engine';
import { type Divider, type Frame, type Rect, arrange, dragStep } from './geometry';
import { dropTarget, frameAt, movesPanes, pastThreshold, placeIn } from './paneDrag';
import { Menu, type MenuItem } from './Menu';
import { contextMenu, mergeHandlers } from './ContextMenu';
import { hasClosed, takeClosed } from './closed';
import { soundPrefs } from '../net/sounds';
import { closeAsk } from '../net/closeAgent';
import { restartPlan } from '../net/restartAgent';
import { CloseAgentContext, CloseConfirm, RestartAgentContext } from '../components/CloseAgent';
import { lastReplyAsk } from '../net/lastReply';
import { useSoundPrefs } from '../components/SoundSettings';
import { canPlaySounds } from '../components/chime';
import { TypingGrantChip, typingGrantChipFor } from '../terminal/TypingGrantChip';
import { LINE_HEIGHTS, MAX_SIZE, MIN_SIZE, SCROLLBACKS, TERMINAL_COLOURS, setTerminalPrefs, setTerminalSize, terminalPrefs, terminalSize } from '../terminal/prefs';
import { paneCount } from './LayoutMenu';
import { TabStrip } from './TabStrip';
import { useSelectionSlide } from '../components/kit/useSelectionSlide';
import { type Bindings, agentOf } from './streams';
import { type Pane, MAX_PANES, MIN_RATIO, bindOf, followOf, panesOf } from './tree';
import { Note } from './Note';
import { SAFE, safeAddress } from '../plugins/safe';
import { PANEL_INFO, panelAvailable, type PanelActions, type PanelContext, type PanelDef, type PanelInfo, type PanelRegistry, type PanelSources, type PanelState, type PluginHost } from './panels';
import { type Plan, planFocus, planOpen } from '../plugins/actions';
import { drafts } from '../plugins/drafts';
import { pluginLinkDelivery } from '../plugins/linkDelivery';
import { noticeAvailability } from '../plugins/PluginPresentation';
import { pluginPanelId } from '../plugins/package';
import { pluginStore } from '../plugins/store';
import { type OpenTerminalPluginLink, TerminalPluginLinkContext, linkGranted } from '../terminal/pluginLinks';
import type { TerminalSource } from '../terminal/source';
import { visible as visibleText } from '../net/hidden';

// The height of a pane's bar (a theme's density sets it, app.css), the space between panes (a theme's gaps and lines), and whether the
// bars are at the bottom of their panes (1) or the top (0): CSS variables the theme sets, so the layout follows it with no state of its own.
const BAR = 'var(--pane-bar-height, 2.25rem)';
const DROP_ZONE: Record<Place, CSSProperties> = {
  center: { inset: '25%' }, start: { insetBlock: 0, insetInlineStart: 0, width: '50%' }, end: { insetBlock: 0, insetInlineEnd: 0, width: '50%' },
  top: { insetInline: 0, top: 0, height: '50%' }, bottom: { insetInline: 0, bottom: 0, height: '50%' },
};
const SPLIT = 'var(--pane-split, 1px)';
const AT_END = 'var(--tabs-at-end, 0)';
const pct = (v: number) => `${(v * 100).toFixed(4)}%`;
const edge = (v: number) => v < 0.9999;
// A frame's box: logical insets, so a row reads from the right in a right-to-left language. The space between frames (`--pane-split`,
// 1px by default) shows the layout's background: the line colour, or the background when a theme sets gaps.
function box(r: Rect): CSSProperties {
  return {
    position: 'absolute', insetInlineStart: pct(r.x), insetInlineEnd: pct(1 - r.x - r.w), top: pct(r.y), bottom: pct(1 - r.y - r.h),
    marginInlineEnd: edge(r.x + r.w) ? SPLIT : 0, marginBottom: edge(r.y + r.h) ? SPLIT : 0,
  };
}
// A pane's body: the frame without its bar, which is at the top, or at the bottom when a theme says so.
function bodyBox(r: Rect): CSSProperties {
  return { ...box(r), top: `calc(${pct(r.y)} + (1 - ${AT_END}) * ${BAR})`, bottom: `calc(${pct(1 - r.y - r.h)} + ${AT_END} * ${BAR})` };
}
// A frame's bar: its height, at the top of the frame or (with the bars at the bottom) just above the space below it.
function barBox(r: Rect): CSSProperties {
  const below = edge(r.y + r.h) ? SPLIT : '0px';
  return { ...box(r), top: `calc(${pct(r.y)} + ${AT_END} * (${pct(r.h)} - ${BAR} - ${below}))`, bottom: undefined, marginBottom: 0, height: BAR };
}

// The name the user sees for a panel id (UI vocabulary, not internal terms), from the registry; an id it does not have is named as unknown.
// A plugin's panel is named by the plugin's own name as plain text, never looked up as a Fluent key (ADR-0114; the marker says whose it is).
export const panelName = (panels: Pick<PanelRegistry<PanelInfo>, 'get'>, panel: string) => {
  const def = panels.get(panel);
  if (def?.plugin) return def.plugin.name;
  if (def) return t(def.label);
  return isPluginPanel(panel) ? t('layout-panel-plugin') : t('layout-panel-unknown', { id: panel });
};

// A plugin's panel this window does not have (safe mode, or a plugin no longer kept here) is named in plain words, never by its id
// (`plugin.<id>.<panel>` is an internal name; visual-language.md, "UI vocabulary").
const isPluginPanel = (panel: string) => panel.startsWith('plugin.');
const missingNote = (panel: string) =>
  (isPluginPanel(panel) ? t(SAFE ? 'layout-panel-plugin-safe' : 'layout-panel-plugin-missing') : t('layout-panel-unknown', { id: panel }));

export { PluginMark } from '../plugins/PluginMark';
import { PluginMark } from '../plugins/PluginMark';
import { AgentNumber } from '../components/AgentNumber';
import { agentNumberLabels } from '../net/agentNumber';
export const panelLabel = (panel: string) => panelName(PANEL_INFO, panel);

export interface WorkspaceProps {
  ws: WorkspaceState;
  dispatch: (a: Action) => void;
  fleet: readonly AgentTileModel[];
  bindings: Bindings;
  narrow: boolean;
  /** The panels this window can draw (ADR-0068 rung 3): a pane's panel id is looked up here; one it does not have is "unknown". */
  panels: PanelRegistry;
  /** What each panel may see and do (its context, besides its pane and binding). The window keeps the connection and the keys. */
  state: PanelState;
  sources: PanelSources;
  actions: Omit<PanelActions, 'rebind'>;
  /** The terminal of an agent, given only to a panel that streams and only while its pane is drawn. */
  terminalFor: (agentId: string) => TerminalSource;
  welcome: ReactNode;
  /** What the + button of a tab group offers (start an agent, a terminal, the tools beside the agent in focus). */
  plusItems?: () => MenuItem[];
}

export function Workspace({ ws, dispatch, fleet, bindings, narrow, panels, state, sources, actions, terminalFor, welcome, plusItems }: WorkspaceProps) {
  const host = useRef<HTMLDivElement>(null);
  // t-3977 (the pane strip): what the agent's own row offered now sits in the pane's ⋯ (Close agent, its last reply, its sounds). Ending
  // an agent is offered only where the window's actions can (never because the app provides it around the workspace).
  const closeAgent = actions.closeAgent;
  // t-4126: Restart… stops the agent through the same confirm and then opens the start window, so it needs both.
  const restart = useContext(RestartAgentContext);
  const [detail, setDetail] = useState<{ id: string; kind: 'about' | 'prompt' }>();
  const decides = useDecides();
  const lastReply = actions.lastReply;
  const soundsOn = useSoundPrefs().on && canPlaySounds();
  const root = displayRoot(ws, narrow);
  const { frames, dividers } = useMemo(() => arrange(root), [root]);
  const visible = useMemo(() => new Set(visiblePanes(ws, narrow).map((p) => p.id)), [ws, narrow]);
  // The pane button disappears with its pane. Follow the layout's choice only if nothing else took focus.
  const closing = useRef<string | undefined>(undefined);
  const closePane = (pane: string, keyboard: boolean) => {
    closing.current = keyboard ? pane : undefined;
    dispatch({ type: 'close', pane });
  };
  useEffect(() => {
    const pane = closing.current;
    closing.current = undefined;
    if (pane && !visible.has(pane) && ws.focus && document.activeElement === document.body) {
      document.getElementById(`pane-${ws.focus}`)?.focus({ preventScroll: true });
    }
  }, [visible, ws.focus]);
  const all = panesOf(ws.layout.root);
  const count = paneCount(all.length);
  const mark = count && <span data-pane-count="" title={count} aria-label={count} className="ide-chip mx-1 flex-none self-center tabular-nums">{all.length}/{MAX_PANES}</span>;
  const byId = useMemo(() => new Map(fleet.map((a) => [a.id, a])), [fleet]);
  // t-2346: an agent's number after its name in its tab and pane bar, with the machine where two agents share one (as in the list).
  const numbers = useMemo(() => agentNumberLabels(fleet), [fleet]);
  const roles = useAgentRoles();
  const headShows = useHeadView();
  const projectColour = useProjectColourOf(fleet);
  const agentFor = (p: Pane) => { const id = agentOf(p, bindings); return id ? byId.get(id) : undefined; };
  // ADR-0113 amendment: with two machines or more, an agent's pane bar carries its machine's frame colour along its lower edge, so
  // typing into the wrong machine is harder; with one machine it would say nothing.
  const chosenColours = useMachineColours();
  const machineIds = knownMachineIds(state.machines, state.fleet);
  const frameColours = useMemo(() => assignMachineColours(machineIds, chosenColours), [machineIds.join('\u0000'), chosenColours]);
  // A pane's name: the agent it shows; for a tool (Terminal, Changes, Files, File manager) the tool first, so two panes of one agent differ.
  const panelLabel = (panel: string) => panelName(panels, panel);
  const label = (p: Pane) => { const a = agentFor(p); return visibleText(a ? (panels.get(p.panel)?.kind === 'tool' ? t('layout-tool-of', { what: panelLabel(p.panel), name: a.name }) : a.name) : followOf(p) ? t(`layout-follow-${followOf(p)}`) : panelLabel(p.panel)); };
  const [dragging, setDragging] = useState(false);
  const [drop, setDrop] = useState<{ frame: string; target: string; place: Place } | undefined>();
  // t-3078: the press that may become a pane drag (paneDrag.ts): the pane, where it was pressed, the pointer and the element holding it.
  const press = useRef<{ pane: string; x: number; y: number; pointer: number; el: Element; moved: boolean; unhook: () => void } | undefined>(undefined);
  // A drag ends with a click on the element it started from (the pointer was held there): that click selects nothing.
  const afterDrag = useRef(false);
  const endDrag = () => {
    const pr = press.current;
    press.current = undefined;
    pr?.unhook();
    if (pr?.el.hasPointerCapture(pr.pointer)) pr.el.releasePointerCapture(pr.pointer);
    setDragging(false);
    setDrop(undefined);
  };
  const single = all.length === 1;
  // A window with only Home (the fleet) or nothing in it shows Home without a pane bar (the registry's `lone`); any other panel alone
  // keeps the bar the window draws.
  const lone = single && !!panels.get(all[0]?.panel ?? '')?.lone;
  const globals = panels.offered('global').filter(({ id }) => panelAvailable(id, !!state.previews));
  const tools = panels.offered('tool');
  const tiled = frames.length > 1;

  // Choosing what a pane shows: an agent, what needs you, the selection, or a panel.
  const showItems = (p: Pane): MenuItem[] => [
    { label: t('layout-follow-attention'), checked: followOf(p) === 'attention', run: () => dispatch({ type: 'bind', pane: p.id, bind: { follow: 'attention' }, panel: 'agent' }) },
    { label: t('layout-follow-selection'), checked: followOf(p) === 'selection', run: () => dispatch({ type: 'bind', pane: p.id, bind: { follow: 'selection' }, panel: 'agent' }) },
    ...fleet.filter((a) => !a.closed).map((a, i) => ({ label: t('layout-show-agent', { name: visibleText(a.name) }), divider: i === 0, checked: bindOf(p) === a.id, run: () => dispatch({ type: 'bind', pane: p.id, bind: { agent: a.id }, panel: 'agent' }) })),
    ...globals.map(({ id: panel }, i) => ({ label: panelLabel(panel), divider: i === 0, checked: p.panel === panel, run: () => dispatch({ type: 'bind', pane: p.id, panel }) })),
    // The tools: for a pane bound to one agent, the same agent's terminal, changes, files and file manager (an editor's file tree next to
    // its terminal); for any other, the tool's own chooser.
    ...(tools.length > 0 ? [
      ...(bindOf(p) ? [{ label: t('layout-show-agent-itself'), divider: true, checked: p.panel === 'agent', run: () => dispatch({ type: 'bind', pane: p.id, bind: { agent: bindOf(p) as string }, panel: 'agent' }) }] : []),
      ...tools.map(({ id: panel }, i) => ({ label: panelLabel(panel), divider: i === 0 && !bindOf(p), checked: p.panel === panel,
        run: () => dispatch({ type: 'bind', pane: p.id, panel, ...(bindOf(p) ? { bind: { agent: bindOf(p) as string } } : {}) }) })),
    ] : []),
  ];
  const others = (p: Pane) => all.filter((o) => o.id !== p.id);
  const places: [Place, string][] = [['start', 'layout-place-before'], ['end', 'layout-place-after'], ['top', 'layout-place-above'], ['bottom', 'layout-place-below'], ['center', 'layout-place-tab']];
  const paneItems = (p: Pane, f: Frame): MenuItem[] => {
    const a = agentFor(p);
    return [
    ...(a && !a.closed ? previewItems(a.id, state.previews, actions.previews, actions.showPreview, id => state.machines.find(m => m.id === id)?.name ?? id) : []),
    ...(a ? [aboutItem(() => setDetail({ id: a.id, kind: 'about' }))] : []),
    ...(a && a.terminal !== false && a.machineId && restart?.prompts?.available(a.machineId) ? [{ label: t('shared-prompt'), run: () => setDetail({ id: a.id, kind: 'prompt' }) }] : []),
    ...(a && chatShown(p, a) ? [
      { label: t('chat-find-open'), icon: 'search' as const, run: () => searchAsk.ask('pane:' + p.id) },
      { label: t('agent-head-history'), icon: 'history' as const, run: () => historyAsk.ask('pane:' + p.id) },
    ] : []),
    // t-3977 (the pane strip): repository history, then the layout, then the agent's own items.
    ...(a && !a.closed ? [{ label: t('console-history'), icon: 'history' as const, disabled: !sources.loadHistory || a.git === false, why: t('menu-why-no-history'), run: () => actions.history(a.id) }] : []),
    { label: t('layout-show'), icon: 'layout', divider: !!a && !a.closed, items: showItems(p) },
    { label: t('layout-split-right'), icon: 'splitRight', command: 'layout.split-right', divider: true, disabled: narrow, why: t('menu-why-narrow'), run: () => dispatch({ type: 'split', pane: p.id, direction: 'row' }) },
    { label: t('layout-split-down'), icon: 'splitDown', command: 'layout.split-down', disabled: narrow, why: t('menu-why-narrow'), run: () => dispatch({ type: 'split', pane: p.id, direction: 'column' }) },
    ws.zoom ? { label: t('layout-restore'), icon: 'restore', run: () => dispatch({ type: 'restore' }) } : { label: t('layout-maximize'), icon: 'maximize', command: 'layout.maximize', disabled: single, why: t('menu-why-only-pane'), run: () => dispatch({ type: 'maximize', pane: p.id }) },
    { label: t('layout-move-to'), icon: 'move', disabled: others(p).length === 0, why: t('menu-why-no-other-pane'), items: others(p).map((o) => ({ id: o.id, label: label(o), wrapLabel: true, items: places.map(([place, key]) => ({ label: t(key), run: () => dispatch({ type: 'move', pane: p.id, target: o.id, place }) })) })) },
    { label: t('layout-swap-with'), disabled: others(p).length === 0, why: t('menu-why-no-other-pane'), items: others(p).map((o) => ({ id: o.id, label: label(o), wrapLabel: true, run: () => dispatch({ type: 'swap', a: p.id, b: o.id }) })) },
    ...(f.tabs && f.panes.length > 1 && !narrow ? [{ label: t('layout-move-out'), icon: 'single' as const, command: 'layout.move-out', run: () => dispatch({ type: 'detach', pane: p.id }) }] : []),
    // A plugin's pane offers the way out by the mouse too: the window again with no plugins and the built-in theme (ADR-0114).
    ...(a && showsTerminal(p, a) ? terminalItems() : []),
    ...(a ? [
      ...(lastReply?.offered(a) ? [{ label: t('last-reply-copy'), icon: 'copy' as const, divider: true, run: () => lastReplyAsk.ask(a.id) }] : []),
      { label: t('agent-copy-name'), icon: 'copy' as const, command: 'agent.copy-name', divider: !lastReply?.offered(a), run: () => { void copyOrSay(visibleText(a.name)); } },
      // t-4239: the agent's address (the hub-qualified id other agents and `agora` reach it by) left the pane's head for here.
      ...(a.machineId ? [{ label: t('agent-address-copy'), icon: 'copy' as const, run: () => { void copyOrSay(a.id); } }] : []),
      ...(soundsOn && !a.closed ? [{ label: t('keys-cmd-mute-agent'), icon: 'volume' as const, command: 'agent.mute-sounds', checked: soundPrefs.isMuted(a.id), run: () => soundPrefs.setMuted(a.id, !soundPrefs.isMuted(a.id)) }] : []),
    ] : []),
    ...(panels.get(p.panel)?.plugin ? [{ label: t('safe-mode-open'), icon: 'puzzle' as const, divider: true, run: () => location.assign(safeAddress(location.href)) }] : []),
    { label: t('layout-reopen'), icon: 'history', command: 'layout.reopen', divider: true, disabled: !hasClosed(), why: t('menu-why-nothing-closed'), run: reopen },
    { label: t('layout-close-pane'), icon: 'close', command: 'layout.close-pane', run: () => closePane(p.id, true) },
    // Ending the agent is the one danger here, last (closing the pane keeps it running); its confirm is the pane's (CloseConfirm).
    // t-4126: Restart… (it opens the confirm, then the start window) sits just above it.
    ...(a && closeAgent && restart && restartPlan(a) ? [{ label: t('agent-restart'), icon: 'refresh' as const, divider: true, run: () => closeAsk.ask(a.id, 'pane', true) }] : []),
    ...(a && closeAgent && !a.closed ? [{ label: t('close-agent'), icon: 'close' as const, danger: true, divider: !(restart && restartPlan(a)), run: () => closeAsk.ask(a.id, 'pane') }] : []),
    ];
  };
  // The terminal's own choices, for a pane that shows a live terminal (the agent's, or the terminal view), under a "Terminal" heading.
  const showsTerminal = (p: Pane, a: AgentTileModel) => !a.closed && ((p.panel === 'agent' && a.terminal !== false) || p.panel === 'terminal');
  const terminalItems = (): MenuItem[] => {
    const size = terminalSize();
    const prefs = terminalPrefs();
    const number = (n: number, digits = 0) => new Intl.NumberFormat(document.documentElement.lang || undefined, { minimumFractionDigits: digits }).format(n);
    return [
      { heading: t('focus-terminal'), label: t('terminal-smaller'), divider: true, disabled: size <= MIN_SIZE, run: () => setTerminalSize(size - 1) },
      { label: t('terminal-larger'), disabled: size >= MAX_SIZE, run: () => setTerminalSize(size + 1) },
      { label: t('terminal-colours'), hint: t(`terminal-colours-${prefs.colours}`), items: TERMINAL_COLOURS.map((c) => ({ label: t(`terminal-colours-${c}`), checked: prefs.colours === c, run: () => setTerminalPrefs({ colours: c }) })) },
      { label: t('terminal-line-height'), hint: number(prefs.lineHeight, 1), items: LINE_HEIGHTS.map((h) => ({ label: number(h, 1), checked: prefs.lineHeight === h, run: () => setTerminalPrefs({ lineHeight: h }) })) },
      { label: t('terminal-history'), hint: number(prefs.scrollback), items: SCROLLBACKS.map((n) => ({ label: number(n), checked: prefs.scrollback === n, run: () => setTerminalPrefs({ scrollback: n }) })) },
      { label: t('terminal-readable'), checked: prefs.readable, run: () => setTerminalPrefs({ readable: !prefs.readable }) },
      { label: t('terminal-copy-on-select'), checked: prefs.copyOnSelect, run: () => setTerminalPrefs({ copyOnSelect: !prefs.copyOnSelect }) },
      { label: t('terminal-gpu'), checked: prefs.gpu, run: () => setTerminalPrefs({ gpu: !prefs.gpu }) },
    ];
  };

  // t-3729: a tab's and a pane bar's right-click menu. Closing a pane only closes the view: its agent keeps running, and the menu says so
  // where many close at once. Each item is also in the palette (keys/commands.ts) or the ⋯ menu.
  const closeMany = (p: Pane, which: CloseMany) =>
    dispatch({ type: 'close-many', panes: closeTargets(ws.layout, p.id, which), ...(which === 'others' || which === 'after' ? { keep: p.id } : {}) });
  const reopen = () => { const c = takeClosed((id) => byId.has(id)); if (c) dispatch({ type: 'reopen', pane: c }); };
  const tabItems = (p: Pane, f: Frame): MenuItem[] => {
    const a = agentFor(p);
    const count = (which: CloseMany) => closeTargets(ws.layout, p.id, which).length;
    const keeps = t('layout-close-keeps-running');
    return [
      { label: t(f.tabs ? 'layout-close-tab' : 'layout-close-pane'), icon: 'close', command: 'layout.close-pane', run: () => dispatch({ type: 'close', pane: p.id }) },
      ...(f.tabs ? [
        { label: t('layout-close-others'), icon: 'close' as const, command: 'tabs.close-others', disabled: count('others') === 0, why: t('menu-why-no-other-tab'), run: () => closeMany(p, 'others') },
        { label: t('layout-close-after'), icon: 'close' as const, command: 'tabs.close-after', disabled: count('after') === 0, why: t('menu-why-none-after'), run: () => closeMany(p, 'after') },
        { label: t('layout-close-group'), icon: 'close' as const, command: 'tabs.close-group', hint: keeps, run: () => closeMany(p, 'group') },
      ] : []),
      { label: t('layout-close-all'), icon: 'close', command: 'layout.close-all', hint: keeps, disabled: single && p.panel === 'empty', run: () => closeMany(p, 'all') },
      { label: t('layout-reopen'), icon: 'history', command: 'layout.reopen', disabled: !hasClosed(), why: t('menu-why-nothing-closed'), run: reopen },
      { label: t('layout-split-right'), icon: 'splitRight', command: 'layout.split-right', divider: true, disabled: narrow, why: t('menu-why-narrow'), run: () => dispatch({ type: 'split', pane: p.id, direction: 'row' }) },
      { label: t('layout-split-down'), icon: 'splitDown', command: 'layout.split-down', disabled: narrow, why: t('menu-why-narrow'), run: () => dispatch({ type: 'split', pane: p.id, direction: 'column' }) },
      ...(f.tabs ? [{ label: t('layout-move-out'), icon: 'single' as const, command: 'layout.move-out', disabled: narrow || f.panes.length < 2, why: t(narrow ? 'menu-why-narrow' : 'menu-why-one-tab'), run: () => dispatch({ type: 'detach', pane: p.id }) }] : []),
      ws.zoom ? { label: t('layout-restore'), icon: 'restore', run: () => dispatch({ type: 'restore' }) } : { label: t('layout-maximize'), icon: 'maximize', command: 'layout.maximize', disabled: single, why: t('menu-why-only-pane'), run: () => dispatch({ type: 'maximize', pane: p.id }) },
      ...(a ? [{ label: t('agent-copy-name'), icon: 'copy' as const, command: 'agent.copy-name', divider: true, run: () => { void copyOrSay(visibleText(a.name)); } }] : []),
    ];
  };
  const tabMenu = (p: Pane, f: Frame) => contextMenu(t('layout-tab-menu', { name: label(p) }), () => tabItems(p, f));

  // t-3977 (the pane strip, docs/ux/shell-chrome.md): the views of the agent a pane shows, one segmented control that switches what the
  // pane shows (the agent itself, as its terminal or its conversation, then its files and its changes, where the window has them). Seeing a
  // view beside the pane is Split right or Split down in ⋯.
  const viewsOf = (p: Pane): PaneView[] => {
    const a = agentFor(p);
    if (!a || !bindOf(p) || a.closed) return [];
    const has = (panel: string) => tools.some(({ id }) => id === panel);
    return [
      a.terminal === false ? { panel: 'agent', label: t('chat-log'), icon: 'chat' as const } : { panel: 'agent', label: t('focus-terminal'), icon: 'terminal' as const },
      // ADR-0186: Conversation falls back to retained terminal history.
      ...(a.terminal !== false && panels.get('conversation') ? [{ panel: 'conversation', label: t('chat-log'), icon: 'chat' as const }] : []),
      ...(has('files') ? [{ panel: 'files', label: t('console-files'), icon: 'files' as const }] : []),
      ...(has('changes') ? [{ panel: 'changes', label: t('ide-tab-changes'), icon: 'diff' as const, count: a.filesChanged }] : []),
      // t-15999: the agent's cards from the board, with how many are open.
      ...(panels.get('agent-tasks') ? [{ panel: 'agent-tasks', label: t('agent-tasks'), icon: 'board' as const, ...openTasks(state.boards, a.id, decides) }] : []),
    ];
  };
  // t-4359 (R4-3, the round 3 close audit's gap 3): the head card of a pane that shows an agent, under the strip in each of its views: the
  // views as named buttons, then Restart and Stop, with the same guards and the same confirm as ⋯'s rows (which stay). It is the pane's,
  // not the agent view's, so it stays while the pane shows the agent's files or changes, and Stop asks there too (the confirm is drawn
  // once, by whichever pane asks first). A narrow pane keeps the icons; the words stay their names (app.css `.pane-head`).
  // t-4420 (R5-3, the round 4 close audit's gap 4): the card first names the agent, its avatar, its name, "machine · project" and its
  // state, in every pane that shows one (its views, Restart and Stop only where the pane is bound to it), so the agent view's info row no
  // longer says those.
  // t-4420 slice B (R5-3): a frame that holds one pane showing an agent draws no bar; its card takes the bar's part: the name is where
  // the pane is dragged from and its context menu opens, then ⋯ (and Restore) and Close pane at its end, the machine's colour along its
  // lower edge and the focus or needs-you ring on its top. Tabs keep their strip.
  const hasHead = (p: Pane) => !!agentFor(p) && panels.get(p.panel)?.binds === 'agent';
  const folds = (f: Frame) => !f.tabs && f.panes.length === 1 && hasHead(f.panes[0] as Pane);
  const chatShown = (p: Pane, a: AgentTileModel) => !a.closed && (a.terminal === false ? p.panel === 'agent' || p.panel === 'conversation' : p.panel === 'conversation' && !!actions.transcript?.(a));
  const paneHead = (p: Pane, f?: Frame) => {
    const a = agentFor(p);
    if (!a || !hasHead(p)) return null;
    const folded = !!f && folds(f);
    const bound = bindOf(p);
    const views = bound ? viewsOf(p) : []; // views only with a binding, so `bound` is set wherever a view button is drawn
    const canRestart = !!(bound && closeAgent && restart && restartPlan(a));
    const canStop = !!bound && !!closeAgent && !a.closed;
    // t-10753: an agent whose machine is away says so in its head, while this window is connected.
    const shown = shownState(a, state.link === 'live' ? state.machines.find((m) => m.id === a.machineId) : undefined);
    const failed = endedWithError(a);
    const byProject = headShows === 'project';
    const project = visibleText(folderNameOf(a) || a.name);
    const colour = byProject ? projectColour(a.projectId) : undefined;
    const stateWord = shown.short ?? t(failed ? 'fleet-failed' : `state-${shown.state}`);
    // The machine's frame colour is a small mark before its name (t-15766); where the card is too small to say the name, after the avatar.
    const frame = machineIds.length > 1 && a.machineId ? frameColours.get(a.machineId) : undefined;
    const machineMark = (side?: boolean) => frame && <span className={`pane-head__machine-mark${side ? ' pane-head__machine-mark--side' : ''}`} data-machine-colour={frame}
      title={t('pane-machine-colour', { machine: a.machine })} style={{ background: machineColourVar(frame) }} />;
    const headTitle = [project, visibleText(a.name), visibleText(a.machine), shown.word ?? stateWord].filter(Boolean).join(' · ');
    const agentName = <><bdi className="truncate" data-pane-who-name="" title={headTitle}>{visibleText(a.name)}</bdi><AgentNumber label={numbers.get(a.id)} fit /><RoleBadge {...roles.get(a.id)} compact={folded} />{folded && <FinishedMark agentId={a.id} compact />}</>;
    return (
      <div className={`pane-head${folded ? ` pane-head--bar ${barRing(p)}` : ''}`} data-pane-head="" data-view={p.panel} data-bar-folded={folded ? '' : undefined}
        data-project-tint={colour} style={colour && ({ '--project': swatchColour(colour), '--project-strength': isCustom(colour) ? customVar(colour, 'pane') : `var(--project-${colour}-tint, var(--tint))` } as CSSProperties)}>
        {/* A click anywhere on the name turns every pane's card between the agent first and its project first, in the same room. The name
            takes no focus, as before (its menu and its drag give it to the pane); for the keyboard the agent's mark is the button. A
            pointer's click leaves the focus on the pane, so what is typed next never presses it. */}
        <span className={`pane-head__who${folded ? ' cursor-grab select-none' : ' cursor-pointer'}`} data-pane-who="" data-head-view={headShows} title={byProject ? headTitle : folded ? label(p) : t('pane-head-turn')}
          onClick={(e) => { setHeadView(byProject ? 'agent' : 'project'); if (e.detail > 0) e.currentTarget.closest<HTMLElement>('[data-pane]')?.focus({ preventScroll: true }); }}
          {...(folded && f ? { 'data-pane-label': '', ...mergeHandlers(tabMenu(p, f), dragProps(p)) } : {})}>
          <button type="button" className="pane-head__turn" data-head-turn="" aria-pressed={byProject} aria-label={t('pane-head-turn')} onMouseDown={(e) => e.preventDefault()}>
            <StateAvatar agent={a} size={byProject ? 'm' : 's'} />
          </button>
          <span className="sr-only">{stateWord}</span>
          {machineMark(true)}
          {byProject ? <>
            <span className="pane-head__names">
              <span className="pane-head__project"><ProjectFolder colour={colour} className="size-5" /><bdi className="truncate" data-pane-who-folder="">{project}</bdi></span>
              <span className="pane-head__where" data-pane-who-where=""><span className="pane-head__agent">{agentName}</span>
                {a.machine && <span className="pane-head__machine" data-pane-who-machine="">{machineMark()}{visibleText(a.machine)}</span>}
                <span className="pane-head__word-state" data-pane-who-state="" aria-hidden>{stateWord}</span></span>
            </span>
            {folded && <span className="pane-head__mark" aria-hidden><StatusMark state={shown.state} label={shown.word} failed={failed} /></span>}
          </> : <>
            <span className="pane-head__names">
              <span className="pane-head__name">{agentName}</span>
              <span className="pane-head__where" data-pane-who-where="">{a.machine && <span className="pane-head__machine" data-pane-who-machine="">{machineMark()}{visibleText(a.machine)}</span>}<span className="pane-head__folder" data-pane-who-folder="">{visibleText(a.project || a.workspace)}</span></span>
            </span>
            <span className="pane-head__state" data-pane-who-state="" aria-hidden><StatusPill state={shown.state} label={shown.short} failed={endedWithError(a)} /></span>
            {folded && <span className="pane-head__mark" aria-hidden><StatusMark state={shown.state} label={shown.word} failed={endedWithError(a)} /></span>}
          </>}
        </span>
        <span className="flex-1" />
        {views.length > 1 && <PaneViews views={views} panel={p.panel} onPick={(panel) => dispatch({ type: 'bind', pane: p.id, panel, bind: { agent: bound as string } })} />}
        {!a.closed && <PreviewNotice compact agentId={a.id} state={state.previews} actions={actions.previews} onPreview={actions.showPreview}
          machineName={node => state.machines.find(m => m.id === node)?.name ?? node} />}
        {['agent', 'terminal', 'conversation'].includes(p.panel) && <AgentQuotaButton agent={a} timeline={{ fleet: state.fleet, known: state.machines }} stale={state.link !== 'live' || state.machines.some(m => m.id === a.machineId && !m.online)} cpuCount={state.machines.find(m => m.id === a.machineId)?.machine?.cpuCount ?? 0} className="pane-head__btn pane-head__limits" />}
        <ChatSlot />
        {canRestart && <button type="button" className="pane-head__btn" data-pane-restart="" title={t('agent-restart')} onClick={(event) => { event.currentTarget.focus(); closeAsk.ask(a.id, 'pane', true); }}>
          <Icon name="refresh" className="size-3.5 flex-none" /><span className="pane-head__word">{t('pane-restart')}</span></button>}
        {canStop && <button type="button" className="pane-head__btn pane-head__btn--stop" data-pane-stop="" title={t('close-agent')} onClick={(event) => { event.currentTarget.focus(); closeAsk.ask(a.id, 'pane'); }}>
          <Icon name="single" className="size-3.5 flex-none" /><span className="pane-head__word">{t('pane-stop')}</span></button>}
        {folded && p.id === ws.focus && mark}
        {folded && f && followOf(p) && <span className="ide-chip flex-none">{t(`layout-follows-${followOf(p)}`)}</span>}
        {folded && f && <span className="pane-head__tools" data-pane-tools="">{barTools(p, f)}
          {!lone && <button type="button" className="ide-iconbtn" onClick={(e) => closePane(p.id, e.detail === 0)} aria-label={t('layout-close-pane')} title={t('layout-close-pane')}><Icon name="close" /></button>}</span>}
        {closeAgent && <CloseAgentContext.Provider value={closeAgent}><CloseConfirm agent={a} where="pane" /></CloseAgentContext.Provider>}
      </div>
    );
  };
  // A frame's top rule: the accent while it holds the focus (with more than one frame), the needs colour while its agent needs you.
  const barRing = (front: Pane, f?: Frame) => {
    const focused = f ? f.panes.some((p) => p.id === ws.focus) : front.id === ws.focus;
    return tiled && focused ? 'shadow-[inset_0_2px_0_var(--accent)]' : agentFor(front)?.state === 'needs-you' ? 'shadow-[inset_0_2px_0_var(--state-needs-you)]' : '';
  };
  // The pane's tools in the strip: ⋯ with the rest (split, maximize and the others), and a maximized pane's way back. Its views, Restart
  // and Stop are the head card's (t-4359).
  const barTools = (p: Pane, f: Frame) => {
    return (
      <div className="flex flex-none items-center gap-0.5 px-1" data-pane-menu="">
        {ws.zoom && <button type="button" className="ide-iconbtn" aria-pressed onClick={() => dispatch({ type: 'restore' })} aria-label={t('layout-restore')} title={t('layout-restore')}><Icon name="restore" /></button>}
        <Menu label={t('layout-pane-menu', { name: label(p) })} items={() => paneItems(p, f)}><Icon name="more" /></Menu>
      </div>
    );
  };

  // Resolve the same frame, pane and placement for both preview and release, even if a fast move outruns the preview.
  const targetAt = (dragged: string, x: number, y: number) => {
    const el = host.current;
    if (!el) return undefined;
    const rtl = getComputedStyle(el).direction === 'rtl';
    const hit = frameAt(el.getBoundingClientRect(), frames, x, y, rtl);
    if (!hit) return undefined;
    const f = hit.frame;
    const bar = f.tabs ? el.querySelector(`[data-bar-frame="${CSS.escape(f.key)}"]`) : undefined;
    const strip = bar?.getBoundingClientRect();
    const place = placeIn({ ...hit, tabs: f.tabs, strip: strip?.height ?? 0, stripAtEnd: document.documentElement.dataset.tabBar === 'bottom', rtl }, x, y);
    // Dropping directly on a tab puts the dragged pane in that tab's place.
    const tab = bar && strip && y >= strip.top && y < strip.bottom
      ? document.elementsFromPoint(x, y).find((el) => el.matches('[role="tab"][id^="tab-"]') && bar.contains(el))
      : undefined;
    const target = dropTarget(f.panes, f.active, dragged, place, tab?.id.slice(4));
    if (target !== undefined) return { frame: f.key, target, place };
  };

  // t-3078: a tab or a pane's name moves its pane by the pointer (press, move past a few pixels, release over a frame), not by HTML5
  // drag and drop, which the desktop app's native drop handler stops on Windows. A mouse or a pen only; a finger scrolls the tabs.
  const dragProps = (p: Pane) => (narrow || ws.zoom ? {} : {
    onPointerDown: (e: ReactPointerEvent<HTMLElement>) => {
      afterDrag.current = false;
      if (e.button !== 0 || !movesPanes(e.pointerType)) return;
      // A press on a control inside the tab or the name (a tab's ×, a mark that opens something) is that control's: held here, its
      // release and click would go to this element instead, and a tab's × would close nothing. The head card's mark is part of its grip:
      // the card itself answers its click.
      const control = (e.target as Element).closest('button, a[href], input, select, textarea, [role=button], [role=menuitem]');
      if (control && control !== e.currentTarget && e.currentTarget.contains(control) && !control.matches('[data-head-turn]')) return;
      // Text selected on the page would start the browser's own drag of it, which cancels the pointer (pointercancel) at the first move.
      window.getSelection()?.removeAllRanges();
      // Escape puts a dragged pane back where it was: heard from the press on, not from the drag's next drawing, which a quick key can
      // come before.
      const key = (k: KeyboardEvent) => { if (k.key === 'Escape' && press.current?.moved) { k.preventDefault(); k.stopPropagation(); endDrag(); } };
      window.addEventListener('keydown', key, true);
      press.current?.unhook();
      press.current = { pane: p.id, x: e.clientX, y: e.clientY, pointer: e.pointerId, el: e.currentTarget, moved: false, unhook: () => window.removeEventListener('keydown', key, true) };
      // Held by this element until release, so the move is followed over terminals and frames too.
      e.currentTarget.setPointerCapture(e.pointerId);
    },
    onPointerMove: (e: ReactPointerEvent<HTMLElement>) => {
      const pr = press.current;
      if (!pr || pr.pointer !== e.pointerId) return;
      if (!pr.moved) {
        if (!pastThreshold(pr, { x: e.clientX, y: e.clientY })) return;
        pr.moved = true;
        setDragging(true);
      }
      const hit = targetAt(pr.pane, e.clientX, e.clientY);
      setDrop((cur) => cur?.frame === hit?.frame && cur?.place === hit?.place && cur?.target === hit?.target ? cur : hit);
    },
    onPointerUp: (e: ReactPointerEvent<HTMLElement>) => {
      const pr = press.current;
      if (!pr || pr.pointer !== e.pointerId) return;
      if (pr.moved) {
        afterDrag.current = true;
        const hit = targetAt(pr.pane, e.clientX, e.clientY);
        if (hit) dispatch({ type: 'move', pane: pr.pane, target: hit.target, place: hit.place });
      }
      endDrag();
    },
    onPointerCancel: endDrag,
    // Never the browser's own drag (of the name's text or icon): it would cancel the pointer, and the desktop app's native drop handler
    // takes it on Windows.
    onDragStart: (e: ReactMouseEvent) => e.preventDefault(),
    onLostPointerCapture: () => { if (press.current) endDrag(); },
    onClickCapture: (e: ReactMouseEvent) => { if (afterDrag.current) { afterDrag.current = false; e.preventDefault(); e.stopPropagation(); } },
  });

  // The tab list of a group: arrows (mirrored right to left) and Home/End move, Delete or Backspace closes the focused tab; only the
  // tab in front is a stop for Tab, so the row is one stop on the way to the pane.
  const tabKey = (e: ReactKeyboardEvent<HTMLElement>, f: Frame, i: number) => {
    const ids = f.panes.map((x) => x.id);
    const rtl = getComputedStyle(e.currentTarget).direction === 'rtl';
    const stepBy = { ArrowRight: rtl ? -1 : 1, ArrowLeft: rtl ? 1 : -1 }[e.key];
    let to: number | undefined;
    if (e.key === 'Enter' || e.key === ' ') to = i;
    else if (stepBy !== undefined) to = (i + stepBy + ids.length) % ids.length;
    else if (e.key === 'Home') to = 0;
    else if (e.key === 'End') to = ids.length - 1;
    else if (e.key === 'Delete' || e.key === 'Backspace') {
      e.preventDefault();
      const next = ids[i + 1] ?? ids[i - 1];
      dispatch({ type: 'close', pane: ids[i] as string });
      if (next) {
        dispatch({ type: 'activate', pane: next });
        requestAnimationFrame(() => (ids.length > 2 ? document.getElementById(`tab-${next}`) : document.getElementById(`pane-${next}`))?.focus());
      }
      return;
    } else return;
    e.preventDefault();
    const id = ids[to] as string;
    dispatch({ type: 'activate', pane: id });
    document.getElementById(`tab-${id}`)?.focus();
  };

  const bar = (f: Frame) => {
    if (folds(f)) return null; // t-4420: its card is its bar
    const front = f.panes[f.active] as Pane;
    const focused = f.panes.some((p) => p.id === ws.focus);
    const ring = barRing(front, f);
    const a = agentFor(front);
    return (
      <div key={`bar:${f.key}`} data-bar-frame={f.key} style={barBox(f.rect)} className={`pane-bar flex items-stretch border-b border-panebar-line bg-panebar text-panebar-ink ${ring}`}
        onPointerDownCapture={() => dispatch({ type: 'focus', pane: front.id })}>
        {machineIds.length > 1 && a?.machineId && frameColours.get(a.machineId) && !hasHead(front) &&
          <span className="pane-bar__machine" data-machine-colour={frameColours.get(a.machineId)} title={t('pane-machine-colour', { machine: a.machine })}
            style={{ background: machineColourVar(frameColours.get(a.machineId) as MachineColour) }} />}
        {f.tabs ? (
          <TabStrip tabs={f.panes.map((p, i) => { const pa = agentFor(p); const n = pa ? numbers.get(pa.id) : undefined; return { id: p.id, label: n ? `${label(p)} ${n.text}` : label(p), active: i === f.active, state: pa ? shownState(pa).state : undefined, word: pa ? shownState(pa).word : undefined, failed: pa ? endedWithError(pa) : undefined }; })} onPick={(id) => dispatch({ type: 'activate', pane: id })}
            trailing={focused ? <>
              {mark}
              {plusItems && <Menu label={t('ide-new-tab')} items={plusItems} className="ide-iconbtn m-1 flex-none self-center"><Icon name="plus" /></Menu>}
            </> : undefined}>
            {f.panes.map((p, i) => {
              const pa = agentFor(p);
              return (
                <div key={p.id} id={`tab-${p.id}`} role="tab" aria-selected={i === f.active} aria-controls={`pane-${p.id}`} aria-keyshortcuts="Delete" tabIndex={i === f.active ? 0 : -1}
                  className={`ide-tab pane-tab group cursor-pointer select-none ${drop?.place === 'center' && drop.target === p.id ? 'ring-2 ring-inset ring-accent' : ''}`} title={label(p)}
                  onClick={() => dispatch({ type: 'activate', pane: p.id })} {...mergeHandlers(tabMenu(p, f), { onKeyDown: (e: ReactKeyboardEvent<HTMLElement>) => tabKey(e, f, i) }, dragProps(p))}>
                  {pa ? <StateAvatar agent={pa} say /> : <Icon name="layout" className="size-3.5 text-muted" />}
                  <PaneName text={label(p)} keep />
                  {pa && <AgentNumber label={numbers.get(pa.id)} fit />}
                  {pa && <RoleBadge {...roles.get(pa.id)} compact />}
                  {panels.get(p.panel)?.plugin && <PluginMark dev={!!panels.get(p.panel)?.plugin?.dev} />}
                  {pa && <NoAskBadge agent={pa} nested bare />}
                  {pa && <FinishedMark agentId={pa.id} compact />}
                  <button type="button" tabIndex={-1} aria-hidden className="pane-tab__close ide-iconbtn size-6" onClick={(e) => { e.stopPropagation(); dispatch({ type: 'close', pane: p.id }); }} title={t('ide-close-tab', { name: label(p) })}><Icon name="close" className="size-3" /></button>
                </div>
              );
            })}
          </TabStrip>
        ) : (
          <div className="@container flex min-w-0 flex-1 cursor-grab select-none items-center gap-2 px-3 text-[0.8125rem]" title={t('layout-drag')} data-pane-label="" {...mergeHandlers(tabMenu(front, f), dragProps(front))}>
            {a ? <span className="flex flex-none" title={label(front)}><StateAvatar agent={a} say /></span> : <Icon name="layout" className="size-3.5 flex-none text-muted" />}
            <PaneName text={label(front)} className="font-medium" />
            {a && <AgentNumber label={numbers.get(a.id)} />}
            {/* t-5806: its team role; one letter on a narrow pane bar. */}
            {a && <RoleBadge {...roles.get(a.id)} />}
            {a && <NoAskBadge agent={a} bare />}
            {a && <FinishedMark agentId={a.id} compact />}
            {a && <QuietNote agent={a} className="flex-none text-xs text-muted" />}
            {a && <span className="hidden flex-none text-xs text-muted @lg:inline">{visibleText(a.machine)}</span>}
            {followOf(front) && <span className="ide-chip flex-none">{t(`layout-follows-${followOf(front)}`)}</span>}
          </div>
        )}
        {!f.tabs && focused && mark}
        {f.tabs && followOf(front) && <span className="ide-chip mx-1 flex-none self-center">{t(`layout-follows-${followOf(front)}`)}</span>}
        {(() => {
          const tools = <>
            {barTools(front, f)}
            {!f.tabs && !lone && <button type="button" className="ide-iconbtn me-1 self-center" onClick={(e) => closePane(front.id, e.detail === 0)} aria-label={t('layout-close-pane')} title={t('layout-close-pane')}><Icon name="close" /></button>}
          </>;
          // A plugin's pane: the marker keeps its whole width in any pane; the name gives way first, then the pane's own buttons, which are
          // cut at the end rather than drawn over it (they are all in the ⋯ menu, and the pane can be widened).
          const plugin = !f.tabs ? panels.get(front.panel)?.plugin : undefined;
          return plugin ? <>
            <span className="flex flex-none items-center pe-1"><PluginMark dev={plugin.dev} /></span>
            <div className="flex min-w-0 items-stretch overflow-hidden" data-pane-tools="">{tools}</div>
          </> : tools;
        })()}
      </div>
    );
  };

  // A plugin's actions (ADR-0114 Amendment B, B4): planned against the layout as it is when the frame asks (plugins/actions.ts), then
  // dispatched, and the pane they showed takes the keyboard: the pane itself, never a terminal, a message box or a field inside it, so
  // keys the person was still typing into the plugin go nowhere that types. The layout change restarts every request card's dwell
  // (Console's `Arrangement`, T44).
  const latest = useRef({ ws, narrow, byId, canSend: !!actions.sendPrompt });
  latest.current = { ws, narrow, byId, canSend: !!actions.sendPrompt };
  const pendingFocus = useRef<string | undefined>(undefined);
  const focusPending = () => {
    const id = pendingFocus.current;
    const el = id ? document.getElementById(`pane-${id}`) : null;
    if (!el) return;
    pendingFocus.current = undefined;
    // Focusable only for this: a click in the pane keeps going to what it lands on.
    if (!el.hasAttribute('tabindex')) { el.tabIndex = -1; el.addEventListener('blur', () => el.removeAttribute('tabindex'), { once: true }); }
    el.focus({ preventScroll: true });
  };
  useEffect(focusPending);
  const take = (plan: Plan): 'no-room' | 'unavailable' | undefined => {
    if (!plan.ok) return plan.error;
    // A pane that follows the selection shows the agent once the window selects it.
    if (plan.select) actions.openFromHome(plan.select);
    for (const a of plan.actions) dispatch(a);
    pendingFocus.current = plan.pane;
    setTimeout(focusPending, 0);
    return undefined;
  };
  const pluginHostOf = (p: Pane): PluginHost => Object.freeze({
    open: (panel: string, bind: Pane['bind']) => take(planOpen(latest.current.ws, latest.current.narrow, p.id, panel, bind)),
    focus: (agent: string) => take(planFocus(latest.current.ws, latest.current.narrow, p.id, agent)),
    // B5: a structured agent with a box this window may type in (not a terminal, not ended, not a viewer's window), an empty box, then
    // the agent's pane forward and the text waiting for its box (which shows it, marked, and never sends it by itself).
    prepare: (agent: string, text: string, plugin: { name: string; dev: boolean }) => {
      const a = latest.current.byId.get(agent);
      if (!a || a.terminal !== false || a.closed || !latest.current.canSend) return 'unavailable';
      if (drafts.holdsText(agent)) return 'busy';
      const out = take(planFocus(latest.current.ws, latest.current.narrow, p.id, agent));
      if (out) return out;
      drafts.put(agent, text, plugin);
      return undefined;
    },
  });

  const openPluginLink = (from: string, agent: string): OpenTerminalPluginLink => (link) => {
    const blocked = noticeAvailability(document);
    if (blocked) return blocked;
    if (!linkGranted(pluginStore.state(), link)) return 'unavailable';
    const manifest = link.plugin.manifest;
    if (!manifest.links?.some(({ id, panel }) => id === link.patternId && panel === link.panel)) return 'unavailable';
    const decl = manifest.panels.find((panel) => panel.id === link.panel);
    const id = pluginPanelId(manifest.id, link.panel);
    if (!decl || !panels.get(id)?.plugin) return 'unavailable';
    const plan = planOpen(latest.current.ws, latest.current.narrow, from, id, decl.kind === 'tool' ? { agent } : undefined);
    if (!plan.ok) return plan.error;
    const refusal = take(plan);
    if (refusal) return refusal;
    pluginLinkDelivery.offer({ plugin: link.plugin, pane: plan.pane, panel: decl.id }, { text: link.text, pattern_id: link.patternId });
    return undefined;
  };

  // What a pane's panel is given: its pane, its binding (for a panel bound to an agent), the window's read-only state and its actions,
  // with `rebind` for this pane, and a terminal only for a panel that streams. Frozen at the top level; `readonly` types keep built-ins from changing what is inside.
  const contextOf = (p: Pane, def: PanelDef, a: AgentTileModel | undefined): PanelContext => {
    const bound = def.binds === 'agent';
    const agent = bound ? a : undefined;
    const rebind = (id: string) => dispatch({ type: 'bind', pane: p.id, bind: { agent: id }, panel: p.panel });
    return Object.freeze({
      pane: p.id, panel: p.panel, bind: bound ? p.bind : undefined, agent, state, sources,
      actions: Object.freeze({ ...actions, rebind }),
      terminal: def.streams && agent ? () => terminalFor(agent.id) : undefined,
      ...(def.plugin ? { pluginHost: pluginHostOf(p) } : {}),
    });
  };

  // What a pane shows: its panel from the registry, under the bar this window draws. Hidden panes (background tabs, panes behind a
  // maximized one) draw nothing, so they hold no stream. The window resolves a panel's binding: with no agent to show it says why,
  // and an agent's view bound to nothing shows the chooser (a tool draws its own).
  const content = (p: Pane): ReactNode => {
    const followed = followOf(p);
    const a = agentFor(p);
    const def = panels.get(p.panel);
    const unknown = <Note>{missingNote(p.panel)}</Note>;
    if (!def) return unknown;
    if (def.kind === 'chooser') return lone ? welcome : picker(p);
    if (def.binds === 'agent' && !a) {
      if (followed === 'attention') return <Note>{t('attention-empty')}</Note>;
      if (followed === 'selection') return <Note>{t('layout-nothing-selected')}</Note>;
      if (bindOf(p)) return <Note>{t('layout-gone')}</Note>;
      if (def.kind !== 'tool') return picker(p);
    }
    const body = def.render(contextOf(p, def, a)) ?? unknown;
    return def.streams && a && !narrow
      ? <TerminalPluginLinkContext.Provider value={openPluginLink(p.id, a.id)}>{body}</TerminalPluginLinkContext.Provider>
      : body;
  };

  const picker = (pane: Pane) => {
    const running = fleet.filter((a) => !a.closed).slice(0, 8);
    const pick = (b: Action) => dispatch(b);
    return (
      <div className="grid min-h-0 flex-1 place-items-center overflow-y-auto p-4">
        <div className="grid w-full max-w-xs gap-3">
          <h2 className="m-0">{t('layout-empty-title')}</h2>
          {running.length > 0 && <ul className="m-0 grid list-none gap-0.5 p-0">
            {running.map((a) => <li key={a.id}><button type="button" className="ide-row py-1.5" onClick={() => pick({ type: 'bind', pane: pane.id, bind: { agent: a.id }, panel: 'agent' })}><StateMark state={shownState(a).state} /><span className="min-w-0 flex-1 truncate">{visibleText(a.name)}</span><span className="truncate text-xs text-muted">{visibleText(a.machine)}</span></button></li>)}
          </ul>}
          <div className="flex flex-wrap gap-1.5">
            <button type="button" className="ide-chip hover:text-ink" onClick={() => pick({ type: 'bind', pane: pane.id, bind: { follow: 'attention' }, panel: 'agent' })}>{t('layout-follow-attention')}</button>
            <button type="button" className="ide-chip hover:text-ink" onClick={() => pick({ type: 'bind', pane: pane.id, bind: { follow: 'selection' }, panel: 'agent' })}>{t('layout-follow-selection')}</button>
            {[...tools, ...globals].map(({ id: panel }) => <button key={panel} type="button" className="ide-chip hover:text-ink" onClick={() => pick({ type: 'bind', pane: pane.id, panel })}>{panelLabel(panel)}</button>)}
          </div>
        </div>
      </div>
    );
  };

  // Pane bodies, flat and in a fixed order (by id), so rearranging the tree moves boxes and never re-creates what is inside.
  const frameOf = new Map<string, Frame>();
  for (const f of frames) for (const p of f.panes) frameOf.set(p.id, f);
  const bodies = [...all].sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0)).map((p) => {
    const f = frameOf.get(p.id);
    if (!f || !visible.has(p.id)) return null;
    const a = agentFor(p);
    const name = label(p);
    return (
      <div key={p.id} id={`pane-${p.id}`} tabIndex={-1} style={folds(f) ? box(f.rect) : bodyBox(f.rect)} className="pane-body flex min-h-0 min-w-0 flex-col bg-surface-0 outline-none"
        {...(f.tabs ? { role: 'tabpanel', 'aria-labelledby': `tab-${p.id}` } : { role: 'region', 'aria-label': t('layout-pane', { name }) })}
        data-pane={p.id} data-agent={a?.id} onPointerDownCapture={() => dispatch({ type: 'focus', pane: p.id })} onFocusCapture={() => dispatch({ type: 'focus', pane: p.id })}>
        <HeadFrame scope={'pane:' + p.id}>
          {paneHead(p, f)}
          {a && hasHead(p) && <AgentMenuArea agent={a} where="pane" className="agent-notices">
            <HeaderWarnings restart={state.approvals.some(x => x.agentId === a.id) ? actions.answers?.restart : undefined} agent={a} now={state.now} onMail={actions.showMessages ? () => actions.showMessages?.(a.id) : undefined} />
          </AgentMenuArea>}
          {content(p)}
        </HeadFrame>
        {/* t-4403 (the maintainer): who may type into the agent stays in sight, never in ⋯, but at the pane's bottom, under the terminal
            where the person types, and only a grant for this agent; one for its whole project or machine is the status bar's, once. */}
        {(() => { const c = a ? typingGrantChipFor(a) : undefined; return c ? <div className="pane-typing" data-pane-typing=""><TypingGrantChip {...c} agentOnly /></div> : null; })()}
      </div>
    );
  });

  const dropFrame = drop && frames.find((f) => f.key === drop.frame);

  // Nothing open at all: the welcome, without a pane bar.
  if (lone) return <div className="flex min-h-0 flex-1 flex-col" data-layout-root>{welcome}</div>;

  return (
    <div ref={host} className={`relative min-h-0 flex-1 overflow-hidden${dragging ? ' cursor-grabbing [&_*]:cursor-grabbing!' : ''}`} data-layout-root data-tiled>
      {detail && byId.has(detail.id) && (detail.kind === 'about'
        ? <AboutAgent agent={byId.get(detail.id)!} close={() => setDetail(undefined)} />
        : <PromptInfo agent={byId.get(detail.id)!} requested onDismiss={() => setDetail(undefined)} />)}
      {frames.map(bar)}
      {bodies}
      {dividers.map((d) => <DividerLine key={`div:${d.path.join('.')}:${d.index}`} d={d} host={host} dispatch={dispatch} />)}
      {drop && dropFrame && <div style={box(dropFrame.rect)} className="z-20" data-drop={drop.target}>
        <div aria-hidden className="pointer-events-none absolute rounded-xs border-2 border-accent bg-accent/15" style={DROP_ZONE[drop.place]} />
      </div>}
    </div>
  );
}

// The line between two panes: drag it, or focus it and use the arrows (Shift for bigger steps, Home/End for the limits).
function DividerLine({ d, host, dispatch }: { d: Divider; host: { current: HTMLDivElement | null }; dispatch: (a: Action) => void }) {
  const dragging = useRef(false);
  // The share this drag last asked for (geometry.ts `dragStep`): moves can come faster than the window draws.
  const asked = useRef(d.ratio);
  const row = d.direction === 'row';
  const at = d.start + d.ratio; // the line's place inside the split
  const min = Math.min(MIN_RATIO, (d.ratio + d.next) / 2);
  const pos = row ? { x: d.split.x + at * d.split.w, y: d.split.y } : { x: d.split.x, y: d.split.y + at * d.split.h };
  const style: CSSProperties = row
    ? { position: 'absolute', insetInlineStart: `calc(${pct(pos.x)} - 4px)`, top: pct(d.split.y), height: pct(d.split.h), width: 8 }
    : { position: 'absolute', top: `calc(${pct(pos.y)} - 4px)`, insetInlineStart: pct(d.split.x), width: pct(d.split.w), height: 8 };
  const resize = (delta: number) => dispatch({ type: 'resize', path: d.path, index: d.index, delta });
  const fromPointer = (clientX: number, clientY: number) => {
    const r = host.current?.getBoundingClientRect();
    if (!r) return;
    const rtl = !!host.current && getComputedStyle(host.current).direction === 'rtl';
    const fx = (clientX - r.left) / Math.max(1, r.width);
    const x = rtl ? 1 - fx : fx;
    const y = (clientY - r.top) / Math.max(1, r.height);
    const along = row ? (x - d.split.x) / Math.max(1e-6, d.split.w) : (y - d.split.y) / Math.max(1e-6, d.split.h);
    const step = dragStep(d, asked.current, along);
    asked.current = step.asked;
    if (step.delta) resize(step.delta);
  };
  return (
    <div role="separator" tabIndex={0} aria-orientation={row ? 'vertical' : 'horizontal'} aria-label={t('layout-divider')}
      aria-valuenow={Math.round(at * 100)} aria-valuemin={Math.round((d.start + min) * 100)} aria-valuemax={Math.round((d.start + d.ratio + d.next - min) * 100)}
      style={style} className={`group z-10 touch-none outline-none ${row ? 'cursor-col-resize' : 'cursor-row-resize'}`}
      onPointerDown={(e) => { e.preventDefault(); e.currentTarget.setPointerCapture(e.pointerId); dragging.current = true; asked.current = d.ratio; }}
      onPointerMove={(e) => { if (dragging.current) fromPointer(e.clientX, e.clientY); }}
      onPointerUp={() => { dragging.current = false; }} onPointerCancel={() => { dragging.current = false; }} onLostPointerCapture={() => { dragging.current = false; }}
      onKeyDown={(e) => {
        const step = e.shiftKey ? 0.1 : 0.02;
        const rtl = getComputedStyle(e.currentTarget).direction === 'rtl';
        const grow = row ? { ArrowRight: rtl ? -1 : 1, ArrowLeft: rtl ? 1 : -1 }[e.key] : { ArrowDown: 1, ArrowUp: -1 }[e.key];
        if (grow !== undefined) { e.preventDefault(); resize(grow * step); }
        else if (e.key === 'Home') { e.preventDefault(); resize(min - d.ratio); }
        else if (e.key === 'End') { e.preventDefault(); resize(d.ratio + d.next - min - d.ratio); }
      }}>
      <span aria-hidden className={`absolute bg-transparent group-hover:bg-accent/40 group-focus-visible:bg-accent group-active:bg-accent/60 ${row ? 'inset-y-0 start-[3px] w-0.5' : 'inset-x-0 top-[3px] h-0.5'}`} />
    </div>
  );
}

// A pane's or tab's name gives way from the front, never its last part ("clau… · teal", "Changes · cl… · amber"): the avatar already
// shows the kind's letter, and the colour word is what tells two agents of one kind apart. The front shows a few letters or leaves whole
// with its " · " (t-3963: "f.. · mint 1" said nothing), app.css `.pane-name`. A name without " · " ends in an ellipsis as usual.
// `keep` (t-4239, a pane's tab): the name never shrinks below its last part (the colour word, its length in ch), so a tab never shows a one-letter stub
// ("s." for "codex · slate"); the front still wraps away first (app.css), and the agent's number gives way (AgentNumber `fit`). Its high
// flex-shrink makes the name give up its room first; the number (factor 1) takes the rest, so a tab never holds empty room beside a cut number.
// t-4097's follow-up (the old frame's narrow pane bar): the floor is also never under 3rem, the 48 px a name needs to be read (a short
// colour word, "teal", kept about 33 px), unless the whole name is shorter; below the strip's own threshold the name is hidden whole.
export function keptNameWidth(text: string): string {
  const cut = text.lastIndexOf(' · ');
  const last = [...text.slice(cut + 3)].length + 0.5;
  return `min(${[...text].length + 0.5}ch, max(${last}ch, 3rem))`;
}
function PaneName({ text, className = '', keep = false }: { text: string; className?: string; keep?: boolean }) {
  const cut = text.lastIndexOf(' · ');
  if (cut <= 0) return <span className={`min-w-0 truncate ${className}`} data-pane-name>{text}</span>;
  return (
    <span className={`pane-name truncate min-w-0 ${className}`} style={keep ? { minWidth: keptNameWidth(text), flexShrink: 20 } : undefined} data-pane-name>
      <span className="pane-name__front"><span className="min-w-0 truncate">{text.slice(0, cut)}</span><span className="flex-none whitespace-pre"> · </span></span>
      <span className="pane-name__last">{text.slice(cut + 3)}</span>
    </span>
  );
}

/** The views of the agent a pane shows (t-3977, t-4359): one segmented control in the pane's head card whose chosen mark slides from
 *  the view left to the one picked (ADR-0024 Amendment B S5, as the rail's and the right sidebar's do). Its own component, as the slide
 *  holds a ref; the head is drawn once per pane and stays while its views change, so the mark has a place to come from. */
interface PaneView { panel: string; label: string; icon: IconName; count?: number; needs?: boolean }
function PaneViews({ views, panel, onPick }: { views: PaneView[]; panel: string; onPick: (panel: string) => void }) {
  const box = useRef<HTMLSpanElement>(null);
  useSelectionSlide(box, ".pane-head__btn[aria-pressed='true']", panel, 'pane-views__ghost');
  return (
    <span ref={box} role="group" aria-label={t('pane-views')} className="pane-views" data-pane-views="">
      {views.map((v) => <button key={v.panel} type="button" className="pane-head__btn" data-pane-view={v.panel} aria-pressed={panel === v.panel} title={v.count ? v.panel === 'changes' ? v.label + ' · ' + t('changes-files', { count: v.count }) : t('agent-tasks-open', { count: v.count }) : v.label}
        onClick={() => onPick(v.panel)}><Icon name={v.icon} className="size-3.5 flex-none" /><span className="pane-head__word">{v.label}</span>
        {!!v.count && <><span aria-hidden className={`pane-head__count${v.needs ? ' pane-head__count--needs' : ''}`} data-pane-view-count="">{v.count}</span><span className="sr-only">{t(v.panel === 'changes' ? 'changes-files' : 'agent-tasks-open-count', { count: v.count })}</span></>}</button>)}
    </span>
  );
}
