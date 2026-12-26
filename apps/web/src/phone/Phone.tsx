import { InitialConnection } from '../net/agentLife';
import { QuietNote, StateAvatar } from '../components/StateAvatar';
import { canResume } from '../components/EndedActions';
import { useResume } from '../components/useResume';
import { fadeTools } from '../components/kit/scrollFade';
import { TerminalSurface } from '../components/TerminalSurface';
import { GiveRefusedCards, useGiveNoticeCount } from '../components/GiveRefusedCard';
import { TerminalHistory } from '../components/TerminalHistory';
import { FleetMap } from '../components/FleetMap';
import { SegmentedControl } from '../components/kit/SegmentedControl';
import { PublicNames, PublicReach } from '../components/SignedIn';
import { shownState } from '../components/StateBadge';
import { BoardTaskNavigation, currentTaskTarget, type TaskContextActions } from '../components/boardTaskNavigation';
import { Suspense, createContext, useContext, useEffect, useId, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from 'react';
import { lazyPart, PartBoundary } from '../components/UpdatedNotice';
import type { ActionResult } from '../net/refusal';
import { SkipApproval } from '../components/SkipApproval';
import { approvalName } from '../net/approvalText';
import { t } from '../i18n';
import { endedWithError, interruptedNow, machineKey, type AgentTileModel, type ResumeAction } from '../model';
import { resumeReasonKey } from '../net/directory';
import { boardKey, diskAlerts, visible, type ApprovalModel, type MachineModel } from '../net/view';
import { DiskAlertsLine } from '../components/MachineGauges';
import { demoSource, type TerminalSource } from '../terminal/source';
import { PaneImagesContext, giveImages } from '../terminal/paneImages';
import type { ChatSource } from '../net/chat';
import { dismiss, dismissedIds, subscribeDismissed } from '../net/dismissed';
import type { UsageSummary } from '../net/usage';
import { Icon, type IconName } from '../components/Icon';
import { CloseAgentMenu, CloseConfirm } from '../components/CloseAgent';
import { contextPercent, CONTEXT_WARN_PERCENT } from '../components/sessionChoice';
import { ContextHigh } from '../components/SessionBar';
import { useCloseAsk } from '../net/closeAgent';
import { NoAskBadge } from '../components/NoAskBadge';
import { noMailWhy, showsNoMail, showsWakesOnMail } from '../components/NoMailChip';
import { HelperGrants, type HelperGrant } from '../components/HelperGrants';
import { PreviewNotice } from '../components/PreviewNotice';
import { OpenUrlNotice } from '../components/OpenUrlNotice';
import { BrowserNotice } from '../components/BrowserNotice';
import { FinishedMark } from '../components/FinishedMark';
import { showsUnread, wakeDetails } from '../components/UnreadChip';
import { AlwaysNote, AlwaysOnly, AsksLessChip, alwaysNoteId } from '../components/AllowAlways';
import { RunsInsideChip } from '../components/RunsInside';
import { ThemePicker } from '../components/ThemePicker';
import { WindowHeader } from '../shell/WindowButtons';
import { inDesktopApp } from '../net/desktopNotify';
import { IS_MAC } from '../keys/strokes';
import { TerminalChatSwitch } from '../components/TerminalChatSwitch';
import { PromptBox } from '../components/PromptBox';
import { foldProjectId, sameProject } from '../terminal/typingGrant';
import type { PromptSend } from '../components/chatActions';
import { ClosedSummary } from '../components/ClosedSummary';
import { DiffDialog } from '../components/DiffDialog';
import { FilesDialog } from '../components/FilesDialog';
import type { DiffSource } from '../net/diff';
import type { WorkspaceFiles } from '../net/files';
import { StartApproval, type StartChoice } from '../components/StartApproval';
import { PreviewPane } from '../components/PreviewPane';
import { kindOf } from '../components/AgentTile';
import { AskChoices, AskFiles, AskWords, CutNote, FullRequest, LeftOut, SaysNothing } from '../components/ApprovalCard';
import { AnswerButtons, ApprovalRequest, ASK_ICON, askKind, askTitle } from '../components/ApprovalRequest';
import { ApprovalTrustNotice } from '../components/TrustHint';
import { EditCounts, EditDiffView } from '../components/EditDiffView';
import { editDiff } from '../net/editDiff';
import { AgentAvatar, BrandMark, Button, Callout, DetailTabs, Pill, RoleBadge, StatusPill, Tag } from '../components/kit';
import { useAgentRoles } from '../components/useAgentRole';
import { ATTENTION_DWELL_MS } from '../net/attention';
import { requestShown, useAnswerGuard, type AnswerGuard } from '../components/useAnswerGuard';
import { markOffersListed, moreOfferKey, useMoreNews } from './moreNews';
import { MORE_ROWS } from '../net/openUrl';
import { PHONE_AGENTS, PHONE_DETAILS, PHONE_MORE, PHONE_OFFICE, PHONE_QUERY, agentHash, byMachine, chatHash, phoneProjectHash, dockOf, needsYou, type Dock, type NeedsItem, type PhoneDetailsTab } from './nav';
import type { OfficeState } from '../office/Office';
import type { PanelSources } from '../layout/panels';
import { AgentQuotaButton } from '../components/Quota';
import { Details } from '../components/Inspector';
import { PhoneChat, usePhoneChatTitle } from './PhoneChat';
import { changedFolders } from '../net/paneTools';
import { PhoneUsage, usePlanFact } from '../shell/places/usage';
import type { PreviewActions, PreviewState } from '../layout/panels';
import type { BoardModel, MessageModel } from '../net/view';
import { heldFiles } from '../net/fileview';
import { askLine, decidableInline, emptyKind } from '../net/fleet';
import { detailText, readDetail } from '../net/tool';
import { AskTimes } from '../components/AskTimes';
import { FleetEmpty } from '../components/FleetConsole';
import { PairCards, PairRecentList, PairWindowControl, type PairingUi } from '../components/Pairing';
import { modelWords } from '../components/ModelChip';
import { SafeModeNote } from '../plugins/PluginsDialog';
import { SAFE } from '../plugins/safe';
import { typingPlaces } from '../terminal/typingChoice';
import { agentDoing } from '../office/model';
import { activityText } from '../net/activityText';
import { Explorer } from '../components/Explorer';
import { BoardProjectPage } from '../shell/boardProject';
import { PhoneBoardShow } from './PhoneBoardShow';
import { projectTabWord, useProjectTabs } from '../shell/projectViews';
import { ProjectOverview } from '../shell/projectOverview';
import { changesForProject } from '../shell/places';
import type { BoardPage } from '../shell/projectPage';
import { BoardColumns } from '../components/BoardView';
import { projectSpread } from '../net/fleet';
import { saveGroupBy, useGroupBy } from '../net/fleetPrefs';
import { isProjectRemoved, putBackProject, useProjectList } from '../net/projectList';
import './phone.css';

const TerminalView = lazyPart(() => import('../terminal/TerminalView').then((m) => ({ default: m.TerminalView })));

const subscribePhone = (cb: () => void) => { const m = typeof window !== 'undefined' ? window.matchMedia?.(PHONE_QUERY) : undefined; m?.addEventListener?.('change', cb); return () => m?.removeEventListener?.('change', cb); };
const isPhone = () => typeof window !== 'undefined' && !!window.matchMedia?.(PHONE_QUERY).matches;
export const usePhone = () => useSyncExternalStore(subscribePhone, isPhone, () => false);

type Resolve = (approval: ApprovalModel, approved: boolean, choice?: StartChoice, always?: boolean) => unknown;

// The visible part of the page: with the touch keyboard open it is shorter than the window (iOS does not resize the page), and the
// bars must stay on screen above the keyboard.
function useVisibleHeight(enabled = true): { height?: number; top?: number } {
  const [box, setBox] = useState<{ height?: number; top?: number }>({});
  useEffect(() => {
    const vv = window.visualViewport;
    if (!enabled || !vv) return;
    const on = () => setBox({ height: vv.height, top: vv.offsetTop });
    on();
    vv.addEventListener('resize', on);
    vv.addEventListener('scroll', on);
    return () => { vv.removeEventListener('resize', on); vv.removeEventListener('scroll', on); };
  }, [enabled]);
  return box;
}

// ADR-0048 Amendment D: in the Mac desktop app the window's title bar is drawn over the page, so a window made as narrow as a phone
// has its top bar as the title bar: the bar keeps clear of the window's buttons (phone.css) and moves the window from anywhere but its
// controls (`deep`: the app's drag script leaves buttons, links and focusable chips to their own clicks). A browser has no such script.
const topDrag = (): { 'data-tauri-drag-region'?: 'deep' } => (IS_MAC && inDesktopApp() ? { 'data-tauri-drag-region': 'deep' } : {});

// A place change replaces the page, while the five links stay mounted in their original Tab order.
export const InPhonePlaces = createContext(false);

// Both phone frames put the same connection row immediately below their title bar.
export const PhoneLinkRow = createContext<ReactNode>(null);

export function PhonePlaces({ current, needs, children, link = 'live', cached, onRetry }: {
  current?: PhoneTab | 'more'; needs: number; children: ReactNode;
  link?: 'live' | 'connecting' | 'offline'; cached?: boolean; onRetry?: () => void;
}) {
  // Keep the frame even without a bar. A chat room and its list share state, as do the phone and wide Machines pages.
  const machines = current === 'machines';
  const { height, top } = useVisibleHeight(!!current && !machines);
  // Keep the first connection visible. Once a snapshot exists, a brief reconnect (often on unlock)
  // should not move the page. A retry alternates offline and connecting within the same interruption.
  const interrupted = !!cached && link !== 'live';
  const [prolonged, setProlonged] = useState(false);
  useEffect(() => {
    if (!interrupted) { setProlonged(false); return; }
    const timer = window.setTimeout(() => setProlonged(true), 2000);
    return () => window.clearTimeout(timer);
  }, [interrupted]);
  const warning = link === 'live' || (interrupted && !prolonged) ? null : <div role="status" className="phone-link">
    <span className="min-w-0 flex-1">{t(link === 'connecting' ? 'link-connecting' : cached ? 'fleet-offline-stale' : 'link-offline')}</span>
    {link === 'offline' && onRetry && <Button size="sm" onClick={onRetry}>{t('link-retry')}</Button>}
  </div>;
  return <InPhonePlaces.Provider value={!!current}><PhoneLinkRow.Provider value={warning}>
    <div className={!current ? 'contents' : machines ? 'page-frame min-h-screen bg-surface-0 page-frame--phone' : 'phone'}
      style={current && !machines && height ? { height, top } : undefined}>
      {children}
      {current && <div className={machines ? 'page-frame__phonenav' : 'phone__foot'}>
        <nav className="phone__bottom" aria-label={t('phone-nav')}>
          <PhoneBar current={current === 'more' ? undefined : current} needs={needs} />
        </nav>
      </div>}
    </div>
  </PhoneLinkRow.Provider></InPhonePlaces.Provider>;
}

function PhoneShell({ top, bottom, dock, children, label, waitForView }: { waitForView?: boolean; top: ReactNode; bottom?: ReactNode; dock?: ReactNode; children: ReactNode; label: string }) {
  const initial = useContext(InitialConnection);
  const inPlaces = useContext(InPhonePlaces);
  const { height, top: offset } = useVisibleHeight(!inPlaces);
  // Only an agent screen has a dock. It has no place bar and keeps its own footer.
  return (
    <div className={inPlaces ? 'contents' : 'phone'} style={!inPlaces && height ? { height, top: offset } : undefined}>
      <WindowHeader className="phone__top" data-tip-below="" {...topDrag()}>{top}</WindowHeader>
      <div data-phone-update-slot="" />
      <main className="phone__main" aria-label={label}>{useContext(PhoneLinkRow)}<PublicReach variant="row" />
        {/* Safe mode's note, in the flow at the top: floating at the bottom it lay over the cards' buttons and the bar (t-395). */}
        {SAFE && <div className="border-b border-line bg-surface-1 px-3 py-1.5 text-xs text-muted"><SafeModeNote bar /></div>}
        {!(waitForView && initial) && children}</main>
      {!inPlaces && (dock || bottom) && <div className="phone__foot">
        {dock}
        {bottom && <nav className="phone__bottom" aria-label={t('phone-nav')}>{bottom}</nav>}
      </div>}
    </div>
  );
}

function NavButton({ icon, label, onClick, href, primary }: { icon: IconName; label: string; onClick?: () => void; href?: string; primary?: boolean }) {
  const body = <><Icon name={icon} className="size-5" /><span className="truncate">{label}</span></>;
  const cls = `phone__nav${primary ? ' phone__nav--primary' : ''}`;
  return href ? <a className={cls} href={href}>{body}</a> : <button type="button" className={cls} onClick={onClick} disabled={!onClick}>{body}</button>;
}

// T44 on the phone (#1048 item 4): its list of requests and its bar for what needs you are surfaces like Home's queue and the side panel,
// with the same guard (`useAnswerGuard`) and the window's holds. Allow and Deny do nothing for a short dwell after anything the surface
// shows changed, after the person came back and after the link came back; a request is answered once on every surface (held while it
// goes, "Answer sent" once it went, answerable again after a fresh dwell when it failed); nothing is sent while the link is down. A start
// goes through the same guard; a switch keeps its own guards (its Allow dwell, its one-click lock, its Deny always available).
// What a list of request cards draws, for its guard's layout: a change in any of it can move a card or a button.
// `machine`: the machine's name as the card draws it (the agent's, else the request's, else the machine list's).
// `folded`: drawn as one line (an agent's screen while the bar at the bottom holds a request); a fold or an unfold moves the buttons,
// so it is part of what the guard watches and the dwell starts again with it.
// `short` (t-4419): a request with something to read, drawn as its ask line until Review unfolds it in place.
type PhoneAsk = { approval: ApprovalModel; agent?: AgentTileModel; machine: string; docked: boolean; folded?: boolean; short?: boolean };
const asksShown = (asks: readonly PhoneAsk[], status: (id: string) => string, around: unknown) =>
  JSON.stringify([around, asks.map((a) => [...requestShown(a.approval, a.agent), a.machine, a.docked, !!a.folded, !!a.short, status(a.approval.id)])]);

// One request in the phone's list: the one request component in its row density (redesign PR 13), with the text across the card and the
// buttons under it, each as wide as it can be. The ask is whole: the action as one chip and the agent's full detail, any hidden character
// written out (what you allow is what you see). A plain request the bar answers says so instead of repeating the buttons; a request to start
// an agent and a switch are read whole in their own cards (they carry a folder, a prompt, settings) and never answered from the bar.
// `onFold`: on an agent's screen, a request folds and unfolds in place (visual pass 2026-11, finding 16). Folded it is one line, the ask's
// title and nothing to answer with: Deny and Allow are only ever beside the ask read whole.
// `onRead` (t-4419, the round 4 close audit's gap 3): a short card (`ask.short`) is the ask as one line, with an edit's counts and how long
// it waited, then Review and Deny. Review unfolds it whole in place, and only then is Allow beside it (the dwell restarts on the unfold).
function PhoneRequest({ ask, guard, onResolve, onOpen, onFold, onRead }: { ask: PhoneAsk; guard: AnswerGuard; onResolve?: Resolve; onOpen?: () => void; onFold?: (folded: boolean) => void; onRead?: () => void }) {
  const { approval: x, agent, machine, docked } = ask;
  if (ask.folded && onFold) {
    const title = askTitle(x, visible(agent?.name || approvalName(x)));
    return <div id={`phone-ask-${x.id}`} tabIndex={-1} className="phone-fold kit-tone-needs">
      <button type="button" className="phone-fold__btn" aria-expanded={false} onClick={() => onFold(false)}>
        <span aria-hidden className="phone-fold__chip"><Icon name={ASK_ICON[askKind(x)]} className="size-4" /></span>
        <span className="min-w-0 flex-1 truncate">{title}</span>
        <Icon name="chevronDown" className="size-4 flex-none text-muted" />
      </button>
    </div>;
  }
  const fold = onFold && <button type="button" className="phone-iconbtn phone-req__open" aria-expanded onClick={() => onFold(true)} aria-label={t('phone-ask-fold')} title={t('phone-ask-fold')}><Icon name="chevronDown" className="size-4 rotate-180" /></button>;
  const send = (go: () => unknown) => guard.answer(x.id, go);
  const stale = guard.stale;
  const staleWhy = stale && <p className="phone-card__why m-0">{t('fleet-stale-no-answer')}</p>;
  if (x.start) return <div id={`phone-ask-${x.id}`} tabIndex={-1} className="phone-card phone-card--slab">{fold && <div className="phone-fold__back">{fold}</div>}<StartApproval approval={x} start={x.start} busy={!guard.canAnswer(x.id)} onResolve={onResolve ? (ok, choice) => send(() => onResolve(x, ok, choice)) : undefined} />{onResolve && staleWhy}</div>;
  // ADR-0090 Amendment A: a switch to a mode that skips permissions is read in the node's own rendering, never as raw text. Its answer
  // returns how it went, so the window's holds free it again when it failed.
  if (x.skip || x.skipUnknown) return <div id={`phone-ask-${x.id}`} tabIndex={-1} className="phone-card phone-card--slab">{fold && <div className="phone-fold__back">{fold}</div>}<SkipApproval approval={x} busy={stale} onResolve={onResolve ? (ok) => onResolve(x, ok) : undefined} />{onResolve && staleWhy}</div>;
  const name = agent?.name || approvalName(x);
  const shownName = visible(name);
  const why = `phone-why-${x.id}`;
  const sent = guard.status(x.id) === 'sent';
  const off = { disabled: stale, 'aria-disabled': !guard.canAnswer(x.id) || undefined, 'aria-describedby': stale ? why : undefined };
  // Pure and bounded (EDIT_LINE_LIMIT); after the early returns above, so not a hook.
  const diff = askKind(x) === 'edit' && x.detail ? editDiff(x.detail) : undefined;
  const plan = !diff && x.detail ? readDetail(x.detail).plan : undefined;
  // One inline line, "laptop · asked 8 min ago" (t-4479: as Needs you says it): the separator is text, drawn only when both parts are (t-4419's line had the title's flex gap
  // and a CSS dot after the machine, and a dot after an empty machine).
  const m = machine.trim();
  const where = <span className="phone-req__where">{m && <bdi>{visible(m)}</bdi>}<AskTimes approval={x} className="phone-req__times" lead={m ? ' · ' : undefined} asked /></span>;
  if (ask.short && onRead) {
    return (
      <div id={`phone-ask-${x.id}`} tabIndex={-1} className="phone-req phone-req--short">
        <ApprovalRequest density="row" stacked icon={ASK_ICON[askKind(x)]}
          avatar={<AgentAvatar accent={agent?.accent || 'var(--agent-slate)'} kind={kindOf({ kind: agent?.kind, name })} size="s" />}
          title={askTitle(x, shownName)} where={where}
          actions={<>
            <Button variant="primary" aria-expanded={false} aria-controls={`phone-ask-${x.id}`} onClick={onRead}>{t('attention-review')}</Button>
            {onResolve && !docked && !sent && <Button {...off} aria-label={t('fleet-deny-for', { name: shownName })} onClick={() => send(() => onResolve(x, false))}>{t('approval-deny')}</Button>}
          </>}
          foot={onResolve && (stale || sent) ? <>
            {stale && <p id={why} className="phone-card__why m-0">{t('fleet-stale-no-answer')}</p>}
            {sent && <p role="status" className="phone-card__why m-0">{t('approval-sent')}</p>}
          </> : undefined}>
          <p className="approval-req__what phone-req__line" data-ask-line="">
            <span className="approval-req__cmd" dir="auto">{visible(x.detail ? `${x.action} · ${detailText(x.detail)}` : x.action)}</span>
            {diff && <EditCounts diff={diff} />}
          </p>
        </ApprovalRequest>
      </div>
    );
  }
  return (
    <div id={`phone-ask-${x.id}`} tabIndex={-1} className="phone-req">
      <ApprovalRequest density="row" stacked icon={ASK_ICON[askKind(x)]}
        avatar={<AgentAvatar accent={agent?.accent || 'var(--agent-slate)'} kind={kindOf({ kind: agent?.kind, name })} size="s" />}
        title={askTitle(x, shownName)} where={where}
        titleEnd={fold || onOpen && <button type="button" className="phone-iconbtn phone-req__open" onClick={onOpen} aria-label={t('approval-open-agent', { name: shownName })} title={t('approval-open-agent', { name: shownName })}><Icon name="chevron" className="size-4 rtl:rotate-180" /></button>}
        actions={onResolve && !docked && <AnswerButtons approval={x} off={off} alwaysNote={alwaysNoteId(x, 'phone')}
          onDeny={() => send(() => onResolve(x, false))} onAllow={() => send(() => onResolve(x, true))} onAlways={() => send(() => onResolve(x, true, undefined, true))} />}
        foot={onResolve && (docked || x.always || stale || sent) ? <>
          {docked && <p className="phone-card__why m-0">{t('phone-answer-below')}</p>}
          {!docked && x.always && <AlwaysNote approval={x} surface="phone" />}
          {/* A docked card's reason is the bar's, beside its disabled buttons. */}
          {stale && !docked && <p id={why} className="phone-card__why m-0">{t('fleet-stale-no-answer')}</p>}
          {sent && <p role="status" className="phone-card__why m-0">{t('approval-sent')}</p>}
        </> : undefined}>
        {plan ? <AskWords approval={x} /> : <p className="approval-req__what"><span className="approval-req__cmd" dir="auto">{visible(x.action)}</span></p>}
        {/* t-4362 (a)'s follow-up: an edit whose input reads whole as a known shape is drawn as its lines, as Needs you's frame does
            (`editDiff` of the request's own input only), with the input as it came one tap away; anything else is the input as it came. */}
        {diff ? <>
          <EditDiffView diff={diff} />
          <details className="phone-card__full"><summary>{t('approval-full-request')}</summary><pre className="phone-card__detail">{visible(x.detail)}</pre></details>
        </> : plan ? <><LeftOut detail={x.detail} /><FullRequest detail={x.detail} /></>
          : x.detail && <pre className="phone-card__detail">{visible(x.detail)}</pre>}
        <CutNote approval={x} />
        <SaysNothing approval={x} />
        {x.detail && !diff && <AskFiles detail={x.detail} />}
        {x.detail && !diff && <AskChoices detail={x.detail} answers={!!onResolve} />}
        {/* ADR-0101: "Allow always" only when the request offers it; in the place of Allow (the primary) when it offers nothing else. */}
        {!docked && <AlwaysOnly approval={x} className="mt-1" />}
        {onResolve && <ApprovalTrustNotice approvalId={x.id} />}
      </ApprovalRequest>
    </div>
  );
}

// The phone's request cards for one screen, under one guard (one dwell for the list, the window's holds). `around`: whatever above the
// cards can move them (a notice, the trust callout, the link row), so a change there restarts the dwell too.
function useAskGuard(asks: readonly PhoneAsk[], stale: boolean, around: unknown): AnswerGuard {
  return useAnswerGuard(asks.map((a) => a.approval.id), (status) => asksShown(asks, status, around), stale);
}

// The machines that have said they do not trust this device, among those that ask (ADR-0061), named once at the top of the list instead
// of on every card; the machine still decides either way.
function TrustCallout({ machines }: { machines: readonly string[] }) {
  if (machines.length === 0) return null;
  const list = new Intl.ListFormat(document.documentElement.lang || undefined, { type: 'conjunction' }).format(machines.map(visible));
  return (
    <Callout tone="info" icon="lock" title={t('phone-untrusted-title')}>
      <p className="m-0">{t('phone-untrusted-machines', { machines: list, count: machines.length })}</p>
      {/* t-5395: one button across the card, as the request cards' answers below it, not a small box beside them. */}
      <a className="kit-btn mt-2 w-full justify-center" href="#/device">{t('device-link')}</a>
    </Callout>
  );
}

const bring = (id: string) => document.getElementById(id)?.scrollIntoView?.({ block: 'center', behavior: 'smooth' });

// How long a newly shown request keeps Allow and Deny off: the window's one dwell (T44), as every other surface.
export const DOCK_DWELL_MS = ATTENTION_DWELL_MS;

// What needs you, reachable with one thumb at the bottom of the screen (above the bar on the list). A plain yes or no that is short
// enough to be read whole here (the fleet console's rule, `decidableInline`) has Deny and Allow; anything else has one button that brings
// its full card into view or opens the agent that asks. The bar is a surface of its own under the shared guard (its dwell restarts with
// anything it shows, its answers are held with the window), and it answers one request at a time: while its answer goes, the next request
// it shows waits for it. Off with its reason while the link is down; the same signing answers.
function NeedsDock({ dock, count, machines, stale, onResolve, onOpen }: { dock: Dock; count: number; machines: readonly MachineModel[]; stale: boolean; onResolve?: Resolve; onOpen: (id: string) => void }) {
  const x = dock.kind === 'answer' ? dock.approval : undefined;
  const id = x?.id;
  const who = dock.kind === 'answer' || dock.kind === 'review' ? (dock.agent?.name ?? approvalName(dock.approval)) : dock.kind === 'agent' ? dock.agent.name : t('pair-section', { count: dock.count });
  const where = dock.kind === 'answer' || dock.kind === 'review' ? (dock.agent?.machine || machineName(machines, dock.approval.node)) : dock.kind === 'agent' ? dock.agent.machine : '';
  const line = dock.kind === 'answer' ? askLine(dock.approval.action, dock.approval.detail) : '';
  const guard = useAnswerGuard(id ? [id] : [], (status) => JSON.stringify([dock.kind, id ?? '', who, where, line, id ? status(id) : '']), stale);
  // One at a time: set at once by the press that sent (a ref, so two presses in one batch see it), cleared when that answer settles.
  const going = useRef(false);
  const [busy, setBusy] = useState(false);
  const answer = (ok: boolean) => {
    if (!x || !onResolve || going.current) return;
    guard.answer(x.id, () => {
      going.current = true;
      setBusy(true);
      const done = () => { going.current = false; setBusy(false); };
      let r: unknown;
      try { r = onResolve(x, ok); } catch (e) { done(); throw e; }
      Promise.resolve(r).then(done, done);
      return r;
    });
  };
  // A new request is announced politely (not as an alert) and takes nothing from where the user is; but a focus that was on a button
  // of the request that went moves to the bar instead of falling to the page.
  const box = useRef<HTMLElement>(null);
  const had = useRef(false);
  const first = useRef(true);
  useEffect(() => {
    if (first.current) { first.current = false; return; }
    if (had.current) box.current?.focus();
  }, [id, dock.kind]);
  const why = 'phone-dock-why';
  const sent = !!id && guard.status(id) === 'sent';
  const off = { disabled: stale || !onResolve, 'aria-disabled': busy || !(id && guard.canAnswer(id)) || undefined, 'aria-describedby': stale ? why : undefined };
  return (
    <section ref={box} tabIndex={-1} role="status" aria-live="polite" aria-atomic="true" className="phone-dock" aria-label={t('phone-needs', { count })}
      onFocus={() => { had.current = true; }} onBlur={(e) => { if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget as Node)) had.current = false; }}>
      <div className="phone-dock__head">
        <span className="phone-dock__title">{t('attention-title')}<Pill tone="needs"><span className="sr-only">· </span>{count}</Pill></span>
        {/* The request the bar answers says who and where in its own card; anything else says it here. */}
        {dock.kind !== 'answer' && <span className="min-w-0 flex-1 truncate text-caption text-muted">{visible(who)}{where ? ` · ${visible(where)}` : ''}</span>}
      </div>
      {/* The one request component in its row density, stacked (redesign PR 13): the ask whole, then Deny and Allow, 52 px. */}
      {dock.kind === 'answer' && <ApprovalRequest density="row" stacked className="phone-dock__req" icon={ASK_ICON[askKind(dock.approval)]}
        avatar={<AgentAvatar accent={dock.agent?.accent || 'var(--agent-slate)'} kind={kindOf({ kind: dock.agent?.kind, name: who })} size="s" />}
        title={askTitle(dock.approval, visible(who))} where={where ? <bdi>{visible(where)}</bdi> : undefined}
        actions={onResolve && <AnswerButtons approval={dock.approval} off={off} onDeny={() => answer(false)} onAllow={() => answer(true)} />}
        foot={!onResolve
          // ADR-0106: a viewer's bar shows the request with no answers (the hub would refuse them), and says why.
          ? <p className="phone-card__why m-0" data-watching>{t('approval-watching')}</p>
          : stale || sent ? <>
            {stale && <p id={why} className="phone-card__why m-0">{t('fleet-stale-no-answer')}</p>}
            {sent && <p className="phone-card__why m-0">{t('approval-sent')}</p>}
          </> : undefined}>
        <p className="approval-req__what"><span className="approval-req__cmd" dir="auto">{visible(line)}</span></p>
        {onResolve && <ApprovalTrustNotice approvalId={dock.approval.id} />}
      </ApprovalRequest>}
      {dock.kind === 'review' && <Button className="phone-dock__btn" onClick={() => (dock.agent ? onOpen(dock.agent.id) : bring(`phone-ask-${dock.approval.id}`))}>{t('fleet-review')}</Button>}
      {dock.kind === 'agent' && <Button className="phone-dock__btn" onClick={() => onOpen(dock.agent.id)}>{t('action-open')}</Button>}
      {dock.kind === 'pair' && <Button className="phone-dock__btn" onClick={() => bring('phone-pair')}>{t('fleet-review')}</Button>}
    </section>
  );
}

