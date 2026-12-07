// The built-in panels (ADR-0068 rung 3): the registry's facts (panels.ts) with each panel's drawing. A drawing sees only the context
// the window gives its pane and acts only through that context's actions; the window draws the pane bar around it.
import { Fragment, Suspense, lazy, useEffect, useState, type ReactNode } from 'react';
import { visible } from '../net/hidden';
import { t } from '../i18n';
import { type AgentTileModel, endedWithError, machineKey } from '../model';
import { asksUnderHeader } from '../net/chatView';
import { AgentAddress } from '../components/AgentAddress';
import { AsksLessChip } from '../components/AllowAlways';
import { ConfinedChip } from '../components/Confined';
import { UnreadChip } from '../components/UnreadChip';
import { AccountChip } from '../components/AccountChip';
import { FirstMessageLeft } from '../components/FirstMessageLeft';
import { RunsInsideChip } from '../components/RunsInside';
import { ModelChip, SharedChip } from '../components/ModelChip';
import { ApprovalBanners } from '../components/ApprovalBanner';
import { CloseAgentContext, CloseAgentMenu, CloseConfirm } from '../components/CloseAgent';
import { AgentMenuArea } from '../components/agentMenu';
import { LastReplyContext } from '../components/LastReply';
import { ChatActionsContext } from '../components/chatActions';
import { GiveContext } from '../components/GiveTask';
import { ClosedSummary } from '../components/ClosedSummary';
import { FleetConsole } from '../components/FleetConsole';
import { HelperGrants } from '../components/HelperGrants';
import { Icon } from '../components/Icon';
import { ProjectFolder } from '../components/ProjectMark';
import { subscribeOfficeRequests, takeOfficeRequest } from './requests';
import { useProjectColourOf } from '../net/projectColour';
import { Details, type DetailsTab } from '../components/Inspector';
import { LiveSummary } from '../components/LiveSummary';
import { NoAskBadge } from '../components/NoAskBadge';
import { PromptBox } from '../components/PromptBox';
import { shownState, StateBadge } from '../components/StateBadge';
import { ChangesPane, FilesPane, ManagerPane, TerminalPane, ToolChooser } from '../components/ToolPanes';
import { MAX_SIZE, MIN_SIZE, setTerminalSize, terminalSize } from '../terminal/prefs';
import { TerminalSettings } from '../terminal/TerminalSettings';
import { ThemeEditor } from '../themes/ThemeEditor';
import { Menu, type MenuItem } from './Menu';
import { ChipStrip } from './ChipStrip';
import { Note } from './Note';
import { PreviewPane } from '../components/PreviewPane';
import { FleetMap } from '../components/FleetMap';
import { BUILTIN_PANELS, PANEL_INFO, TOOL_PANELS, type BuiltinPanel, type PanelActions, type PanelContext, type PanelDef, type PanelRender, type PanelState, type PanelSources, type ToolPanel, panelRegistry } from './panels';
import { typingPlaces } from '../terminal/typingChoice';
import { TypingGrantChip, typingGrantChipFor } from '../terminal/TypingGrantChip';

const Office = lazy(() => import('../office/Office'));
/** t-2935: which header chips leave first when the row has no room: the account, the shared items, the model, then the rest; the
 *  "does not ask" mark and the unread count leave last. */
const HEADER_CHIPS_CUT_FIRST = ['account', 'shared', 'model', 'runs-inside', 'confined', 'asks-less', 'unread', 'no-ask'] as const;
const TerminalView = lazy(() => import('../terminal/TerminalView').then((m) => ({ default: m.TerminalView })));

/** The window's actions before they are given to one pane (which adds its own `rebind`). */
export type HostActions = Omit<PanelActions, 'rebind'>;

// Home: the fleet console. It is what an empty window shows (its welcome) and what the Fleet panel is. A tile opens its agent as the tree does.
export function homeView(state: PanelState, actions: HostActions): ReactNode {
  return (
    <div className="min-h-0 flex-1 overflow-y-auto">
      <FleetConsole fleet={state.fleet} machines={state.machines} approvals={state.approvals} usage={state.usage} link={state.link} now={state.now} onOpen={actions.openFromHome} onStart={actions.start} onResolve={actions.resolve}
        onReview={() => actions.showNeeds()} onRetry={actions.retry} pairing={actions.pairing} guest={state.guest} watching={state.watching} />
    </div>
  );
}

