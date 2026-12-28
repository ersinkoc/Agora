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
import { duration } from '../net/time';
import { shortCount } from '../components/sessionChoice';
import { AsksLessChip } from '../components/AllowAlways';
import { ConfinedChip } from '../components/Confined';
import { UnreadChip } from '../components/UnreadChip';
import { NoMailChip, WakesOnMailChip } from '../components/NoMailChip';
import { HeldTooLong } from '../components/HeldTooLong';
import { AccountChip } from '../components/AccountChip';
import { FirstMessageLeft } from '../components/FirstMessageLeft';
import { PreviewNotice } from '../components/PreviewNotice';
import { OpenUrlNotice } from '../components/OpenUrlNotice';
import { BrowserNotice } from '../components/BrowserNotice';
import { RunsInsideChip } from '../components/RunsInside';
import { PromptInfo } from '../components/PromptInfo';
import { ModelChip, SharedChip } from '../components/ModelChip';
import { ApprovalBanners } from '../components/ApprovalBanner';
import { CloseAgentContext, CloseConfirm } from '../components/CloseAgent';
import { AgentQuotaButton } from '../components/Quota';
import { AgentUseFigure } from '../components/AgentUse';
import { AgentMenuArea } from '../components/agentMenu';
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
import { NoAskBadge } from '../components/NoAskBadge';
import { PromptBox } from '../components/PromptBox';
import { ChangesPane, FilesPane, ManagerPane, TerminalPane, ToolChooser } from '../components/ToolPanes';
import { ThemeEditor } from '../settings/DeferredSettings';
import { ChipStrip } from './ChipStrip';
import { Note } from './Note';
import { PreviewPane } from '../components/PreviewPane';
import { FleetMap } from '../components/FleetMap';
import { BUILTIN_PANELS, PANEL_INFO, TOOL_PANELS, type BuiltinPanel, type PanelActions, type PanelContext, type PanelDef, type PanelRender, type PanelState, type PanelSources, type ToolPanel, panelRegistry } from './panels';
import { typingPlaces } from '../terminal/typingChoice';

const AgentTasks = lazyPart(() => import('../components/AgentTasks').then((m) => ({ default: m.AgentTasks })));
const Office = lazyPart(() => import('../office/Office'));
/** t-2935: which header chips leave first when the row has no room: what is only worth knowing, then what limits it ("confined" last of all).
 *  "Runs without asking" and "asks less" are not named, so they never leave (t-16226). */