// ADR-0161: what an agent is doing now, in one line, as the window's Agents list and desk tags say it. Only while it runs and works
// (`activity` is set only then, net/view.ts), and only while it holds no claimed board task: the window says the task there instead.
export function doingOf(boards: readonly BoardModel[] | undefined, max = 48): (a: AgentTileModel) => string | undefined {
  const tasksOf = new Map((boards ?? []).filter((board) => !board.writer).map((board) => [foldProjectId(board.projectId), board.tasks]));
  return (a) => {
    if (!a.activity || a.closed) return undefined;
    // Without a tile, agentDoing says only the claimed task it holds.
    if (agentDoing(a, (a.projectId && tasksOf.get(foldProjectId(a.projectId))) || [], undefined, max)) return undefined;
    return activityText(a.activity, max);
  };
}

// t-14016: an agent its machine's restart interrupted, on Home: its row opens it as any row; beside it the wide list's one action, Resume
// or Start again. A process from before the restart that still runs gets no action here: Stop it is on the agent's page, not one tap
// away in a list.
function InterruptedRow({ agent: a, onOpen, resume, resuming, error }: { agent: AgentTileModel; onOpen: (id: string) => void;
  resume?: (agent: AgentTileModel, action: ResumeAction) => void; resuming: boolean; error?: string }) {
  const action = a.interrupted?.stillRunning ? undefined : a.interrupted?.resumable ? 'resume' : 'again';
  // t-14016: under its heading the row says no state (the heading does; a reader still hears it) and no chevron, so the whole name
  // fits beside the button at 320 px; the button keeps its place inside the card's padding.
  return <li>
    <div className="flex items-center gap-2 pe-3">
      <AgentRowButton agent={a} onOpen={onOpen} interrupted />
      {resume && action && <button type="button" className="button flex-none" disabled={resuming} onClick={() => resume(a, action)} data-phone-resume>
        {t(action === 'resume' ? 'action-resume' : 'action-start-again')}
      </button>}
    </div>
    {a.interrupted?.reasonKey && <p className="m-0 px-3 pb-2 text-caption text-muted wrap-anywhere" data-interruption-reason="">{t(a.interrupted.reasonKey)}</p>}
    {error && <p role="alert" className="m-0 px-1 text-caption text-danger">{t(resumeReasonKey(error))}</p>}
  </li>;
}