// Needs you, shared tasks, team chat and usage: the side panel's views, as a pane.
const details = (tab: DetailsTab): PanelRender => ({ state, sources, actions }) => (
  <div className="min-h-0 flex-1 overflow-y-auto p-3">
    <Details tab={tab} fleet={state.fleet} machines={state.machines} now={state.now} pairing={actions.pairing} attention={state.attention} approvals={state.approvals} notice={state.notice} changed={state.changed} boards={state.boards} messages={state.messages} usage={state.usage} projects={state.projects} onOpen={actions.openAgent}
      onResolve={actions.resolve} stale={state.link !== 'live'} onReview={sources.loadDiff ? actions.review : undefined} />
  </div>
);

// One agent as a pane draws it: where it runs and its tools, a request waiting for you, then its terminal, chat or summary (the `agent`
// panel, and `terminal` or `conversation` once the agent has ended). Moved here from the console unchanged (ADR-0068 rung 3).
// The header's folder in its project's colour (t-571), from the same function as the Agents list's.
function CrumbFolder({ fleet, projectId }: { fleet: readonly AgentTileModel[]; projectId?: string }) {
  return <ProjectFolder colour={useProjectColourOf(fleet)(projectId)} />;
}

function agentView(ctx: PanelContext, a: AgentTileModel): ReactNode {
  const { fleet, approvals, now, forgetError, resumeError, resuming } = ctx.state;
  const { loadDiff, loadHistory, filesOf, chatOf, helperGrants } = ctx.sources;
  const { answers: banners, resolve: onResolve, openTool, openAgent: onOpen, history, review, browse, showChanges, showMessages, dismiss, forget, resume, start: onStart, sendPrompt, chooseOption, revokeGrant, removeWorkspaceOf } = ctx.actions;
  const { terminal } = ctx;

  // What a chat agent waits on, pinned above its composer (a terminal agent's requests are a bar under its header).
  const pinnedAsks = (agentId: string) => {
    const mine = approvals.filter((x) => x.agentId === agentId);
    const agent = fleet.find((f) => f.id === agentId);
    return mine.length ? <div className="grid gap-2"><ApprovalBanners approvals={mine} agent={agent} guard={banners} onResolve={onResolve} pinned /></div> : undefined;
  };
  // "Open beside" in an agent's header: its terminal (unless it is this one), changes, files and file manager, each as a pane next to it.
  const beside = (): MenuItem[] => [
    ...TOOL_PANELS.filter((p) => p !== 'terminal' && (p === 'changes' ? !!loadDiff : !!filesOf)).map((p) => ({ label: t(PANEL_INFO.label(p) as string), run: () => openTool(p, a.id) })),
  ];
  return (
    <div className="agent-body flex min-h-0 min-w-0 flex-1 flex-col">
      {/* Redesign PR 7: in a narrow pane the machine and the branch leave this row (they stay in its tooltip) so the folder is read whole,
          not three single letters, and the tools wrap inside the pane instead of running into the next one (app.css `.agent-body`). */}
      <div className="flex min-h-9 flex-none flex-wrap items-center gap-x-3 gap-y-1 border-b border-line bg-surface-1 px-3 py-1">
        {/* t-3729: a right click on where the agent works opens the agent's menu. */}
        <AgentMenuArea agent={a} where="pane" className="flex min-w-0 flex-1 basis-56 items-center gap-1.5 text-xs text-muted" title={`${visible(a.machine)} · ${visible(a.workspace)}${a.branch ? ` · ${visible(a.branch)}` : ''}`}>
          <span className="flex min-w-0 items-center gap-1.5" data-crumb="machine"><Icon name="machine" className="size-3.5 flex-none" /><span className="truncate">{visible(a.machine)}</span>
          <Icon name="chevron" className="size-3 flex-none rtl:rotate-180" /></span><CrumbFolder fleet={fleet} projectId={a.projectId} /><span className="min-w-[4ch] truncate">{visible(a.project || a.workspace)}</span>
          {a.branch && <span className="flex min-w-0 items-center gap-1.5" data-crumb="branch"><Icon name="branch" className="ms-1 size-3.5 flex-none" /><span className="truncate font-mono">{visible(a.branch)}</span></span>}
          {a.shared && <span role="img" className="ms-1 inline-flex flex-none text-muted" title={t('workspace-shared')} aria-label={t('workspace-shared')} data-shared-mark><Icon name="shared" className="size-3.5" /></span>}
          {/* t-2935: the chips take the room the row leaves; those that do not fit leave it, least needed first, into one "+N" menu, so
              they never run over the agent's state. What it may do without asking, and messages waiting for it, leave last. */}
          <ChipStrip cutFirst={HEADER_CHIPS_CUT_FIRST} slots={[
            { key: 'runs-inside', node: <RunsInsideChip agent={a} /> },
            { key: 'model', node: <ModelChip agent={a} /> },
            { key: 'shared', node: <SharedChip agent={a} /> },
            { key: 'no-ask', node: <NoAskBadge agent={a} /> },
            { key: 'asks-less', node: <AsksLessChip agent={a} /> },
            { key: 'confined', node: <ConfinedChip agent={a} /> },
            { key: 'unread', node: <UnreadChip agent={a} onOpen={showMessages ? () => showMessages(a.id) : undefined} /> },
            { key: 'account', node: <AccountChip agent={a} /> },
          ]} />
        </AgentMenuArea>
        <div className="flex max-w-full flex-wrap items-center gap-1">
          {(a.filesChanged ?? 0) > 0 && (loadDiff
            ? <button type="button" className="ide-chip hover:text-ink" onClick={() => openTool('changes', a.id)} title={t('pane-open-changes')}>{t('changes-files', { count: a.filesChanged ?? 0 })}</button>
            : <span className="ide-chip">{t('changes-files', { count: a.filesChanged ?? 0 })}</span>)}
          {(() => { const c = typingGrantChipFor(a); return c && <TypingGrantChip {...c} />; })()}
          {!(a.terminal === false && !a.closed) && <StateBadge {...shownState(a)} failed={endedWithError(a)} />}
          <CloseAgentMenu agent={a} />
          {a.terminal !== false && !a.closed && <span className="flex items-center" role="group" aria-label={t('terminal-size')}>
            <button type="button" className="ide-iconbtn w-6 text-xs font-semibold" onClick={() => setTerminalSize(terminalSize() - 1)} disabled={terminalSize() <= MIN_SIZE} aria-label={t('terminal-smaller')} title={t('terminal-smaller')}>A−</button>
            <button type="button" className="ide-iconbtn w-6 text-[0.8125rem] font-semibold" onClick={() => setTerminalSize(terminalSize() + 1)} disabled={terminalSize() >= MAX_SIZE} aria-label={t('terminal-larger')} title={t('terminal-larger')}>A+</button>
          </span>}
          {a.terminal !== false && !a.closed && <TerminalSettings />}
          {loadHistory && a.git !== false && <button type="button" className="ide-iconbtn" onClick={() => history(a.id)} aria-label={t('console-history')} title={t('console-history')}><Icon name="history" /></button>}
          {filesOf && <button type="button" className="ide-iconbtn" onClick={() => openTool('files', a.id)} aria-label={t('console-files')} title={t('console-files')}><Icon name="files" /></button>}
          {(filesOf || loadDiff) && !a.closed && <Menu label={t('pane-open-beside')} items={beside}><Icon name="splitRight" /></Menu>}
          <button type="button" className="ide-iconbtn" onClick={() => onOpen(a.id)} aria-label={t('console-maximize')} title={t('console-maximize')}><Icon name="maximize" /></button>
        </div>
      </div>
      <CloseConfirm agent={a} where="pane" />
      {!asksUnderHeader(a) ? null : <ApprovalBanners approvals={approvals.filter((x) => x.agentId === a.id)} agent={a} guard={banners} onResolve={onResolve} />}
      <AgentAddress agent={a} />
      {!a.closed && <FirstMessageLeft agentKey={a.id} />}
      {/* ADR-0119 (review of d37ac8c9): a live grant is shown whether or not helpers are listed: it is what acts next. */}
      {helperGrants && revokeGrant && !a.closed &&
        <HelperGrants view={a.id} list={() => helperGrants(a)} revoke={(g) => revokeGrant(a, g)} refresh={fleet.filter((c) => c.parentId === a.id && !c.closed).length} />}
      {a.closed ? <ClosedSummary agent={a} now={now} source={a.terminal === false ? chatOf?.(a) : undefined}
        onReview={loadDiff ? () => review(a.id) : undefined} onHistory={loadHistory && a.git !== false ? () => history(a.id) : undefined} onFiles={filesOf ? () => browse(a.id) : undefined}
        onStart={onStart ? () => onStart() : undefined} onDismiss={() => dismiss([a.id])}
        onForget={forget ? () => forget([a.id]) : undefined} forgetError={forgetError}
        onRemoveWorkspace={removeWorkspaceOf?.(a)}
        onResume={resume && a.interrupted ? (action) => resume(a, action) : undefined} resuming={resuming === a.id}
        resumeError={resumeError?.id === a.id ? resumeError.code : undefined} /> : <>
        {a.terminal !== false && <LiveSummary agent={a} now={now} onChanges={() => showChanges()} />}
        <div className="pane min-h-0 flex-1 p-1.5">
        {a.terminal === false ? <PromptBox key={a.id} agent={a} send={sendPrompt} source={chatOf?.(a)} choose={chooseOption} onReview={loadDiff ? () => review(a.id) : undefined} approvals={pinnedAsks(a.id)} /> : (
          terminal && <Suspense fallback={<div className="terminal-host" aria-busy="true" />}>
            <TerminalView source={terminal()} label={`${t('focus-terminal')} · ${visible(a.name)}`} dropMachine={machineKey(a)} agent={visible(a.name)} places={typingPlaces(a)} />
          </Suspense>
        )}
      </div></>}
    </div>
  );
}

