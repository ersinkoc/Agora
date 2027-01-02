import { Renderer } from '../office/rendererPart';
import { OfficeViews, useOfficeView } from '../office/OfficeViews';
import { TerminalSurface } from '../components/TerminalSurface';
import { TerminalHistory } from '../components/TerminalHistory';
// The built-in panels (ADR-0068 rung 3): the registry's facts (panels.ts) with each panel's drawing. A drawing sees only the context
// the window gives its pane and acts only through that context's actions; the window draws the pane bar around it.
import { Fragment, Suspense, useEffect, useState, type ReactNode } from 'react';
import { lazyPart, PartBoundary } from '../components/UpdatedNotice';
import { visible } from '../net/hidden';
import { heldFiles } from '../net/fileview';
import { t } from '../i18n';
import { type AgentTileModel, machineKey } from '../model';
import { asksUnderHeader } from '../net/chatView';
import { FirstMessageLeft } from '../components/FirstMessageLeft';
import { OpenUrlNotice } from '../components/OpenUrlNotice';
import { BrowserNotice } from '../components/BrowserNotice';
import { ApprovalBanners } from '../components/ApprovalBanner';
import { CloseAgentContext, CloseConfirm } from '../components/CloseAgent';
import { LastReplyContext } from '../components/LastReply';
import { ChatActionsContext } from '../components/chatActions';
import { GiveContext } from '../components/GiveTask';
import { canResume } from '../components/EndedActions';
import { ClosedSummary } from '../components/ClosedSummary';
import { FleetConsole } from '../components/FleetConsole';
import { HelperGrants } from '../components/HelperGrants';
import { Icon } from '../components/Icon';
import { subscribeOfficeRequests, takeOfficeRequest } from './requests';
import { Details, type DetailsTab } from '../components/Inspector';
import { PromptBox } from '../components/PromptBox';
import { ChangesPane, FilesPane, ManagerPane, TerminalPane, ToolChooser } from '../components/ToolPanes';
import { ThemeEditor } from '../settings/DeferredSettings';
import { Note } from './Note';
import { PreviewPane } from '../components/PreviewPane';
import { FleetMap } from '../components/FleetMap';
import { BUILTIN_PANELS, PANEL_INFO, TOOL_PANELS, type BuiltinPanel, type PanelActions, type PanelContext, type PanelDef, type PanelRender, type PanelState, type PanelSources, type ToolPanel, panelRegistry } from './panels';
import { typingPlaces } from '../terminal/typingChoice';

const AgentTasks = lazyPart(() => import('../components/AgentTasks').then((m) => ({ default: m.AgentTasks })));
const Office = lazyPart(() => import('../office/Office'));
const TerminalView = lazyPart(() => import('../terminal/TerminalView').then((m) => ({ default: m.TerminalView })));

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
// `asChat`: a terminal agent shown as its conversation (ADR-0168), read from the session file its tool writes. The composer types into its
// terminal (`agent.prompt`, the same grants); its requests stay the bar under its header, and the view answers none of its own.
/** The agent's machine's name while it is not connected and this window is (t-10753, t-10820): its terminal and Conversation say when
 *  they will show again. */
const awayName = (ctx: PanelContext, a: AgentTileModel): string | undefined =>
  ctx.state.link === 'live' && ctx.state.machines.find((m) => m.id === a.machineId)?.online === false ? a.machine : undefined;