// One agent in a list: its avatar (who it is), its name and where it works, what it is doing now (ADR-0161), then its state as a pill.
function AgentRow(props: { agent: AgentTileModel; doing?: string; onOpen: (id: string) => void }) {
  return <li><AgentRowButton {...props} /></li>;
}

function AgentRowButton({ agent: a, doing, onOpen, interrupted }: { agent: AgentTileModel; doing?: string; onOpen: (id: string) => void;
  interrupted?: boolean }) {
  const roles = useAgentRoles();
  return (
      <button type="button" className={`phone-row${a.closed ? ' phone-row--closed' : ''} min-w-0 flex-1`} onClick={() => onOpen(a.id)}>
        <StateAvatar agent={a} size="m" role={roles.get(a.id)} needsYou={a.state === 'needs-you' && !a.closed} />
        <span className="min-w-0 flex-1">
          {/* t-5806: its team role after the name, one letter (the word is its accessible name and tooltip); the name gives way first. */}
          <span className="flex min-w-0 items-center gap-1.5">
            <span className={`phone-row__name min-w-0 font-medium text-ink ${interrupted ? 'wrap-anywhere' : 'truncate'}`}>{visible(a.name)}</span>
            <RoleBadge {...roles.get(a.id)} compact />
          </span>
          {/* Line two: what it is doing now (ADR-0161), then where it works; the facts at its end are cut first, so the row stays one
              size. */}
          <span className="flex min-w-0 text-caption text-muted">
            {showsUnread(a) && <span className="me-1.5 flex-none text-ink" data-phone-unread>{t('agent-unread', { count: a.unreadMessages ?? 0 })}</span>}
            {doing && <span className="min-w-[5rem] max-w-[70%] shrink truncate text-ink" dir="auto" data-phone-doing>{visible(doing)}</span>}
            <span className={`${doing ? 'phone-doing ms-1.5 ' : ''}min-w-0 flex-1 truncate`}>{a.runsInside && !a.closed ? `${t('agent-runs-inside', { name: visible(a.runsInside.name) })} · ` : ''}{visible(a.project || a.workspace)}{a.branch ? ` · ${visible(a.branch)}` : ''}{modelWords(a) ? ` · ${modelWords(a)?.short}` : ''}</span>
          </span>
        </span>
        <NoAskBadge agent={a} />
        <AsksLessChip agent={a} />
        <FinishedMark agentId={a.id} />
        <QuietNote agent={a} className="flex-none text-caption text-muted" />
        {interrupted ? <span className="sr-only">{shownState(a).short}</span> : <>
          <StatusPill state={shownState(a).state} label={shownState(a).short} failed={endedWithError(a)} ringed />
          <Icon name="chevron" className="size-4 flex-none text-muted rtl:rotate-180" />
        </>}
      </button>
  );
}