// A tool pane (Terminal, Changes, Files, File manager) for the agent the pane shows, or the tool's own chooser while it shows none.
// Keyed by agent and tool: a pane that changes agent mounts a new view; one that keeps it keeps its terminal.
function tool(panel: ToolPanel): PanelRender {
  return (ctx) => {
    const { agent: a, state, sources, actions } = ctx;
    if (!a) return <ToolChooser panel={panel} fleet={state.fleet} onPick={actions.rebind} onNewTerminal={actions.newTerminal ? () => actions.newTerminal?.() : undefined} />;
    if (panel === 'terminal') {
      if (a.terminal === false && !a.closed) return <Note>{t('layout-no-terminal')}</Note>;
      // A terminal that ended shows what the agent's own view shows (the summary), not a dead screen.
      if (a.closed) return <Fragment key={a.id}>{agentView(ctx, a)}</Fragment>;
      return ctx.terminal ? <Fragment key={`${a.id}:${panel}`}><TerminalPane agent={a} source={ctx.terminal()} /></Fragment> : undefined;
    }
    let view: ReactNode;
    if (panel === 'changes') view = <ChangesPane agent={a} fleet={state.fleet} loadDiff={sources.loadDiff} filesOf={sources.filesOf} onPick={actions.rebind} />;
    else if (panel === 'files') view = <FilesPane agent={a} fleet={state.fleet} loadDiff={sources.loadDiff} filesOf={sources.filesOf} onPick={actions.rebind} />;
    else view = <ManagerPane agent={a} fleet={state.fleet} filesOf={sources.filesOf} onPick={actions.rebind} onTerminal={(x) => actions.openTool('terminal', x.id)} />;
    return <Fragment key={`${a.id}:${panel}`}>{view}</Fragment>;
  };
}

