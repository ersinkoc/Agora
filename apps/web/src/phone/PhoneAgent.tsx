import { AboutAgent, aboutItem, HeaderWarnings, headerFacts } from '../components/AgentHeader';
import { useRootFontPx } from '../components/ApprovalRequest';
import { StateAvatar } from '../components/StateAvatar';
import { searchAsk } from '../net/historyAsk';
import { DemoNavigation } from '../demoNavigation';
import { InitialConnection } from '../net/agentLife';
import { canResume } from '../components/EndedActions';
import { useResume } from '../components/useResume';
import { fadeTools } from '../components/kit/scrollFade';
import { TerminalSurface } from '../components/TerminalSurface';
import { TerminalHistory } from '../components/TerminalHistory';
import { shownState } from '../components/StateBadge';
import { Suspense, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { lazyPart, PartBoundary } from '../components/UpdatedNotice';
import type { ActionResult } from '../net/refusal';
import { t } from '../i18n';
import { machineKey, type AgentTileModel, type ResumeAction } from '../model';
import { visible, type ApprovalModel } from '../net/view';
import { demoSource, type TerminalSource } from '../terminal/source';
import { PaneImagesContext, giveImages } from '../terminal/paneImages';
import type { ChatSource } from '../net/chat';
import { dismiss } from '../net/dismissed';
import { Icon } from '../components/Icon';
import { CloseAgentMenu, CloseConfirm } from '../components/CloseAgent';
import { contextPercent, CONTEXT_WARN_PERCENT } from '../components/sessionChoice';
import { ContextHigh } from '../components/SessionBar';
import { useCloseAsk } from '../net/closeAgent';
import { noMailWhy, showsNoMail, showsWakesOnMail } from '../components/NoMailChip';
import { HelperGrants, type HelperGrant } from '../components/HelperGrants';
import { previewItems, previewNoticeOf, previewWords } from '../components/PreviewNotice';
import { OpenUrlNotice } from '../components/OpenUrlNotice';
import { BrowserNotice } from '../components/BrowserNotice';
import { showsUnread, wakeDetails } from '../components/UnreadChip';
import { TerminalChatSwitch } from '../components/TerminalChatSwitch';
import { AskShownAbove } from '../components/ChatEntry';
import { keepsDraft, PromptBox } from '../components/PromptBox';
import type { PromptSend } from '../components/chatActions';
import { ClosedSummary } from '../components/ClosedSummary';
import { DiffDialog } from '../components/DiffDialog';
import { FilesDialog } from '../components/FilesDialog';
import type { DiffSource } from '../net/diff';
import type { WorkspaceFiles } from '../net/files';
import { Button, Callout, Popover, RoleBadge } from '../components/kit';
import { useAgentRoles } from '../components/useAgentRole';
import { chatHash, dockOf, needsYou, type NeedsItem } from './nav';
import { AgentHeadingName, AgentLocation } from '../components/AgentLocation';
import { useProjectColourOf } from '../net/projectColour';
import { assignMachineColours, knownMachineIds, useMachineColours } from '../net/machineColour';
import { AgentQuotaButton, AgentResetTime, useAgentReset } from '../components/Quota';
import type { PreviewActions, PreviewState } from '../layout/panels';
import { openTasks as openTasksOf } from '../net/agentTasks';
import { useDecides } from '../components/taskDecides';
import { heldFiles } from '../net/fileview';
import { typingPlaces } from '../terminal/typingChoice';
import { type PhoneCommon, doingOf, machineName, PhoneShell } from './PhoneScreen';
import { useMovesCards } from '../components/useAnswerGuard';
import { useWriting } from './useWriting';
import { type PhoneAsk, useAskGuard, NeedsDock, TrustCallout, PhoneRequest } from './PhoneRequests';

const TerminalView = lazyPart(() => import('../terminal/TerminalView').then((m) => ({ default: m.TerminalView })));

// Keep the longest label of this turn in the same grid cell. A shorter tool or a gap then keeps the line
// without measuring during render. The slot unmounts between turns and remounts for a different agent.
// `whole`: over a terminal the row is one line that may be cut (t-16340). A tap then shows the words in full over the terminal, which
// keeps its place and size; a second tap or Escape closes them. A request closes them too and stands alone: nothing may lie over its answers.
function PhoneActivity({ doing, whole }: { doing: string | undefined; whole?: { name: string; words: string | undefined } }) {
  const [longest, setLongest] = useState(doing);
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const canOpen = !!whole;
  useEffect(() => { if (!canOpen) setOpen(false); }, [canOpen]);
  useEffect(() => {
    if (doing && doing.length > (longest?.length ?? 0)) setLongest(doing);
  }, [doing, longest]);
  const line = <>
    <bdi className="invisible truncate" aria-hidden="true">{visible(longest || t('activity-run-none'))}</bdi>
    {doing && <bdi className="truncate" data-phone-doing>{visible(doing)}</bdi>}
  </>;
  if (!whole) return <span className="phone-activity min-w-0 text-ink">{line}</span>;
  return <>
    <button ref={button} type="button" className="phone-activity min-w-0 text-start text-ink" aria-haspopup="dialog" aria-expanded={open}
      data-phone-activity-open="" onClick={() => setOpen((o) => !o)}>{line}</button>
    {open && whole.words && <Popover anchor={button} align="start" label={whole.name} data-phone-activity-whole=""
      onClose={(refocus) => { setOpen(false); if (refocus) button.current?.focus(); }}>
      <bdi className="wrap-anywhere">{visible(whole.words)}</bdi>
    </Popover>}
  </>;
}

// When Next needs the room, move the same search action down beside the view buttons.
// 22.5 of the root's letters wide: `rem` in a media query is the browser's own letter size, which the text size of the window does not change.
function useSmallPhone(): boolean {
  const query = `(width < ${22.5 * useRootFontPx()}px)`;
  const watch = useCallback((changed: () => void) => {
    const match = window.matchMedia?.(query);
    match?.addEventListener?.('change', changed);
    return () => match?.removeEventListener?.('change', changed);
  }, [query]);
  return useSyncExternalStore(watch, () => !!window.matchMedia?.(query)?.matches, () => false);
}

// One agent: Back, its name and state, what it asks, then its terminal (with the key bar) or its conversation.
export function PhoneAgent({ agent, agents, approvals, machines, onResolve, untrusted, notice, boards, link = 'live', source, chatSource, sendPrompt, chooseOption, loadDiff, filesOf, helperGrants, revokeGrant, onOpen, onBack, previews, onPreview, onClipboard, onResume, watching, guest }: PhoneCommon & {
  agent: AgentTileModel | undefined;
  /** t-14000: Resume, Start again or Stop it first for an agent its machine's restart interrupted, as the wide window offers. */
  onResume?: (agent: AgentTileModel, action: ResumeAction) => Promise<string | undefined>;
  agents: readonly AgentTileModel[];
  source?: TerminalSource;
  chatSource?: ChatSource;
  sendPrompt?: PromptSend;
  chooseOption?: (agentKey: string, kind: 'mode' | 'model', id: string) => Promise<ActionResult>;
  /** What the agent changed (the review screen) and its files (the file browser), as on the desktop; absent without a hub. */
  loadDiff?: (agent: AgentTileModel, path?: string) => Promise<DiffSource>;
  filesOf?: (agent: AgentTileModel) => WorkspaceFiles | undefined;
  /** ADR-0057 (t-6496): the agent's helper permissions and taking one back, as the full-size view has them; absent without a hub. Shown
   *  only with Revoke: a viewer's window has neither, as the hub keeps a helper's grants from all but the owner (ADR-0106). */
  helperGrants?: (agent: AgentTileModel) => Promise<HelperGrant[]>;
  revokeGrant?: (agent: AgentTileModel, grant: HelperGrant) => Promise<void>;
  link?: 'connecting' | 'live' | 'offline';
  onOpen: (id: string) => void;
  onBack: () => void;
  /** t-10944: the previews this window may show, and bringing the phone's Preview screen; absent where previews are not offered. */
  previews?: { state: PreviewState; actions: PreviewActions };
  onPreview?: () => void;
  /** S7a (t-11055): the Clipboard opens from an agent's screen (More is going). */
  onClipboard?: () => void;
  /** t-19136 F3: a viewer's window; the terminal says once that typing is not sent. */
  watching?: boolean;
  /** t-19464: this person is not the owner, so a missing agent may be a taken right. */
  guest?: boolean;
}) {
  const go = useContext(DemoNavigation);
  // t-14000: the same Resume as the wide window's (ADR-0060), through the same hook.
  const { resume, resuming, resumeError } = useResume(onResume, link !== 'live');
  const [now] = useState(() => Date.now());
  const helpers = agent ? agents.filter((c) => c.parentId === agent.id && !c.closed).length : 0;
  // t-11062: the agent's team role under its name, beside its state (the leader's in its word; the others' as their icon on a phone).
  const [about, setAbout] = useState<string>();
  const role = useAgentRoles().get(agent?.id ?? '');
  const doing = useMemo(() => (agent ? doingOf(boards)(agent) : undefined), [agent, boards]);
  const [shown, setShown] = useState<'changes' | 'files' | 'tasks' | undefined>();
  // Use the authorized terminal source when there is no structured conversation.
  const [outputFor, setOutputFor] = useState<string>();
  const canReadLast = !!source && agent?.closed && agent.terminalEnded && !agent.interrupted;
  const readingLast = canReadLast && outputFor === agent?.id;
  // t-17828: an ended chat agent's conversation, to read, from its summary. Its unsent words stand there too: when it ends under the
  // person's hands with a draft in the box, the conversation stays and Back leads to the summary.
  const canReadChat = !!chatSource && !!agent?.closed && agent.terminal === false;
  const readingChat = canReadChat && outputFor === agent?.id;
  const ran = useRef<string | undefined>(undefined);
  useLayoutEffect(() => {
    const was = ran.current;
    ran.current = agent && !agent.closed ? agent.id : undefined;
    if (agent && !agent.closed) setOutputFor(undefined);
    else if (agent && canReadChat && was === agent.id && keepsDraft(chatSource, agent.id)) setOutputFor(agent.id);
  }, [agent?.id, agent?.closed]); // eslint-disable-line react-hooks/exhaustive-deps
  const backLabel = t(readingLast || readingChat ? 'terminal-last-back' : 'phone-back');
  const [chatFor, setChatFor] = useState<string>();
  const switchable = !!agent && agent.terminal !== false && !agent.closed && !!(chatSource || source);
  const asChat = switchable && chatFor === agent?.id;
  const chatShown = agent?.terminal === false || asChat;
  // t-16340: above a coding agent's terminal the status row keeps its place, or each turn would resize the terminal as it begins and ends.
  // A plain shell has no turns, and an unknown kind may be one: their terminals keep the room.
  const keepsRow = !!agent && !agent.closed && !chatShown && !!agent.kind && agent.kind !== 'shell';
  const files = agent && filesOf ? filesOf(agent) : undefined;
  const changed = agent?.filesChanged ?? 0;
  // t-15999: the agent's cards from the board, as the wide window's Tasks view.
  const decides = useDecides();
  const { count: openTasks, needs: taskNeeds } = openTasksOf(boards, agent?.id ?? '', decides);
  // ADR-0199 step 2 (t-11708): Send an image in the agent's ⋯, while the terminal of an agent whose machine and kind take images is shown
  // (the tool row has no room for one more button at 390 px). The picked files go to that terminal, which sends them as a paste does. No
  // `capture`: the system offers the camera and the library both.
  const imagesFor = useContext(PaneImagesContext);
  const takesImages = !!agent && !!source && !asChat && agent.terminal !== false && !agent.closed && typeof imagesFor?.(agent) === 'object';
  const imagePick = useRef<HTMLInputElement>(null);
  // Without a hub (development) the terminal is the local stand-in, as in the full-size view.
  const preview = agent?.preview ?? '';
  const demo = useMemo(() => demoSource(preview), [preview]);
  // What else needs you, and the first of it: one tap to go on answering.
  const elsewhere = needsYou(approvals, agents).filter((n) => (n.kind === 'approval' ? n.approval.agentId : n.agent.id) !== agent?.id);
  const next = elsewhere[0] && (elsewhere[0].kind === 'approval' ? elsewhere[0].approval.agentId : elsewhere[0].agent.id);
  const mine = agent ? approvals.filter((x) => x.agentId === agent.id) : [];
  // t-19125: the bar, a line or an open card says what each of these asks; the conversation's records need not say it again.
  const asked = agent?.closed ? '' : mine.map((x) => x.localId).join('\n');
  const shownAbove = useMemo(() => new Set(asked ? asked.split('\n') : []), [asked]);
  const { dock } = dockOf(mine.map((approval): NeedsItem => ({ kind: 'approval', approval, agent })));
  const stale = link !== 'live';
  // t-10753: the agent's machine, while this window is connected: its head and Conversation say when that machine is away.
  const awayMachine = !stale && agent ? machines.find((m) => m.id === agent.machineId) : undefined;
  const [limitsFor, setLimitsFor] = useState<string>();
  const projectColour = useProjectColourOf(agents);
  const colours = useMachineColours();
  const frames = useMemo(() => {
    const ids = knownMachineIds(machines, agents);
    return ids.length > 1 ? assignMachineColours(ids, colours) : undefined;
  }, [agents, machines, colours]);
  const reset = useAgentReset(agent, agents, stale || awayMachine?.online === false);
  const status = agent && shownState(agent, awayMachine);
  const percent = agent?.closed ? undefined : contextPercent(agent?.session);
  const high = percent !== undefined && percent >= CONTEXT_WARN_PERCENT;
  const inTurn = !agent?.closed && (status?.state === 'working' || status?.state === 'needs-you');
  const docked = dock?.kind === 'answer' ? dock.approval.id : undefined;
  const whereOf = (x: ApprovalModel) => agent?.machine || x.machineName || machineName(machines, x.node);
  // While the bar at the bottom holds a request, the cards above fold to one line each, so the terminal or the conversation keeps its
  // room (visual pass 2026-11, finding 16): the bar answers a plain yes or no, and its Review and decide (or a tap on the line) unfolds
  // the card. Unfolded, a card can be folded again.
  const [unfolded, setUnfolded] = useState<ReadonlySet<string>>(() => new Set());
  const unfoldTimer = useRef<number | undefined>(undefined);
  useEffect(() => { setShown(undefined); setUnfolded(new Set()); }, [agent?.id]);
  useEffect(() => () => window.clearTimeout(unfoldTimer.current), []);
  const folds = !!dock && !!agent && !agent.closed;
  // t-19125: the bar shows the first request, so it has no line of its own above: one the bar answers is read whole there, one it leads
  // to opens above from Review, and the bar makes room for it while it is open.
  const inBar = folds && dock && 'approval' in dock ? dock.approval.id : undefined;
  const opened = dock?.kind === 'review' && !!inBar && unfolded.has(inBar);
  const asks = mine.filter((x) => x.id !== inBar || opened).map((approval): PhoneAsk => ({ approval, agent, machine: whereOf(approval), docked: approval.id === docked, folded: folds && !unfolded.has(approval.id), untrusted: !!untrusted?.(approval.node) }));
  // Open or fold one card; what had focus (the line or the fold button, which go away) moves to the card itself.
  const unfold = (id: string | undefined, open: boolean) => {
    if (!id) return;
    setUnfolded((cur) => { const next = new Set(cur); if (open) next.add(id); else next.delete(id); return next; });
    window.clearTimeout(unfoldTimer.current);
    unfoldTimer.current = window.setTimeout(() => { unfoldTimer.current = undefined; const el = document.getElementById(`phone-ask-${id}`) ?? (open ? null : document.querySelector<HTMLElement>('.phone-dock')); if (el && !el.contains(document.activeElement)) el.focus({ preventScroll: true }); el?.scrollIntoView?.({ block: 'nearest', behavior: 'smooth' }); }, 0);
  };
  // Above the cards only where a card is open: the bar says it in its own place, and a folded line answers nothing.
  const refusing = asks.filter((a) => a.untrusted && !a.folded);
  const distrusted = [...new Set(refusing.map((a) => a.machine))];
  // Everything above the cards that can move them: the notice, the close confirmation (open or not), the tools row and the trust callout.
  const closing = useCloseAsk();
  const canSearch = agent && (readingChat || !agent.closed && (agent.terminal === false || asChat && (!!chatSource || !source)));
  const small = useSmallPhone();
  const searchInTools = small && !!next && !!canSearch && !agent.closed;
  const compact = switchable || searchInTools;
  const search = canSearch && <button type="button" className="phone-iconbtn" data-phone-find="" aria-label={t('chat-find-open')}
    onClick={() => searchAsk.ask(agent.id)}><Icon name="search" className="size-4" /></button>;
  const guard = useAskGuard(asks, stale, [headerFacts(agent), !!next, searchInTools, high, !!role, !!(doing || inTurn), notice ?? '', !!agent?.closed, !!agent && closing?.id === agent.id && closing.where === 'pane', changed > 0 && !!loadDiff, !!files, distrusted]);
  const initial = useContext(InitialConnection);
  const suggestions = onPreview && agent && !agent.closed ? previewNoticeOf(previews?.state, agent.id) : [];
  const previewLabel = suggestions[0] ? t('preview-panel') + ' · ' + previewWords(suggestions[0], suggestions.length).announcement : t('preview-panel');
  // The bar steps back while the person writes: the screen above it gets its room, so the cards there move too.
  const writing = useWriting();
  useMovesCards(writing);
  const title = agent ? visible(agent.name) : t(initial ? 'layout-panel-agent' : 'focus-not-found');
  return (
    <PhoneShell label={title}
      dock={agent && dock && !agent.closed && !opened && <NeedsDock dock={dock} count={mine.length} machines={machines} stale={stale} brief={writing} untrusted={untrusted} onResolve={onResolve} onOpen={(id) => (id === agent.id ? unfold(mine[0]?.id, true) : onOpen(id))} />}
      top={<>
        <button type="button" className="phone-iconbtn" onClick={readingLast || readingChat ? () => setOutputFor(undefined) : onBack} aria-label={backLabel} title={backLabel}><Icon name="chevron" className="size-5 rotate-180 rtl:rotate-0" /></button>
        {agent && <StateAvatar agent={agent} size="s" say />}
        <h1 title={agent && [title, visible(agent.machine)].join(' · ')} className="phone-title min-w-0 flex-1" data-agent-title="">
          {agent ? <AgentHeadingName agent={agent} /> : title}
        </h1>
        {agent && <AgentLocation agent={agent} colour={projectColour(agent.projectId)} frame={agent.machineId ? frames?.get(agent.machineId) : undefined} />}
        {!searchInTools && search}
        {agent && <AgentQuotaButton agent={agent} timeline={{ fleet: agents, known: machines }}
          control={{ open: limitsFor === agent.id, setOpen: open => setLimitsFor(open ? agent.id : undefined) }}
          stale={stale || awayMachine?.online === false} cpuCount={machines.find(m => m.id === agent.machineId)?.machine?.cpuCount ?? 0} className="phone-iconbtn" />}
        {agent && <CloseAgentMenu agent={agent} first={[
          ...(!agent.closed ? previewItems(agent.id, previews?.state, previews?.actions, onPreview, node => machines.find(m => m.id === node)?.name ?? node, suggestions) : []),
          aboutItem(() => setAbout(agent.id)),
          ...(reset ? [{ id: 'plan-reset', label: t('reset-title'), under: reset.detail, icon: 'history' as const, run: () => setLimitsFor(agent.id) }] : []),
        ]} history={canSearch}
          {...(takesImages ? { images: () => imagePick.current?.click() } : {})}
          {...(!chatShown && showsUnread(agent) ? { mail: { id: 'unread', label: t('agent-unread', { count: agent.unreadMessages ?? 0 }), under: unreadWhy(agent), icon: 'chat' as const, run: () => { go(chatHash(agent.id)); } } } : {})} />}
        {/* t-12184: on a phone held upright (480 px and under) Next is its arrow and count, so the agent's name keeps its room; its
            words stay its name and tooltip, and it stays a finger wide. */}
        {next && <Button className="phone-next" onClick={() => onOpen(next)} aria-label={t('phone-next', { count: elsewhere.length })} title={t('phone-next', { count: elsewhere.length })}>
          <span aria-hidden className="max-[30rem]:hidden">{t('phone-next', { count: elsewhere.length })}</span>
          <span aria-hidden className="hidden items-center gap-0.5 max-[30rem]:inline-flex" data-phone-next-count><Icon name="chevron" className="size-3 rtl:rotate-180" />{elsewhere.length}</span>
        </Button>}
      </>}>
      {notice && <div className="phone-notice"><Callout tone="danger" icon="warn" title={notice} alert /></div>}
      {!agent ? <div className="grid justify-items-start gap-3 p-4">{!initial && <p className="m-0">{guest ? t('layout-gone-or-access') : title}</p>}<button type="button" className="button" onClick={onBack}>{t('phone-back')}</button></div> : <>
        {about === agent.id && <AboutAgent agent={agent} close={() => setAbout(undefined)} />}
        <div className="agent-phone-status @container" data-keeps-row={keepsRow ? '' : undefined}>
          {agent && status && <span className="phone-subtitle text-caption text-muted"
            data-reset-space={reset && !mine.length ? (high && role ? 'tight' : high || role ? 'shared' : 'free') : undefined}
            data-crowded={!keepsRow && high && role && (doing || inTurn) ? '' : undefined}>
            <span className="phone-identity flex min-w-0 items-center gap-2">
              <span className="flex items-center gap-2 @max-[15rem]:gap-1">
                {high && <>
                  <span className="@max-[15rem]:sr-only"><ContextHigh session={agent.session} /></span>
                  <span className="text-risk tabular-nums @min-[15rem]:hidden" aria-hidden="true"
                    title={t('context-high', { percent })}>{t('quota-percent', { percent })}</span>
                </>}
                {role && <RoleBadge {...role} fit={role.role === 'leader' && high ? 'row' : undefined} />}
              </span>
            </span>
            {/* A reading can arrive, expire or change width. Never let it move a request under a finger. More keeps it. */}
            {reset && !mine.length && <AgentResetTime reset={reset} />}
            {(doing || inTurn) && <PhoneActivity key={agent.id} doing={doing}
              whole={keepsRow && !mine.length ? { name: visible(agent.name), words: doing && doingOf(boards, 1000)(agent) } : undefined} />}
          </span>}
        </div>
        <HeaderWarnings restart={mine.length ? guard.restart : undefined} phone agent={agent} now={now} />
        <CloseConfirm agent={agent} where="pane" />
        {/* The picker the agent's ⋯ Send an image opens: outside the menu, so it is still there once the menu has closed. */}
        {takesImages && <input ref={imagePick} type="file" hidden multiple accept="image/png,image/jpeg,image/gif,image/webp" data-phone-image-pick
          onChange={(e) => { const picked = [...(e.currentTarget.files ?? [])]; e.currentTarget.value = ''; if (picked.length > 0) giveImages(agent.id, picked); }} />}
        {!agent.closed && (changed > 0 && loadDiff || files || switchable || boards || onClipboard || onPreview || searchInTools) && (
          // Beside the Terminal | Conversation switch the row stays one row on a phone: changes and files become icon buttons (the
          // changes' count kept), their words in the label and the tooltip.
          <div ref={compact ? fadeTools : undefined} className={`phone-tools${compact ? ' phone-tools--compact' : ''}`}>
            {searchInTools && search}
            {switchable && <TerminalChatSwitch view={asChat ? 'chat' : 'terminal'} onView={(v) => setChatFor(v === 'chat' ? agent.id : undefined)} />}
            {changed > 0 && loadDiff && (compact
              ? <Button size="sm" className="phone-tools__icon" aria-label={t('changes-files', { count: changed })} title={t('changes-files', { count: changed })} onClick={() => setShown('changes')}><Icon name="diff" className="size-4" />{changed}</Button>
              : <Button size="sm" onClick={() => setShown('changes')}><Icon name="diff" className="size-4" />{t('changes-files', { count: changed })}</Button>)}
            {files && (compact
              ? <Button size="sm" className="phone-tools__icon" aria-label={t('console-files')} title={t('console-files')} onClick={() => setShown('files')}><Icon name="files" className="size-4" /></Button>
              : <Button size="sm" onClick={() => setShown('files')}><Icon name="files" className="size-4" />{t('console-files')}</Button>)}
            {boards && <Button size="sm" className="phone-tools__icon" data-phone-tasks aria-label={openTasks ? t('agent-tasks-open', { count: openTasks }) : t('agent-tasks')} title={openTasks ? t('agent-tasks-open', { count: openTasks }) : t('agent-tasks')}
              onClick={() => setShown('tasks')}><Icon name="board" className="size-4" />{openTasks > 0 && <span aria-hidden className={`pane-head__count${taskNeeds ? ' pane-head__count--needs' : ''}`}>{openTasks}</span>}</Button>}
            {/* S7a (ADR-0024 Amendment C): Clipboard and Preview sit in an agent's screen, as icon buttons with their words as names. */}
            {onClipboard && <Button size="sm" className="phone-tools__icon" data-phone-clipboard aria-label={t('clipboard-tab')} title={t('clipboard-tab')} onClick={onClipboard}><Icon name="copy" className="size-4" /></Button>}
            {onPreview && <Button size="sm" className="phone-tools__icon" data-phone-preview aria-label={previewLabel} title={previewLabel} onClick={onPreview}>
              <Icon name="monitor" className="size-4" />
              {suggestions.length > 0 && <span className="ide-iconbtn__dot" aria-hidden />}
            </Button>}
          </div>
        )}
        {asks.length > 0 && <div className={`phone-asks${opened ? ' phone-asks--open' : ''}`}><TrustCallout machines={distrusted} nodes={[...new Set(refusing.map((a) => a.approval.node))]} />{asks.map((a) => <PhoneRequest key={a.approval.id} ask={a} guard={guard} onResolve={onResolve} onFold={folds ? (folded) => unfold(a.approval.id, !folded) : undefined} />)}</div>}
        {/* t-6496: how mail reaches it and what it may start without asking, as the full-size view shows them. Below the request cards, so a
            line that comes in later never moves an answer under a finger. */}
        <PhoneMail agent={agent} unread={chatShown} />
        {/* ADR-0196 (B): an address a program of the agent asked to open, as the full-size view says it. */}
        {!agent.closed && <OpenUrlNotice agentId={agent.id} agentName={visible(agent.name)} state={previews?.state} actions={previews?.actions} onPreview={onPreview} className="border-t phone-note" />}
        {/* ADR-0196 (D2): a real browser in the agent's tree on its machine, as the full-size view says it. */}
        {!agent.closed && <BrowserNotice agentId={agent.id} state={previews?.state} actions={previews?.actions}
          machineName={(node) => machines.find((m) => m.id === node)?.name ?? node}
          onPreview={onPreview} machineOnline={(node) => machines.find((m) => m.id === node)?.online !== false} className="border-t phone-note" />}
        {helperGrants && revokeGrant && !agent.closed && <div className="phone-helpers"><HelperGrants view={agent.id} list={() => helperGrants(agent)} revoke={(g) => revokeGrant(agent, g)} refresh={helpers} live={!stale && machines.find((m) => m.id === agent.machineId)?.online !== false} /></div>}
        {readingLast && source ? <div className="min-h-0 min-w-0 flex-1">
          <TerminalHistory key={agent.id} source={source} ended away={stale || awayMachine?.online === false ? agent.machine : undefined} />
        </div> : readingChat ? <div className="phone-pane" role="group" aria-label={t('chat-log')}>
          <PromptBox bar={false} stale={stale} machineAway={awayMachine?.online === false} key={agent.id} agent={agent} source={chatSource} send={sendPrompt} />
        </div> : agent.closed ? <div className="min-h-0 flex-1 overflow-y-auto"><ClosedSummary onConversation={canReadChat ? () => setOutputFor(agent.id) : undefined} onLastOutput={canReadLast ? () => setOutputFor(agent.id) : undefined} agent={agent} now={now} source={agent.terminal === false || agent.surfaceUnknown ? chatSource : undefined} onResume={resume && canResume(agent) ? (action) => resume(agent, action) : undefined} resuming={resuming === agent.id} resumeError={resumeError?.id === agent.id ? resumeError.code : undefined} onReview={loadDiff ? () => setShown('changes') : undefined} onFiles={files ? () => setShown('files') : undefined} onDismiss={() => { dismiss([agent.id]); onBack(); }} /></div>
          : <AskShownAbove.Provider value={shownAbove}><div className="phone-pane" role="group" aria-label={agent.terminal === false || asChat ? t('chat-log') : t('focus-terminal')}>
            <TerminalSurface key={agent.id} source={source} reading={asChat}>
          {agent.terminal === false ? <PromptBox bar={false} stale={stale} machineAway={awayMachine?.online === false} key={agent.id} agent={agent} source={chatSource} send={sendPrompt} choose={chooseOption} />
              : asChat && !chatSource && source ? <TerminalHistory key={agent.id} source={source} away={awayMachine?.online === false ? agent.machine : undefined} /> : asChat ? <PromptBox bar={false} stale={stale} machineAway={awayMachine?.online === false} key={`${agent.id}:chat`} agent={agent} source={chatSource} send={sendPrompt} /> : (
              <PartBoundary><Suspense fallback={<div className="terminal-host" aria-busy="true" />}>
                <TerminalView source={source ?? demo} watching={watching} label={`${t('focus-terminal')} · ${visible(agent.name)}`} dropMachine={source ? machineKey(agent) : undefined} agent={visible(agent.name)} places={typingPlaces(agent)} away={awayMachine?.online === false ? agent.machine : undefined} imageAgent={source ? agent : undefined} />
              </Suspense></PartBoundary>
            )}
          </TerminalSurface>
          </div></AskShownAbove.Provider>}
        {shown === 'changes' && loadDiff && <DiffDialog agent={agent} load={loadDiff} read={files?.read} onClose={() => setShown(undefined)} />}
        {shown === 'files' && files && <FilesDialog agent={agent} files={files} load={loadDiff} held={heldFiles(boards ?? [], agent)} onClose={() => setShown(undefined)} />}
        {shown === 'tasks' && boards && <PartBoundary><Suspense fallback={null}><AgentTasksDialog agent={agent} boards={boards} now={Date.now()} onClose={() => setShown(undefined)} /></Suspense></PartBoundary>}
      </>}
    </PhoneShell>
  );
}

// t-6496: "Can't receive mail" or "Wakes on mail" on a phone: the chip with its reason in words beside it, since a touch screen shows no
// tooltip. Nothing for any other reach. Above it the messages it has not read (t-14604), as a link to them, and why they wait: in the
// chat only. Over a terminal a line that comes and goes with mail would change its size, so there it is a row of the agent's ⋯.
const unreadWhy = (agent: AgentTileModel) => wakeDetails(agent) || t('agent-unread-explain', { count: agent.unreadMessages ?? 0 });
function PhoneMail({ agent, unread }: { agent: AgentTileModel; unread: boolean }) {
  const none = showsNoMail(agent);
  const count = agent.unreadMessages ?? 0;
  return <>
    {unread && showsUnread(agent) && <a className="phone-mail phone-mail--open" href={chatHash(agent.id)} data-phone-mail="unread" aria-describedby="phone-unread-open">
      <span className="ide-chip flex-none">{t('agent-unread', { count })}</span>
      <span className="min-w-0 flex-1 text-caption text-muted">{unreadWhy(agent)}</span>
      <span id="phone-unread-open" hidden>{t('agent-unread-open')}</span>
      <Icon name="chevron" className="size-4 flex-none text-muted rtl:rotate-180" />
    </a>}
    {(none || showsWakesOnMail(agent)) && <p className="phone-mail" data-phone-mail={none ? 'none' : 'resume'}>
      <span className="ide-chip flex-none">{t(none ? 'agent-no-mail' : 'agent-wakes-on-mail')}</span>
      <span className="min-w-0 text-caption text-muted">{none ? noMailWhy(agent) : t('agent-wakes-on-mail-explain')}</span>
    </p>}
  </>;
}

const AgentTasksDialog = lazyPart(() => import('../components/AgentTasks').then((m) => ({ default: m.AgentTasksDialog })));