export interface PhoneCommon {
  approvals: readonly ApprovalModel[];
  machines: readonly MachineModel[];
  // Left out in a viewer's window (ADR-0106): every request is shown read-only, with no answers.
  onResolve?: Resolve;
  // ADR-0061: whether a machine is known not to trust this browser's key yet (it reported whom it trusts, and not this one). Unknown
  // is not said: the machine decides either way.
  untrusted?: (node: string) => boolean;
  notice?: string;
  // ADR-0161: the project boards, so an agent's activity line shows only while it holds no claimed task. Absent: no task is known.
  boards?: readonly BoardModel[];
}

const machineName = (machines: readonly MachineModel[], id: string) => machines.find((m) => m.id === id)?.name || id;

// ADR-0024 Amendment C, S7a (t-11055): the phone's bottom bar is the six places' five: Home with the Needs you count (the one attention
// badge: principle 4, attention first and once; agent-272's read, F1: the other places carry no count), Agents, Projects, Team chat and
// Machines. Settings opens from Home's header, Start from Agents' header. The screen shown is marked (aria-current). Nothing is said at 0.
export type PhoneTab = 'home' | 'agents' | 'projects' | 'chat' | 'machines';
export function PhoneBar({ current, needs }: { current?: PhoneTab; needs: number }) {
  const tab = (id: PhoneTab, href: string, icon: IconName, label: string, count = 0) => (
    <a key={id} className="phone__nav" href={href} data-phone-tab={id} aria-current={current === id ? 'page' : undefined}
      aria-label={count > 0 ? t('phone-bar-home', { count }) : undefined}>
      <span className="relative inline-flex"><Icon name={icon} className="size-5" />{count > 0 ? <span aria-hidden className="phone__badge">{count}</span> : null}</span>
      <span className="truncate">{label}</span>
    </a>
  );
  return <>
    {tab('home', '#/', 'home', t('home-title'), needs)}
    {tab('agents', PHONE_AGENTS, 'agents', t('console-agents'))}
    {tab('projects', PHONE_DETAILS.board, 'board', t('shell-place-board'))}
    {tab('chat', PHONE_DETAILS.messages, 'chat', t('ide-tab-messages'))}
    {tab('machines', '#/machines', 'machine', t('shell-place-machines'))}
  </>;
}

// t-4421 (UI round 5, R5-4): More is a page, not a sheet over the bar. S7a (t-11055): the places it listed moved to the bar (Team chat,
// Machines), Home's header (Settings), Agents' header (Start) and an agent's screen (Clipboard, Preview); until their slices it keeps what
// has no place on the phone yet, reached from Home's header: Changes (S7b puts it in a project), Usage and the 3D Office (S7c puts them in
// Machines as Plans and Map) and Lock (S7d puts it in Settings, This window). Each with its live fact while there is one to say.
// t-11613 (the maintainer: nothing he used gets harder to reach): More is one tap from every place of the bar, the ⋯ in its header.
// t-11886: the window's dot and names (TopMore): a preview suggestion not shown yet, or an address an agent asked to open that More has not
// listed (phone/moreNews.ts), both counted as one name.
export function PhoneMoreLink() {
  const { newOffer, previewUnseen } = useMoreNews();
  const label = previewUnseen && newOffer ? t('shell-top-more-new-both') : previewUnseen ? t('shell-top-more-new-preview')
    : newOffer ? t('shell-top-more-new-open') : t('layout-more');
  return <a className="phone-iconbtn" href={PHONE_MORE} data-phone-more-link aria-label={label} title={label}>
    <Icon name="more" className="size-5" />
    {(previewUnseen || newOffer) && <span className="ide-iconbtn__dot" {...(previewUnseen ? { 'data-preview-unseen': '' } : {})} {...(newOffer ? { 'data-open-new': '' } : {})} aria-hidden />}
  </a>;
}

function PhoneMore({ agents, machines, onStart, onLock, onPreview, previewUnseen, onOpen }: {
  agents: readonly AgentTileModel[];
  machines: readonly MachineModel[];
  // t-11886: an offer's row brings its agent.
  onOpen?: (id: string) => void;
  onStart?: () => void;
  onLock?: () => void;
  onPreview?: () => void;
  // Whether the preview has something this person has not looked at yet (its notice's "new").
  previewUnseen?: boolean;
}) {
  const files = changedFolders(agents).reduce((n, a) => n + (a.filesChanged ?? 0), 0);
  const plan = usePlanFact({ fleet: agents, machines });
  // t-11886 (ADR-0196 (C), as the window's More ⋯): an agent that asked to open an address, newest first, MORE_ROWS of them and a row
  // counting the rest, which opens Agents. A row is the agent's name and its host; the sentence is its name. It brings the agent, whose
  // line has Open: More never opens an address. Seeing More lists them, so the ⋯ link's dot goes out while the rows stay.
  const { waiting } = useMoreNews();
  const offersHead = useId();
  useEffect(() => { markOffersListed(); }, [waiting]);
  const offerRows = waiting.slice(0, MORE_ROWS);
  const offersPast = waiting.length - offerRows.length;
  const offerRow = (o: (typeof waiting)[number]) => {
    const name = visible(agents.find((a) => a.id === o.agentId)?.name ?? o.agentId);
    const sentence = t('open-url-more-row', { agent: name, address: o.host });
    return <li key={moreOfferKey(o)}>
      <button type="button" className="phone-row" onClick={() => onOpen?.(o.agentId)} aria-label={sentence} title={sentence} data-more-row data-more-offer>
        <Icon name="globe" className="size-5 flex-none text-muted" />
        <span className="min-w-0 flex-1"><b className="block truncate font-medium text-ink"><bdi>{name}</bdi></b><span className="block truncate text-caption text-muted" data-more-fact><bdi>{o.host}</bdi></span></span>
        <Icon name="chevron" className="size-4 flex-none text-muted rtl:rotate-180" />
      </button>
    </li>;
  };
  const row = (icon: IconName, label: string, fact: string | undefined, to: string | (() => void)) => {
    const body = <>
      <Icon name={icon} className="size-5 flex-none text-muted" />
      <span className="min-w-0 flex-1"><b className="block truncate font-medium text-ink">{label}</b>{fact && <span className="block truncate text-caption text-muted" data-more-fact>{fact}</span>}</span>
      <Icon name="chevron" className="size-4 flex-none text-muted rtl:rotate-180" />
    </>;
    return <li key={label}>{typeof to === 'string'
      ? <a className="phone-row" href={to} data-more-row>{body}</a>
      : <button type="button" className="phone-row" onClick={to} data-more-row>{body}</button>}</li>;
  };
  // agent-272's M1: the offers are a list of their own under a heading, after the places, so an agent asking does not read as one more
  // place; Lock stays last. With no offer waiting, More is one list as before.
  const offered = offerRows.length > 0;
  const lock = onLock && row('lock', t('lock-now'), undefined, onLock);
  return <>
    <section className="phone-section" aria-label={t('layout-more')}>
      <ul className="phone-list" data-phone-more>
        {row('diff', t('ide-tab-changes'), files > 0 ? t('changes-files', { count: files }) : undefined, PHONE_DETAILS.changes)}
        {row('copy', t('clipboard-tab'), undefined, PHONE_DETAILS.clipboard)}
        {row('gauge', t('ide-tab-usage'), plan, PHONE_DETAILS.usage)}
        {row('map', t('shell-place-office'), undefined, PHONE_OFFICE)}
        {row('settings', t('device-link'), undefined, '#/device')}
        {onStart && row('plus', t('phone-start'), undefined, onStart)}
        {onPreview && row('monitor', t('preview-panel'), previewUnseen ? t('preview-suggestion-new') : undefined, onPreview)}
        {!offered && lock}
      </ul>
    </section>
    {offered && <section className="phone-section" aria-labelledby={offersHead}>
      <h2 id={offersHead} className="phone-section__title">{t('open-url-more-heading')}</h2>
      <ul className="phone-list" data-phone-more-offers>
        {offerRows.map(offerRow)}
        {offersPast > 0 && <li key="offers-rest"><a className="phone-row" href={PHONE_AGENTS} data-more-row data-more-offers-rest>
          <Icon name="agents" className="size-5 flex-none text-muted" />
          <span className="min-w-0 flex-1"><b className="block truncate font-medium text-ink">{t('open-url-more-rest', { count: offersPast })}</b></span>
          <Icon name="chevron" className="size-4 flex-none text-muted rtl:rotate-180" />
        </a></li>}
      </ul>
    </section>}
    {offered && lock && <section className="phone-section" aria-label={t('lock-now')}><ul className="phone-list">{lock}</ul></section>}
  </>;
}