// The map can open an optional, separately loaded view of the same fleet.
const MAP_VIEW_KEY = 'agora.map.view';
const readMapView = () => { try { return localStorage.getItem(MAP_VIEW_KEY) === 'office'; } catch { return false; } };

function Topology({ state, onOpen, onResolve, onChanges, showMessages, loadHistory }: { state: PanelState; onOpen: PanelActions['openAgent']; onResolve?: PanelActions['resolve']; onChanges?: (agentId: string) => void; showMessages?: PanelActions['showMessages']; loadHistory?: PanelSources['loadHistory'] }) {
  // The title bar's map button asks for the office over the whole window (t-634 F2: a maximized pane still left the side panels and
  // a third of the window to it); else the view last chosen in this browser, in the pane.
  const [asked] = useState(takeOfficeRequest);
  const [office, setOfficeState] = useState(() => asked || readMapView());
  const [whole, setWhole] = useState(asked);
  const setOffice = (on: boolean) => {
    setOfficeState(on);
    try { localStorage.setItem(MAP_VIEW_KEY, on ? 'office' : 'map'); } catch { /* a private window keeps it for this view only */ }
  };
  useEffect(() => subscribeOfficeRequests(() => { if (takeOfficeRequest()) { setOfficeState(true); setWhole(true); } }), []);
  // Esc goes back to the window, unless something inside took it (walking, a dialog).
  useEffect(() => {
    if (!whole) return;
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape' && !e.defaultPrevented && !document.querySelector('[role=dialog]')) setWhole(false); };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [whole]);
  return (
    <div className={whole ? 'map-window' : 'flex min-h-0 min-w-0 flex-1 flex-col'} {...(whole ? { role: 'region', 'aria-label': t('map-link') } : {})}>
      <div className="flex shrink-0 items-center gap-1 border-b border-line bg-surface-1 px-2 py-1" role="group" aria-label={t('map-panel')}>
        <button type="button" className={`kit-btn kit-btn--sm ${office ? '' : 'kit-btn--primary'}`} aria-pressed={!office} onClick={() => setOffice(false)}>{t('map-panel')}</button>
        <button type="button" className={`kit-btn kit-btn--sm ${office ? 'kit-btn--primary' : ''}`} aria-pressed={office} onClick={() => setOffice(true)}>{t('office-view')}</button>
        {whole && <button type="button" className="kit-btn kit-btn--sm ms-auto" onClick={() => setWhole(false)} title="Esc">
          <Icon name="close" className="size-3.5" />{t('map-window-back')}</button>}
      </div>
      {office ? <Suspense fallback={<div className="fleet-map fleet-map--empty" role="status">{t('office-loading')}</div>}>
        <Office state={state} onBoardNavigate={() => setWhole(false)} onOpen={(id) => { setWhole(false); onOpen(id); }} onResolve={onResolve} whole={whole} loadHistory={loadHistory}
          onOpenChanges={onChanges && ((id) => { setWhole(false); onChanges(id); })}
          onMessages={showMessages ? (id) => { setWhole(false); showMessages(id); } : undefined} />
      </Suspense> : <FleetMap machines={state.machines} fleet={state.fleet} messages={state.messages} boards={state.boards} onOpen={(id) => { setWhole(false); onOpen(id); }} />}
    </div>
  );
}

// Each built-in panel's drawing. Every panel the registry lists has one (the empty pane's chooser is the window's own).
const RENDERS: Record<Exclude<BuiltinPanel, 'empty'>, PanelRender> = {
  fleet: ({ state, actions }) => homeView(state, actions),
  approvals: details('needs'),
  tasks: details('board'),
  messages: details('messages'),
  usage: details('usage'),
  map: ({ state, actions, sources }) => <Topology state={state} onOpen={actions.openAgent} onResolve={actions.resolve}
    onChanges={sources.loadDiff ? (id) => actions.openTool('changes', id) : undefined} showMessages={actions.showMessages} loadHistory={sources.loadHistory} />,
  preview: ({ state, actions }) => <PreviewPane state={state.previews} actions={actions.previews} machines={state.previewMachines ?? state.machines} fleet={state.fleet} preferredNode={state.previewMachine} />,
  theme: () => <div className="min-h-0 flex-1 overflow-y-auto"><ThemeEditor /></div>,
  terminal: tool('terminal'),
  changes: tool('changes'),
  files: tool('files'),
  manager: tool('manager'),
  // The agent's own view: terminal, chat or its summary. Keyed by the agent, so a pane that follows attention mounts a new view when
  // it moves on, and one that keeps its agent keeps its terminal.
  agent: (ctx) => (ctx.agent ? <Fragment key={ctx.agent.id}>{agentView(ctx, ctx.agent)}</Fragment> : undefined),
  conversation: (ctx) => {
    const a = ctx.agent;
    if (!a) return undefined;
    if (a.terminal !== false && !a.closed) return <Note>{t('layout-no-conversation')}</Note>;
    return <Fragment key={a.id}>{agentView(ctx, a)}</Fragment>;
  },
};

// The window's command paths that a built-in panel's components read from React context (closing an agent, its last reply, an agent's
// settings, giving a task), provided again from the panel's own actions, so what a panel can send is exactly what its context gives it. Providers draw nothing.
export function withPaths(actions: PanelActions, view: ReactNode): ReactNode {
  return (
    <CloseAgentContext.Provider value={actions.closeAgent}>
      <LastReplyContext.Provider value={actions.lastReply}>
        <ChatActionsContext.Provider value={actions.chat}>
          <GiveContext.Provider value={actions.give}>{view}</GiveContext.Provider>
        </ChatActionsContext.Provider>
      </LastReplyContext.Provider>
    </CloseAgentContext.Provider>
  );
}

/** The window's panels. */
export const BUILTIN_REGISTRY = panelRegistry<PanelDef>(BUILTIN_PANELS.map((p): PanelDef => {
  if (p.kind === 'chooser') return p;
  const render = RENDERS[p.id];
  return { ...p, render: (ctx) => { const view = render(ctx); return view === undefined ? undefined : withPaths(ctx.actions, view); } };
}));