function agentView(ctx: PanelContext, a: AgentTileModel, asChat = false): ReactNode {
  const { fleet, approvals, now, forgetError, resumeError, resuming } = ctx.state;
  const { loadDiff, loadHistory, filesOf, chatOf, helperGrants } = ctx.sources;
  const { answers: banners, resolve: onResolve, history, review, browse, showChanges, dismiss, forget, resume, start: onStart, sendPrompt, chooseOption, revokeGrant, removeWorkspaceOf } = ctx.actions;
  const { terminal } = ctx;
  const terminalSource = a.terminal !== false && !a.closed ? terminal?.() : undefined;

  // What a chat agent waits on, pinned above its composer (a terminal agent's requests are a bar under its header).
  const pinnedAsks = (agentId: string) => {
    const mine = approvals.filter((x) => x.agentId === agentId);
    const agent = fleet.find((f) => f.id === agentId);
    return mine.length ? <div className="grid gap-2"><ApprovalBanners approvals={mine} agent={agent} guard={banners} onResolve={onResolve} pinned /></div> : undefined;
  };
  return (
    <div className="agent-body flex min-h-0 min-w-0 flex-1 flex-col">
      <CloseConfirm agent={a} where="pane" />
      {!asksUnderHeader(a) ? null : <ApprovalBanners approvals={approvals.filter((x) => x.agentId === a.id)} agent={a} guard={banners} onResolve={onResolve} />}
      <FirstMessageLeft agentKey={a.id} stopped={!!(a.closed || a.interrupted)} />
      {/* ADR-0196 (B): an address a program of the agent asked to open, offered here: one line, with Open (or Preview). */}
      {!a.closed && <OpenUrlNotice agentId={a.id} agentName={visible(a.name)} state={ctx.state.previews} actions={ctx.actions.previews} onPreview={ctx.actions.showPreview} />}
      {/* ADR-0196 (D2): a real browser in the agent's tree on its machine: one line, with Close. */}
      {!a.closed && <BrowserNotice agentId={a.id} state={ctx.state.previews} actions={ctx.actions.previews}
        machineName={(node) => ctx.state.machines.find((m) => m.id === node)?.name ?? node}
        onPreview={ctx.actions.showPreview} machineOnline={(node) => ctx.state.machines.find((m) => m.id === node)?.online !== false} />}
      {/* ADR-0119 (review of d37ac8c9): a live grant is shown whether or not helpers are listed: it is what acts next. A viewer's
          window lists none (ADR-0106: the hub keeps a helper's grants from all but the owner). */}
      {helperGrants && revokeGrant && !a.closed &&
        <HelperGrants view={a.id} list={() => helperGrants(a)} revoke={(g) => revokeGrant(a, g)} refresh={fleet.filter((c) => c.parentId === a.id && !c.closed).length}
          // t-10652: the machine answers for its helpers, so the pane asks only while that machine is there too (after a hub restart the
          // window is live before the machine's node is), and asks again once it is back.
          live={ctx.state.link === 'live' && ctx.state.machines.find((m) => m.id === a.machineId)?.online !== false} />}
      {a.closed ? <ClosedSummary agent={a} now={now} source={a.terminal === false || a.surfaceUnknown ? chatOf?.(a) : undefined}
        onReview={loadDiff ? () => review(a.id) : undefined} onHistory={loadHistory && a.git !== false ? () => history(a.id) : undefined} onFiles={filesOf ? () => browse(a.id) : undefined}
        onStart={onStart ? () => onStart() : undefined} onDismiss={() => dismiss([a.id])}
        onForget={forget ? () => forget([a.id]) : undefined} forgetError={forgetError}
        onRemoveWorkspace={removeWorkspaceOf?.(a)}
        onResume={resume && canResume(a) ? (action) => resume(a, action) : undefined} resuming={resuming === a.id}
        resumeError={resumeError?.id === a.id ? resumeError.code : undefined} /> : <>
        {/* t-4420: the agent's screen is framed under the head card (app.css `.agent-screen`). */}
        <div className="pane agent-screen min-h-0 flex-1 p-1.5" data-agent-screen="">
        <TerminalSurface key={a.id} source={terminalSource} reading={asChat}>
          {a.terminal === false ? <PromptBox key={a.id} usage={false} agent={a} stale={ctx.state.link !== 'live'} machineAway={ctx.state.link === 'live' && ctx.state.machines.find((m) => m.id === a.machineId)?.online === false} send={sendPrompt} source={chatOf?.(a)} choose={chooseOption} onReview={loadDiff ? () => review(a.id) : undefined} approvals={pinnedAsks(a.id)} />
          : asChat && !ctx.actions.transcript?.(a) && terminalSource ? <TerminalHistory key={a.id} source={terminalSource} away={awayName(ctx, a)} />
          : asChat ? <PromptBox key={`${a.id}:chat`} usage={false} agent={a} stale={ctx.state.link !== 'live'} machineAway={ctx.state.link === 'live' && ctx.state.machines.find((m) => m.id === a.machineId)?.online === false} send={sendPrompt} source={chatOf?.(a)} onReview={loadDiff ? () => review(a.id) : undefined} /> : (
          terminalSource && <PartBoundary><Suspense fallback={<div className="terminal-host" aria-busy="true" />}>
            <TerminalView source={terminalSource} watching={ctx.state.watching} label={`${t('focus-terminal')} · ${visible(a.name)}`} dropMachine={machineKey(a)} agent={visible(a.name)} places={typingPlaces(a)} away={awayName(ctx, a)} imageAgent={a} />
          </Suspense></PartBoundary>
        )}
          </TerminalSurface>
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
      return ctx.terminal ? <Fragment key={`${a.id}:${panel}`}><TerminalPane agent={a} source={ctx.terminal()} away={awayName(ctx, a)} /></Fragment> : undefined;
    }
    let view: ReactNode;
    if (panel === 'changes') view = <ChangesPane agent={a} fleet={state.fleet} loadDiff={sources.loadDiff} filesOf={sources.filesOf} onPick={actions.rebind} />;
    else if (panel === 'files') view = <FilesPane agent={a} fleet={state.fleet} loadDiff={sources.loadDiff} filesOf={sources.filesOf} onPick={actions.rebind} held={heldFiles(state.boards, a)} />;
    else view = <ManagerPane agent={a} fleet={state.fleet} filesOf={sources.filesOf} onPick={actions.rebind} onTerminal={(x) => actions.openTool('terminal', x.id)} />;
    return <Fragment key={`${a.id}:${panel}`}>{view}</Fragment>;
  };
}