// How many request cards Home shows before "Show N more" (t-11613, agent-272's decision B).
export const FOLD_ASKS = 3;

// The list screens (t-4269): Home is every request, as cards with their wide Allow (the first FOLD_ASKS, then "Show N more"), and every machine
// with its agents, and a low disk as one quiet line under them; Needs you (#/needs) is Home with every card unfolded; Agents lists the
// machines and their agents. No list repeats a request in a bar at the bottom (that bar stays on an agent's own screen). Tapping an agent opens it.
export function PhoneHome({ view: asked = 'home', agents, machines, approvals, onResolve, untrusted, notice, boards, link, onOpen, onStart, onCommand, onLock, onPreview, previewUnseen, start, pairing, guest, watching, onResume }: PhoneCommon & {
  /** t-14016: Resume or Start again from the list for an agent its machine's restart interrupted, as the wide window's list offers. */
  onResume?: (agent: AgentTileModel, action: ResumeAction) => Promise<string | undefined>;
  // t-4421: More is a list screen too, with the bar and no requests (S7a: reached from Home's header, so it has Back).
  view?: 'home' | 'needs' | 'agents' | 'more';
  agents: readonly AgentTileModel[];
  link: 'connecting' | 'live' | 'offline';
  onOpen: (id: string) => void;
  onStart?: () => void;
  onCommand?: () => void;
  onLock?: () => void;
  onPreview?: () => void;
  previewUnseen?: boolean;
  start?: ReactNode;
  // ADR-0065: machines asking to join, for an owner's session.
  pairing?: PairingUi;
  // The hub said this session is not the owner's: an empty window says no project is theirs yet (#904).
  guest?: boolean;
  watching?: boolean;
}) {
  // t-11613 (agent-272's decision B): Needs you is Home's list. Home lists every request card at its top, folded to the first
  // FOLD_ASKS with "Show N more" in place; #/needs stays an address and lands on Home with every card unfolded.
  const initial = useContext(InitialConnection);
  const needsAddress = asked === 'needs';
  const view = needsAddress ? 'home' : asked;
  // Unfolded once asked, and always on #/needs (the same Home stays drawn when the address changes to it).
  const [unfoldAsked, setUnfolded] = useState(false);
  const unfolded = unfoldAsked || needsAddress;
  const cleared = useSyncExternalStore(subscribeDismissed, dismissedIds, dismissedIds);
  // The public-address row above the cards moves them too (the ask guard below).
  const publicNames = useContext(PublicNames);
  const fleet = useMemo(() => agents.filter((a) => !(a.closed && cleared.has(a.id))), [agents, cleared]);
  const doing = useMemo(() => doingOf(boards), [boards]);
  const by = useGroupBy();
  const spread = useMemo(() => projectSpread(fleet), [fleet]);
  const needs = needsYou(approvals, fleet);
  const pairs = pairing?.cards.length ?? 0;
  // ADR-0155 Amendment B: gives that wait for the owner's OK to type, listed under the requests (so one appearing never moves them).
  const gives = useGiveNoticeCount();
  const groups = useMemo(() => byMachine(fleet, machines), [fleet, machines]);
  // t-14016: the same Resume as the agent's own page and the wide window's list (useResume, link-aware).
  const { resume, resuming, resumeError } = useResume(onResume, link !== 'live');
  const empty = emptyKind(link, fleet.length + approvals.length, machines.length);
  // ADR-0136: disks running low on online machines; on Home one quiet line under the agents (t-4269, as the window's Home).
  const disks = useMemo(() => diskAlerts(machines), [machines]);
  const stale = link !== 'live';
  const whereOf = (x: ApprovalModel, agent?: AgentTileModel) => agent?.machine || x.machineName || machineName(machines, x.node);
  // What this screen lists of what needs you: Home all of it (folded until "Show N more"), Agents and More none.
  const listed = view !== 'home' ? [] : unfolded ? needs : needs.slice(0, FOLD_ASKS);
  // t-4419: the requests unfolded by Review on this screen; any other request with something to read is short (a start or a switch has
  // its own card, read whole).
  const [reading, setReading] = useState<ReadonlySet<string>>(() => new Set());
  const shortAsk = (x: ApprovalModel) => !x.start && !x.skip && !x.skipUnknown && !decidableInline(x) && !reading.has(x.id);
  const asks = listed.flatMap((n): PhoneAsk[] => (n.kind === 'approval' ? [{ approval: n.approval, agent: n.agent, machine: whereOf(n.approval, n.agent), docked: false, short: shortAsk(n.approval) }] : []));
  const byId = new Map(asks.map((a) => [a.approval.id, a]));
  const distrusted = [...new Set(asks.filter((a) => untrusted?.(a.approval.node)).map((a) => a.machine))];
  const asksHere = view === 'home';
  const pairsHere = asksHere && pairing && pairs > 0;
  // Everything above the cards that can move them: the notice, the link row, requests to join, the trust callout, and the items listed
  // among the cards (on Home the one shown: a swap restarts the dwell).
  const guard = useAskGuard(asks, stale, [view, notice ?? '', link, pairsHere ? pairs : 0, pairing?.recent.length ?? 0, !!pairing?.window?.open, !!(pairing?.window?.open && pairing?.loopbackOnly === true), empty, distrusted,
    listed.map((n) => (n.kind === 'agent' ? n.agent.id : n.approval.id)), publicNames.join('\n')]);
  const title = t(view === 'agents' ? 'console-agents' : view === 'more' ? 'layout-more' : 'home-title');
  const rest = needs.length - listed.length;
  return (
    <PhoneShell label={title}
      top={<>
        {view === 'home' && <BrandMark size="m" />}
        {/* S7a: More and Needs you are reached from Home, so they lead back to it. */}
        {view === 'more' && <a className="phone-iconbtn" href="#/" aria-label={t('phone-back-home')} title={t('phone-back-home')}><Icon name="chevron" className="size-5 rotate-180 rtl:rotate-0" /></a>}
        <h1 className="phone-title">{title}</h1>
        {view === 'agents' && onStart && <button type="button" className="phone-iconbtn" onClick={onStart} aria-label={t('phone-start')} title={t('phone-start')}><Icon name="plus" className="size-5" /></button>}
        {/* t-4361: Search in the top bar as the frame has it. */}
        {onCommand && <button type="button" className="phone-iconbtn" onClick={onCommand} aria-label={t('phone-search')} title={t('phone-search')}><Icon name="search" className="size-5" /></button>}
        {/* S7a (ADR-0024 Amendment C): Home's header has Settings; every place of the bar has More (t-11613). */}
        {view === 'home' && <a className="phone-iconbtn" href="#/device" data-phone-settings aria-label={t('device-link')} title={t('device-link')}><Icon name="settings" className="size-5" /></a>}
        {view !== 'home' && <ThemePicker />}
        {/* agent-272's N1: ⋯ is last in every header, after the place's own actions. */}
        {(view === 'home' || view === 'agents') && <PhoneMoreLink />}
      </>}
      // agent-272's N3: More is opened from any place's ⋯, so it marks no place of the bar (a marked Home under it would mislead).
      bottom={<PhoneBar current={view === 'agents' ? 'agents' : view === 'more' ? undefined : 'home'} needs={needs.length + pairs + gives} />}>
      {notice && <div className="phone-notice"><Callout tone="danger" icon="warn" title={notice} alert /></div>}
      {pairsHere && <section id="phone-pair" className="phone-section" aria-label={t('attention-title')}>
        <h2 className="phone-section__title">{t('pair-section', { count: pairs })}</h2>
        <div className="grid gap-2"><PairCards ui={pairing} /></div>
      </section>}
      {empty && (view === 'home' || view === 'agents') && <FleetEmpty kind={empty} machines={machines} onStart={onStart ? () => onStart() : undefined} pairing={pairing && (empty === 'empty' || empty === 'first-run') && link === 'live' ? pairing : undefined} guest={guest} watching={watching} />}
      {pairing && asksHere && <div className="px-3"><PairRecentList recent={pairing.recent} /></div>}
      {pairing?.window?.open && !empty && asksHere && <div className="px-3"><PairWindowControl ui={pairing} /></div>}
      {listed.length > 0 && <section className="phone-section" aria-label={t('attention-title')} data-phone-needs>
        {/* t-4479 (the round 5 close audit, gap 5): no heading over the requests, on Home as on their own screen; the card starts the
            list, the bottom bar has the count, and "N more in Needs you" follows. The section keeps the name for a screen reader. */}
        <TrustCallout machines={distrusted} />
        <div className="grid gap-2">
          {listed.map((n) => n.kind === 'approval'
            // `byId` is built from these same items, so every request listed here is in it.
            ? <PhoneRequest key={n.approval.id} ask={byId.get(n.approval.id)!} guard={guard}
              onResolve={onResolve} onOpen={n.agent ? () => onOpen(n.approval.agentId) : undefined}
              onRead={() => setReading((cur) => new Set(cur).add(n.approval.id))} />
            : <ul key={n.agent.id} className="phone-list phone-list--needs"><AgentRow agent={n.agent} doing={doing(n.agent)} onOpen={onOpen} /></ul>)}
        </div>
        {rest > 0 && <button type="button" className="phone-more" data-phone-needs-unfold onClick={() => setUnfolded(true)}>{t('phone-needs-show-more', { count: rest })}</button>}
      </section>}
      {asksHere && gives > 0 && <section className="phone-section" aria-label={t('attention-title')}><div className="grid gap-2"><GiveRefusedCards /></div></section>}
      {!initial && needsAddress && needs.length === 0 && pairs === 0 && gives === 0 && <p className="muted m-0 p-4" data-phone-needs>{t('attention-empty')}</p>}
      {/* t-4361: Agents is the window's agent list (its filter, the four groupings and its short rows); Home keeps the machines. */}
      {view === 'agents' && !empty && <div className="phone-agents"><Explorer embedded sheet stale={link !== 'live'} by={by} onBy={saveGroupBy} spread={spread} fleet={fleet} machines={machines} open={[]}
        projects={[]} project="" onProject={() => {}} onToggle={onOpen} onCollapse={() => {}} onDismiss={(ids) => dismiss(ids)} watching={watching} doingOf={doing}
        onResume={resume} resuming={resuming} resumeError={resumeError} /></div>}
      {view === 'more' && <PhoneMore agents={fleet} machines={machines} onStart={onStart} onLock={onLock} onPreview={onPreview} previewUnseen={previewUnseen} onOpen={onOpen} />}
      {view === 'home' && groups.length === 0 && !empty && <p className="muted m-0 p-4">{t('ide-welcome-none')}</p>}
      {view === 'home' && groups.map((g) => (
        <section key={g.id} className="phone-section" aria-label={visible(g.name)}>
          <h2 className="phone-section__title">
            <span aria-hidden className={`size-2 flex-none rounded-full ${g.online ? 'bg-finished' : 'bg-unknown'}`} />
            <span className="min-w-0 flex-1 wrap-anywhere">{visible(g.name)}</span>
            {!g.online && <Tag>{t('phone-offline')}</Tag>}
          </h2>
          {g.agents.length === 0 ? <p className="muted m-0 px-1">{t('phone-no-agents')}</p>
            : g.agents.some((a) => !interruptedNow(a)) && <ul className="phone-list">{g.agents.filter((a) => !interruptedNow(a)).map((a) => <AgentRow key={a.id} agent={a} doing={doing(a)} onOpen={onOpen} />)}</ul>}
          {/* t-14016 (ADR-0060): the agents its restart interrupted, once, apart under their machine, as the wide window's list has them. */}
          {g.agents.some(interruptedNow) && <div role="group" aria-label={t('interrupted-section')} data-phone-interrupted>
            {/* The why ("It was running when its machine stopped") is on the agent's page: a title no finger can read is left out. The
                heading is the long words, one line at 320 px in both languages (agent-301's pictures). */}
            <h3 className="m-0 px-1 pt-2 pb-1 text-caption font-normal text-muted">{t('interrupted-section')}</h3>
            <ul className="phone-list">{g.agents.filter(interruptedNow).map((a) => <InterruptedRow key={a.id} agent={a} onOpen={onOpen} resume={resume} resuming={resuming === a.id} error={resumeError?.id === a.id ? resumeError.code : undefined} />)}</ul>
          </div>}
        </section>
      ))}
      {view === 'home' && disks.length > 0 && <div className="phone-diskline"><DiskAlertsLine alerts={disks} /></div>}
      {start}
    </PhoneShell>
  );
}