const HEADER_CHIPS_CUT_FIRST = ['tokens', 'elapsed', 'started-by', 'account', 'prompt', 'shared', 'model', 'runs-inside', 'wakes-on-mail', 'no-mail', 'unread', 'confined'] as const;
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
  const { answers: banners, resolve: onResolve, openTool, history, review, browse, showChanges, showMessages, dismiss, forget, resume, start: onStart, sendPrompt, chooseOption, revokeGrant, removeWorkspaceOf } = ctx.actions;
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
      {/* t-3977 (the pane strip, docs/ux/shell-chrome.md): the agent's info row, 24 px, one line cut from its end: where it works (the
          machine, the folder, the branch) and its chips. Who may type into it is in the strip, and its tools (the terminal's size and
          settings, Close agent, Copy agent address) are in the pane's ⋯. In a narrow pane the machine and the branch leave first
          (app.css `.agent-body`), so the folder is read whole. t-4239 (R3-2): the head is this one line. It starts with the agent's state
          (a dot and a word), and says each fact once: no row for the address, no second row for the state, its files changed or its time.
          t-4420 (R5-3): the pane's head card above names the agent, its machine and project and its state, so this row keeps the rest:
          the branch, the chips and the files changed. */}
      <div className="agent-info info-cells flex h-6 flex-none items-stretch overflow-hidden border-b border-edge bg-surface-1 text-xs text-muted" data-agent-info="">
        <AgentMenuArea agent={a} where="pane" className="flex min-w-[max(min(16.5rem,70%),45%)] flex-1 items-stretch overflow-hidden" title={`${visible(a.machine)} · ${visible(a.workspace)}${a.branch ? ` · ${visible(a.branch)}` : ''}`}>
          {a.branch && <span className="info-cell flex min-w-0 items-center gap-1.5" data-crumb="branch"><Icon name="branch" className="size-3.5 flex-none" /><span className="truncate font-mono">{visible(a.branch)}</span></span>}
          {a.shared && <span role="img" className="info-cell inline-flex flex-none items-center" title={t('workspace-shared')} aria-label={t('workspace-shared')} data-shared-mark><Icon name="shared" className="size-3.5" /></span>}
          {/* t-2935: the chips take the room the row leaves; those that do not fit leave it, least needed first, into one "+N" menu, so
              they never run over the agent's state. What it may do without asking comes first and never leaves (t-16226). */}
          <ChipStrip cutFirst={HEADER_CHIPS_CUT_FIRST} slots={[
            { key: 'no-ask', node: <NoAskBadge agent={a} /> },
            { key: 'asks-less', node: <AsksLessChip agent={a} /> },
            { key: 'confined', node: <ConfinedChip agent={a} /> },
            { key: 'runs-inside', node: <RunsInsideChip agent={a} /> },
            { key: 'prompt', node: <PromptInfo key={a.id} agent={a} /> },
            { key: 'model', node: <ModelChip agent={a} /> },
            { key: 'shared', node: <SharedChip agent={a} /> },
            { key: 'unread', node: <UnreadChip agent={a} onOpen={showMessages ? () => showMessages(a.id) : undefined} /> },
            { key: 'no-mail', node: <NoMailChip agent={a} /> },
            { key: 'wakes-on-mail', node: <WakesOnMailChip agent={a} /> },
            { key: 'account', node: <AccountChip agent={a} /> },
            { key: 'started-by', node: a.parentName ? <span className="ide-chip">{t('helper-started-by', { name: visible(a.parentName) })}</span> : null },
            { key: 'elapsed', node: !a.closed && a.startedMs !== undefined && ctx.state.link === 'live' ? <span className="ide-chip" title={t('session-elapsed-hint')}><Icon name="clock" className="size-3" />{duration(Math.max(0, now - a.startedMs))}</span> : null },
            { key: 'tokens', node: a.tokens ? <span className="ide-chip">{t('usage-total-tokens', { count: a.tokens, short: shortCount(a.tokens) })}</span> : null },
          ]} />
        </AgentMenuArea>
        {/* ADR-0197 window step 3 (t-11669): what the agent uses, "12% CPU · 1.2 GB", with its breakdown behind it; only with a reading. */}
        {!a.closed && <AgentUseFigure name={visible(a.name)} resources={a.resources} helpers={a.helpers} now={now} jobs={a.jobs && { ...a.jobs, machineId: a.machineId, machine: a.machine }}
          cpuCount={ctx.state.machines.find((m) => m.id === a.machineId)?.machine?.cpuCount ?? 0}
          className="info-cell info-cell--end flex min-w-7 cursor-pointer items-center tabular-nums hover:text-ink pointer-coarse:min-h-11" />}
        {/* Only in a pane too narrow for it in the head beside the agent's name (panes.css, t-15766). */}
        <AgentQuotaButton agent={a} className="info-cell info-cell--end agent-info__limits flex-none cursor-pointer items-center justify-center hover:text-ink" />
        {(a.filesChanged ?? 0) > 0 && (loadDiff
          ? <button type="button" className="ide-chip info-cell--end min-w-7 shrink-3 hover:text-ink" onClick={() => openTool('changes', a.id)} title={t('pane-open-changes')}><span className="truncate">{t('changes-files', { count: a.filesChanged ?? 0 })}</span></button>
          : <span className="ide-chip info-cell--end min-w-7 shrink-3"><span className="truncate">{t('changes-files', { count: a.filesChanged ?? 0 })}</span></span>)}
        <HeldTooLong agent={a} className="ide-chip info-cell--end min-w-7 shrink-3" />
      </div>
      <CloseConfirm agent={a} where="pane" />
      {!asksUnderHeader(a) ? null : <ApprovalBanners approvals={approvals.filter((x) => x.agentId === a.id)} agent={a} guard={banners} onResolve={onResolve} />}
      <FirstMessageLeft agentKey={a.id} stopped={!!(a.closed || a.interrupted)} />
      {/* t-10944: a server the agent started, as its machine noticed it or the agent said: one line, with Preview. */}
      {!a.closed && <PreviewNotice agentId={a.id} state={ctx.state.previews} actions={ctx.actions.previews} onPreview={ctx.actions.showPreview}
        machineName={(node) => ctx.state.machines.find((m) => m.id === node)?.name ?? node} />}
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
            <TerminalView source={terminalSource} label={`${t('focus-terminal')} · ${visible(a.name)}`} dropMachine={machineKey(a)} agent={visible(a.name)} places={typingPlaces(a)} away={awayName(ctx, a)} imageAgent={a} />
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