// The map can open an optional, separately loaded view of the same fleet.
function Topology({ state, onOpen, onResolve, onChanges, showMessages, loadHistory }: { state: PanelState; onOpen: PanelActions['openAgent']; onResolve?: PanelActions['resolve']; onChanges?: (agentId: string) => void; showMessages?: PanelActions['showMessages']; loadHistory?: PanelSources['loadHistory'] }) {
  // The title bar's map button asks for the office over the whole window (t-634 F2: a maximized pane still left the side panels and
  // a third of the window to it); else the view last chosen in this browser, in the pane.
  const [asked] = useState(takeOfficeRequest);
  const [view, chooseView, showView] = useOfficeView('desktop', asked);
  const [whole, setWhole] = useState(asked);
  useEffect(() => subscribeOfficeRequests(() => {
    if (takeOfficeRequest()) { showView('office'); setWhole(true); }
  }), [showView]);
  // Esc goes back to the window, unless something inside took it (walking, a dialog).
  useEffect(() => {
    if (!whole) return;
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape' && !e.defaultPrevented && !document.querySelector('[role=dialog]')) setWhole(false); };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [whole]);
  return (
    <div className={whole ? 'map-window' : 'flex min-h-0 min-w-0 flex-1 flex-col'} {...(whole ? { role: 'region', 'aria-label': t('map-link') } : {})}>
      <div className="flex shrink-0 items-center gap-1 border-b border-edge bg-surface-1 px-2 py-1" role="group" aria-label={t('map-panel')}>
        <OfficeViews view={view} onChange={chooseView} />
        {whole && <button type="button" className="kit-btn kit-btn--sm ms-auto" onClick={() => setWhole(false)} title="Esc">
          <Icon name="close" className="size-3.5" />{t('map-window-back')}</button>}
      </div>
      {view !== 'map' ? <PartBoundary><Suspense fallback={<div className="fleet-map fleet-map--empty" role="status">{t('office-loading')}</div>}>
        <Office Renderer={Renderer} planOnly={view === 'plan'} onShowScene={() => showView('office')} state={state} onBoardNavigate={() => setWhole(false)} onOpen={(id) => { setWhole(false); onOpen(id); }} onResolve={onResolve} whole={whole} loadHistory={loadHistory}
          onOpenChanges={onChanges && ((id) => { setWhole(false); onChanges(id); })}
          onMessages={showMessages ? (id) => { setWhole(false); showMessages(id); } : undefined} />
      </Suspense></PartBoundary> : <FleetMap machines={state.machines} fleet={state.fleet} messages={state.messages} boards={state.boards} locations={state.locations} onNavigate={() => setWhole(false)} onOpen={(id) => { setWhole(false); onOpen(id); }} />}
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
    if (a.terminal !== false && !a.closed) {
      if (!ctx.actions.transcript?.(a) && !ctx.terminal) return <Note>{t('layout-no-conversation')}</Note>;
      return <Fragment key={a.id}>{agentView(ctx, a, true)}</Fragment>;
    }
    return <Fragment key={a.id}>{agentView(ctx, a)}</Fragment>;
  },
  // t-15999: the agent's cards from the board.
  'agent-tasks': ({ agent, state }) => (agent
    ? <PartBoundary><Suspense fallback={<div className="min-h-0 flex-1" aria-busy="true" />}><AgentTasks key={agent.id} agent={agent} boards={state.boards} now={state.now} /></Suspense></PartBoundary>
    : undefined),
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