// Keep the longest label of this turn in the same grid cell. A shorter tool or a gap then keeps the line
// without measuring during render. The slot unmounts between turns and remounts for a different agent.
function PhoneActivity({ doing }: { doing: string | undefined }) {
  const [longest, setLongest] = useState(doing);
  useEffect(() => {
    if (doing && doing.length > (longest?.length ?? 0)) setLongest(doing);
  }, [doing, longest]);
  return <span className="phone-activity min-w-0 text-ink">
    <bdi className="invisible truncate" aria-hidden="true">{visible(longest || t('activity-run-none'))}</bdi>
    {doing && <bdi className="truncate" data-phone-doing>{visible(doing)}</bdi>}
  </span>;
}

// One agent: Back, its name and state, what it asks, then its terminal (with the key bar) or its conversation.
export function PhoneAgent({ agent, agents, approvals, machines, onResolve, untrusted, notice, boards, link = 'live', source, chatSource, sendPrompt, chooseOption, loadDiff, filesOf, helperGrants, revokeGrant, onOpen, onBack, previews, onPreview, onClipboard, onResume }: PhoneCommon & {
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
}) {
  // t-14000: the same Resume as the wide window's (ADR-0060), through the same hook.
  const { resume, resuming, resumeError } = useResume(onResume, link !== 'live');
  const [now] = useState(() => Date.now());
  const helpers = agent ? agents.filter((c) => c.parentId === agent.id && !c.closed).length : 0;
  // t-11062: the agent's team role under its name, beside its state (the leader's in its word; the others' as their icon on a phone).
  const role = useAgentRoles().get(agent?.id ?? '');
  const doing = useMemo(() => (agent ? doingOf(boards)(agent) : undefined), [agent, boards]);
  const [shown, setShown] = useState<'changes' | 'files' | undefined>();
  // Use the authorized terminal source when there is no structured conversation.
  const [outputFor, setOutputFor] = useState<string>();
  const canReadLast = !!source && agent?.closed && agent.terminalEnded && !agent.interrupted;
  const readingLast = canReadLast && outputFor === agent?.id;
  const backLabel = t(readingLast ? 'terminal-last-back' : 'phone-back');
  const [chatFor, setChatFor] = useState<string>();
  const switchable = !!agent && agent.terminal !== false && !agent.closed && !!(chatSource || source);
  const asChat = switchable && chatFor === agent?.id;
  const chatShown = agent?.terminal === false || asChat;
  const files = agent && filesOf ? filesOf(agent) : undefined;
  const changed = agent?.filesChanged ?? 0;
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
  const { dock } = dockOf(mine.map((approval): NeedsItem => ({ kind: 'approval', approval, agent })));
  const stale = link !== 'live';
  // t-10753: the agent's machine, while this window is connected: its head and Conversation say when that machine is away.
  const awayMachine = !stale && agent ? machines.find((m) => m.id === agent.machineId) : undefined;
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
  const asks = mine.map((approval): PhoneAsk => ({ approval, agent, machine: whereOf(approval), docked: approval.id === docked, folded: folds && !unfolded.has(approval.id) }));
  // Open or fold one card; what had focus (the line or the fold button, which go away) moves to the card itself.
  const unfold = (id: string | undefined, open: boolean) => {
    if (!id) return;
    setUnfolded((cur) => { const next = new Set(cur); if (open) next.add(id); else next.delete(id); return next; });
    window.clearTimeout(unfoldTimer.current);
    unfoldTimer.current = window.setTimeout(() => { unfoldTimer.current = undefined; const el = document.getElementById(`phone-ask-${id}`); el?.focus({ preventScroll: true }); el?.scrollIntoView?.({ block: 'nearest', behavior: 'smooth' }); }, 0);
  };
  const distrusted = [...new Set(asks.filter((a) => untrusted?.(a.approval.node)).map((a) => a.machine))];
  // Everything above the cards that can move them: the notice, the close confirmation (open or not), the tools row and the trust callout.
  const closing = useCloseAsk();
  const guard = useAskGuard(asks, stale, [notice ?? '', !!agent?.closed, !!agent && closing?.id === agent.id && closing.where === 'pane', changed > 0 && !!loadDiff, !!files, distrusted]);
  const initial = useContext(InitialConnection);
  const title = agent ? visible(agent.name) : t(initial ? 'layout-panel-agent' : 'focus-not-found');
  return (
    <PhoneShell label={title}
      dock={agent && dock && !agent.closed && <NeedsDock dock={dock} count={mine.length} machines={machines} stale={stale} onResolve={onResolve} onOpen={(id) => (id === agent.id ? unfold(mine[0]?.id, true) : onOpen(id))} />}
      top={<>
        <button type="button" className="phone-iconbtn" onClick={readingLast ? () => setOutputFor(undefined) : onBack} aria-label={backLabel} title={backLabel}><Icon name="chevron" className="size-5 rotate-180 rtl:rotate-0" /></button>
        <div className="@container min-w-0 flex-1">
          <h1 className="phone-title">{title}</h1>
          {/* t-11614 slice 2 (M6): the phone draws no chat bar, so every agent's state is said here, a chat agent's too; and a context
              nearly full (where the meter turns, CONTEXT_WARN_PERCENT) is said after it, since that is when it matters at a glance.
              t-12619: let the activity wrap as a unit. During gaps in a turn keep its space without
              announcing it. Idle and ended agents need only the state line. */}
          {agent && status && <span className="phone-subtitle text-caption text-muted">
            <span className="phone-identity flex min-w-0 items-center gap-2">
              <span className="flex items-center gap-2 @max-[15rem]:gap-1">
                <StatusPill state={status.state} label={status.short} failed={endedWithError(agent)} />
                {high && <>
                  <span className="@max-[15rem]:sr-only"><ContextHigh session={agent.session} /></span>
                  <span className="text-risk tabular-nums @min-[15rem]:hidden" aria-hidden="true"
                    title={t('context-high', { percent })}>{t('quota-percent', { percent })}</span>
                </>}
                {role && <RoleBadge {...role} fit={role.role === 'leader' && high ? 'row' : undefined} />}
              </span>
              <span className="truncate" data-phone-machine>{visible(agent.machine)}</span>
            </span>
            {(doing || inTurn) && <PhoneActivity key={agent.id} doing={doing} />}
          </span>}
        </div>
        {agent && <NoAskBadge agent={agent} />}
        {agent && <RunsInsideChip agent={agent} />}
        {agent && <AsksLessChip agent={agent} />}
        {agent && <AgentQuotaButton agent={agent} className="phone-iconbtn" />}
        {agent && <CloseAgentMenu agent={agent} history={!agent.closed && (agent.terminal === false || (asChat && (!!chatSource || !source)))}
          {...(takesImages ? { images: () => imagePick.current?.click() } : {})}
          {...(!chatShown && showsUnread(agent) ? { mail: { label: t('agent-unread', { count: agent.unreadMessages ?? 0 }), under: unreadWhy(agent), icon: 'chat' as const, run: () => { window.location.hash = chatHash(agent.id); } } } : {})} />}
        {/* t-12184: under 360 px Next is its arrow and count, so the agent's name keeps its room (at 320 it was cut to 24–62 px); its
            words stay its name and tooltip, and it stays a finger wide. */}
        {next && <Button className="phone-next" onClick={() => onOpen(next)} aria-label={t('phone-next', { count: elsewhere.length })} title={t('phone-next', { count: elsewhere.length })}>
          <span aria-hidden className="max-[22.5rem]:hidden">{t('phone-next', { count: elsewhere.length })}</span>
          <span aria-hidden className="hidden items-center gap-0.5 max-[22.5rem]:inline-flex" data-phone-next-count><Icon name="chevron" className="size-3 rtl:rotate-180" />{elsewhere.length}</span>
        </Button>}
      </>}>
      {notice && <div className="phone-notice"><Callout tone="danger" icon="warn" title={notice} alert /></div>}
      {!agent ? <div className="grid justify-items-start gap-3 p-4">{!initial && <p className="m-0">{title}</p>}<button type="button" className="button" onClick={onBack}>{t('phone-back')}</button></div> : <>
        <CloseConfirm agent={agent} where="pane" />
        {/* The picker the agent's ⋯ Send an image opens: outside the menu, so it is still there once the menu has closed. */}
        {takesImages && <input ref={imagePick} type="file" hidden multiple accept="image/png,image/jpeg,image/gif,image/webp" data-phone-image-pick
          onChange={(e) => { const picked = [...(e.currentTarget.files ?? [])]; e.currentTarget.value = ''; if (picked.length > 0) giveImages(agent.id, picked); }} />}
        {!agent.closed && (changed > 0 && loadDiff || files || switchable || onClipboard || onPreview) && (
          // Beside the Terminal | Conversation switch the row stays one row on a phone: changes and files become icon buttons (the
          // changes' count kept), their words in the label and the tooltip.
          <div ref={switchable ? fadeTools : undefined} className={`phone-tools${switchable ? ' phone-tools--compact' : ''}`}>
            {switchable && <TerminalChatSwitch view={asChat ? 'chat' : 'terminal'} onView={(v) => setChatFor(v === 'chat' ? agent.id : undefined)} />}
            {changed > 0 && loadDiff && (switchable
              ? <Button size="sm" className="phone-tools__icon" aria-label={t('changes-files', { count: changed })} title={t('changes-files', { count: changed })} onClick={() => setShown('changes')}><Icon name="diff" className="size-4" />{changed}</Button>
              : <Button size="sm" onClick={() => setShown('changes')}><Icon name="diff" className="size-4" />{t('changes-files', { count: changed })}</Button>)}
            {files && (switchable
              ? <Button size="sm" className="phone-tools__icon" aria-label={t('console-files')} title={t('console-files')} onClick={() => setShown('files')}><Icon name="files" className="size-4" /></Button>
              : <Button size="sm" onClick={() => setShown('files')}><Icon name="files" className="size-4" />{t('console-files')}</Button>)}
            {/* S7a (ADR-0024 Amendment C): Clipboard and Preview sit in an agent's screen, as icon buttons with their words as names. */}
            {onClipboard && <Button size="sm" className="phone-tools__icon" data-phone-clipboard aria-label={t('clipboard-tab')} title={t('clipboard-tab')} onClick={onClipboard}><Icon name="copy" className="size-4" /></Button>}
            {onPreview && <Button size="sm" className="phone-tools__icon" data-phone-preview aria-label={t('preview-panel')} title={t('preview-panel')} onClick={onPreview}><Icon name="monitor" className="size-4" /></Button>}
          </div>
        )}
        {mine.length > 0 && <div className="phone-asks"><TrustCallout machines={distrusted} />{asks.map((a) => <PhoneRequest key={a.approval.id} ask={a} guard={guard} onResolve={onResolve} onFold={folds ? (folded) => unfold(a.approval.id, !folded) : undefined} />)}</div>}
        {/* t-6496: how mail reaches it and what it may start without asking, as the full-size view shows them. Below the request cards, so a
            line that comes in later never moves an answer under a finger. */}
        <PhoneMail agent={agent} unread={chatShown} />
        {/* t-10944: a server the agent started, below the requests as the mail line is. */}
        {!agent.closed && <PreviewNotice agentId={agent.id} state={previews?.state} actions={previews?.actions} onPreview={onPreview}
          machineName={(node) => machines.find((m) => m.id === node)?.name ?? node} className="border-t phone-note" />}
        {/* ADR-0196 (B): an address a program of the agent asked to open, as the full-size view says it. */}
        {!agent.closed && <OpenUrlNotice agentId={agent.id} agentName={visible(agent.name)} state={previews?.state} actions={previews?.actions} onPreview={onPreview} className="border-t phone-note" />}
        {/* ADR-0196 (D2): a real browser in the agent's tree on its machine, as the full-size view says it. */}
        {!agent.closed && <BrowserNotice agentId={agent.id} state={previews?.state} actions={previews?.actions}
          machineName={(node) => machines.find((m) => m.id === node)?.name ?? node}
          onPreview={onPreview} machineOnline={(node) => machines.find((m) => m.id === node)?.online !== false} className="border-t phone-note" />}
        {helperGrants && revokeGrant && !agent.closed && <div className="phone-helpers"><HelperGrants view={agent.id} list={() => helperGrants(agent)} revoke={(g) => revokeGrant(agent, g)} refresh={helpers} live={!stale && machines.find((m) => m.id === agent.machineId)?.online !== false} /></div>}
        {readingLast && source ? <div className="min-h-0 min-w-0 flex-1">
          <TerminalHistory key={agent.id} source={source} ended away={stale || awayMachine?.online === false ? agent.machine : undefined} />
        </div> : agent.closed ? <div className="min-h-0 flex-1 overflow-y-auto"><ClosedSummary onLastOutput={canReadLast ? () => setOutputFor(agent.id) : undefined} agent={agent} now={now} source={agent.terminal === false || agent.surfaceUnknown ? chatSource : undefined} onResume={resume && canResume(agent) ? (action) => resume(agent, action) : undefined} resuming={resuming === agent.id} resumeError={resumeError?.id === agent.id ? resumeError.code : undefined} onReview={loadDiff ? () => setShown('changes') : undefined} onFiles={files ? () => setShown('files') : undefined} onDismiss={() => { dismiss([agent.id]); onBack(); }} /></div>
          : <div className="phone-pane" role="group" aria-label={agent.terminal === false || asChat ? t('chat-log') : t('focus-terminal')}>
            <TerminalSurface key={agent.id} source={source} reading={asChat}>
          {agent.terminal === false ? <PromptBox bar={false} stale={stale} machineAway={awayMachine?.online === false} key={agent.id} agent={agent} source={chatSource} send={sendPrompt} choose={chooseOption} />
              : asChat && !chatSource && source ? <TerminalHistory key={agent.id} source={source} away={awayMachine?.online === false ? agent.machine : undefined} /> : asChat ? <PromptBox bar={false} stale={stale} machineAway={awayMachine?.online === false} key={`${agent.id}:chat`} agent={agent} source={chatSource} send={sendPrompt} /> : (
              <PartBoundary><Suspense fallback={<div className="terminal-host" aria-busy="true" />}>
                <TerminalView source={source ?? demo} label={`${t('focus-terminal')} · ${visible(agent.name)}`} dropMachine={source ? machineKey(agent) : undefined} agent={visible(agent.name)} places={typingPlaces(agent)} away={awayMachine?.online === false ? agent.machine : undefined} imageAgent={source ? agent : undefined} />
              </Suspense></PartBoundary>
            )}
          </TerminalSurface>
          </div>}
        {shown === 'changes' && loadDiff && <DiffDialog agent={agent} load={loadDiff} read={files?.read} onClose={() => setShown(undefined)} />}
        {shown === 'files' && files && <FilesDialog agent={agent} files={files} load={loadDiff} held={heldFiles(boards ?? [], agent)} onClose={() => setShown(undefined)} />}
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
    <PhoneShell label={title} waitForView={tab !== 'clipboard'} bottom={bottom}
      top={<>
        {!place && <button type="button" className="phone-iconbtn" onClick={onBack} aria-label={backLabel} title={backLabel}><Icon name="chevron" className="size-5 rotate-180 rtl:rotate-0" /></button>}
        {tab === 'messages' && chatTitle.under !== undefined
          ? <div className="min-w-0 flex-1"><h1 className="phone-title" dir="auto">{title}</h1><span className="block truncate text-caption text-muted" data-phone-chat-folder>{chatTitle.under}</span></div>
          : <h1 className="phone-title">{title}</h1>}
        {place && onCommand && <button type="button" className="phone-iconbtn" onClick={onCommand} aria-label={t('phone-search')} title={t('phone-search')}><Icon name="search" className="size-5" /></button>}
        {place && <ThemePicker />}
        {place && <PhoneMoreLink />}
      </>}>
      <BoardTaskNavigation.Provider value={taskNavigation}>
      {tab === 'messages' && onChat ? <PhoneChat item={item} {...(message !== undefined ? { message } : {})} fleet={agents} messages={chatMessages} onFolder={onChat} onBack={onBack} onOpen={onOpen} />
        : tab === 'board' && boards.length > 0 ? <PhoneBoard key={item} boards={boards} machines={machines ?? []} agents={agents} approvals={approvals} project={project} asked={page} onOpen={onOpen} openFlow={item === 'flow'} />
        : tab === 'usage' ? <div className="phone-details"><PhoneUsage fleet={agents} machines={machines ?? []} /></div>
        : <div className="phone-details"><Details tab={tab} fleet={agents} machines={machines} attention={[]} approvals={[]} changed={tab === 'changes' ? changedFolders(agents) : []} boards={boards} messages={messages} onOpen={onOpen} /></div>}
      </BoardTaskNavigation.Provider>
    </PhoneShell>
  );
}

// t-4361: the phone's Board is a project's tasks as the window's Board draws them (on a phone-narrow screen its columns are tabs with
// their counts, and Add task where the board can be written), on the project chosen last on this device, else the first.
const PHONE_BOARD_KEY = 'agora.shell.board.last';
// The window remembers the project. During this visit also distinguish its machine boards.
function phoneBoardId(board: BoardModel) {
  return board.writer ? boardKey(board) : board.projectId;
}
// S7b (t-11055, ADR-0024 Amendment C): a project on the phone has the window's tabs (`useProjectTabs`: Overview, Tasks, Flow, Team,
// Workspaces, Changes, GitHub, Settings last) as the window's row (DetailTabs), which scrolls sideways and folds nothing into a menu. It
// opens on Tasks from the bar (on a phone a project is opened to act; the window opens on Overview); an address names its tab
// (`#/projects/<id>/<tab>`, as the window writes it), and a tab chosen here writes that address, so Back and a link work as in the window.
// F518664: a project the person took off their list (on any device) is not the one the place opens on, and stands last in the choice under
// Removed, as in the window's list; opened, it says so and can be put back.
function PhoneBoard({ boards: every, machines, agents, approvals, project, asked, onOpen, openFlow }: {
  openFlow: boolean; boards: readonly BoardModel[]; machines: readonly MachineModel[]; agents: readonly AgentTileModel[];
  approvals: readonly ApprovalModel[]; project?: string; asked?: BoardPage; onOpen: (id: string) => void;
}) {
  const list = useProjectList();
  const kept = useMemo(() => every.filter((b) => !isProjectRemoved(list, b.projectId)), [every, list]);
  const removed = useMemo(() => every.filter((b) => isProjectRemoved(list, b.projectId)), [every, list]);
  const boards = useMemo(() => [...kept, ...removed], [kept, removed]);
  const [chosen, setChosen] = useState<string | undefined>(() => { try { return localStorage.getItem(PHONE_BOARD_KEY) ?? undefined; } catch { return undefined; } });
  const picked = boards.find(b => phoneBoardId(b) === chosen) ?? boards.find(b => b.projectId === chosen) ?? (chosen ? boards.find(b => sameProject(b.projectId, chosen)) : undefined);
  // The project the address names wins over the last one chosen; a board of it that was chosen (one machine's of several) stays chosen.
  const named = project === undefined ? undefined : picked && sameProject(picked.projectId, project) ? picked : boards.find(b => sameProject(b.projectId, project));
  const board = named ?? (picked && !(kept.length > 0 && removed.includes(picked)) ? picked : boards[0]);
  const remember = (next: BoardModel) => {
    setChosen(phoneBoardId(next));
    try { localStorage.setItem(PHONE_BOARD_KEY, next.projectId); } catch { /* holds for this visit */ }
  };
  const [detail, setDetail] = useState<{ project: string; page: BoardPage } | undefined>(() =>
    board && (asked || openFlow) ? { project: phoneBoardId(board), page: asked ?? 'flow' } : undefined);
  // The address moved (Back, a link, the bar's Projects again): show what it names, Tasks for the bare place.
  useEffect(() => {
    if (board) setDetail(asked || openFlow ? { project: phoneBoardId(board), page: asked ?? 'flow' } : undefined);
  }, [project, asked]); // eslint-disable-line react-hooks/exhaustive-deps -- follows the address, not every new board list
  const tabs = useProjectTabs(board ?? PHONE_NO_BOARD);
  const selected = board && phoneBoardId(board);
  // The first role replaces the empty copy with a machine board for this team alone.
  // Follow that transition once, then bind the open page to the actual writer.
  const firstWriter = detail?.page === 'team' && board?.teamOnly && board.writer && sameProject(detail.project, board.projectId)
    && !boards.some(b => b !== board && sameProject(b.projectId, board.projectId));
  const page: BoardPage = detail && (detail.project === selected || firstWriter) && tabs.includes(detail.page) ? detail.page : 'columns';
  useEffect(() => {
    if (detail && page === 'columns' && detail.page !== 'columns') setDetail(undefined);
    else if (detail && selected && detail.project !== selected) setDetail({ project: selected, page });
  }, [detail, page, selected]);
  const changed = useMemo(() => (board ? changesForProject(changedFolders(agents), board.projectId) : []), [agents, board]);
  if (!board) return null;
  const open = (next: BoardPage) => setDetail(next === 'columns' ? undefined : { project: phoneBoardId(board), page: next });
  const choose = (next: BoardModel | undefined) => {
    if (!next) return;
    remember(next);
    window.location.hash = phoneProjectHash(next.projectId, page);
  };
  const option = (b: BoardModel) => <option key={phoneBoardId(b)} value={phoneBoardId(b)}>
    {visible(b.project)}{b.writer && ` · ${visible(b.writer.name)}`}
  </option>;
  return <div className="phone-board" data-phone-board>
    <div className="phone-board__head">
      {boards.length > 1 && <label className="phone-board__pick"><span className="sr-only">{t('shell-board-project')}</span>
        <select value={phoneBoardId(board)} onChange={(e) => choose(boards[e.target.selectedIndex])} data-phone-board-project>
          {kept.map(option)}
          {removed.length > 0 && <optgroup label={t('shell-board-removed')}>{removed.map(option)}</optgroup>}
        </select>
      </label>}
      {boards.length === 1 && <h2 className="phone-section__title"><span className="truncate">{visible(board.project)}</span></h2>}
    </div>
    {removed.includes(board) && <div className="flex flex-wrap items-center gap-2 pb-2" data-phone-board-removed>
      <span className="min-w-0 flex-1 text-body text-muted">{t('phone-board-removed')}</span>
      <Button onClick={() => putBackProject(board.projectId, board.project)} aria-label={t('project-put-back-named', { name: visible(board.project) })}>{t('project-put-back')}</Button>
    </div>}
    <DetailTabs tabs={tabs.map((id) => ({ id, label: projectTabWord(id), settings: id === 'settings', href: phoneProjectHash(board.projectId, id), ...(id === 'changes' ? { count: changed.length } : {}) }))}
      current={page} label={t('projects-tabs')} onSelect={open} attrs={(id) => ({ 'data-project-view': id })} />
    {page === 'columns' ? <BoardColumns key={board.projectId} board={board} queryKey={`phone:${board.projectId}`} ownAdd
      tools={<PhoneBoardShow board={board} queryKey={`phone:${board.projectId}`} />} onOpenFlow={() => open('flow')} />
      : <div className="phone-board__page" data-phone-flow={page === 'flow' ? '' : undefined} data-phone-team={page === 'team' ? '' : undefined}
        data-phone-page={page}>
        {page === 'overview' ? <ProjectOverview board={board} state={{ fleet: agents, approvals, changed: changedFolders(agents), now: Date.now() }}
          onNeeds={() => { window.location.hash = '#/'; }} onOpen={(next) => { window.location.hash = phoneProjectHash(board.projectId, next); }} />
          : page === 'changes' ? <Details tab="changes" fleet={agents} machines={machines} attention={[]} approvals={[]} changed={changed} boards={[board]} messages={[]} onOpen={onOpen} />
          : <BoardProjectPage board={board} page={page} machines={machines} phone />}
      </div>}
  </div>;
}
const PHONE_NO_BOARD: BoardModel = { projectId: '', project: '', folders: [], tasks: [], leases: [] };

const Office = lazyPart(() => import('../office/Office'));

// The 3D Office on a phone (the maintainer's option (b), 2026-12-06): a screen with Back, from Tools. It shows where agents work and who
// needs you; its Answer opens that agent's own screen, whose cards and bar answer with the phone's guard. It answers nothing itself.
// `flat`: it opens on the flat map (the address `#/machines/map`, t-12473), for this visit only.
export function PhoneOffice({ state, onBack, loadHistory, flat = false }: { state: OfficeState; onBack: () => void; flat?: boolean; loadHistory?: PanelSources['loadHistory'] }) {
  const title = t('shell-place-office');
  const [view, setView] = useState<'office' | 'map'>(flat ? 'map' : 'office');
  const toAgent = (id: string) => { window.location.hash = agentHash(id); };
  return (
    <PhoneShell label={title} waitForView
      top={<>
        <button type="button" className="phone-iconbtn" onClick={onBack} aria-label={t('phone-back-more')} title={t('phone-back-more')}><Icon name="chevron" className="size-5 rotate-180 rtl:rotate-0" /></button>
        <h1 className="phone-title">{title}</h1>
      </>}>
      <div className="phone-office">
        <div className="shrink-0 border-b border-line bg-surface-1 px-2 py-1">
          <SegmentedControl label={title} value={view} onChange={setView}
            items={[{ value: 'office', label: t('office-view') }, { value: 'map', label: t('map-panel') }]} />
        </div>
        {view === 'map' ? <FleetMap machines={state.machines} fleet={state.fleet} messages={state.messages}
          boards={state.boards} locations={state.locations} onOpen={toAgent} /> : <PartBoundary><Suspense fallback={<div className="fleet-map fleet-map--empty" role="status">{t('office-loading')}</div>}>
          <Office state={state} onOpen={toAgent} onHandOff={toAgent} loadHistory={loadHistory} />
        </Suspense></PartBoundary>}
      </div>
    </PhoneShell>
  );
}

export function PhonePreview({ onBack, previews, machines, agents, preferredNode }: {
  onBack: () => void;
  previews?: { state: PreviewState; actions: PreviewActions };
  machines: readonly MachineModel[];
  agents: readonly AgentTileModel[];
  preferredNode?: string;
}) {
  const title = t('preview-panel');
  return (
    <PhoneShell label={title} waitForView top={<>
      <Button variant="ghost" size="sm" onClick={onBack}><Icon name="chevron" className="size-4 rotate-180 rtl:rotate-0" />{t('preview-back')}</Button>
      <h1 className="phone-title">{title}</h1>
    </>}>
      <div className="phone-preview">
        <PreviewPane state={previews?.state} actions={previews?.actions} machines={machines} fleet={agents} preferredNode={preferredNode} />
      </div>
    </PhoneShell>
  );
}
