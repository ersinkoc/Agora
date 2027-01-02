import { PromptInfo } from '../components/PromptInfo';
import { RestartAgentContext } from '../components/CloseAgent';
import { AboutAgent, aboutItem, ChatSlot, HeadFrame, HeaderWarnings, headerFacts } from '../components/AgentHeader';
import { AgentQuotaButton } from '../components/Quota';
import { StateAvatar } from '../components/StateAvatar';
import { historyAsk, searchAsk } from '../net/historyAsk';
import { copyOrSay } from '../net/copyRefused';
import { InitialConnection } from '../net/agentLife';
import { TerminalSurface } from '../components/TerminalSurface';
import { TerminalHistory } from '../components/TerminalHistory';
import { type StartChoice } from '../components/StartApproval';
import { ApprovalBanners } from '../components/ApprovalBanner';
import { requestShown, useAnswerGuard, type AnswerResult } from '../components/useAnswerGuard';
import { HelperGrants, type HelperGrant } from '../components/HelperGrants';
import { FirstMessageLeft } from '../components/FirstMessageLeft';
import { PreviewNotice, previewItems } from '../components/PreviewNotice';
import { OpenUrlNotice } from '../components/OpenUrlNotice';
import { BrowserNotice } from '../components/BrowserNotice';
import type { PreviewActions, PreviewState } from '../layout/panels';
import { ThemePicker } from '../components/ThemePicker';
import { WindowFrameStrip, WindowHeader } from '../shell/WindowButtons';
import { PublicReach } from '../components/SignedIn';
import { PromptBox } from '../components/PromptBox';
import type { PromptSend } from '../components/chatActions';
import type { ActionResult } from '../net/refusal';
import type { ChatSource } from '../net/chat';
import { Icon } from '../components/Icon';
import { Callout } from '../components/kit/Callout';
import { CloseAgentMenu, CloseConfirm } from '../components/CloseAgent';
import { when } from '../net/time';
import { shownState, StateBadge } from '../components/StateBadge';
import type { ApprovalModel } from '../net/view';
import { demoSource, type TerminalSource } from '../terminal/source';
import { Suspense, useContext, useMemo, useState } from 'react';
import { EndedUnknown } from '../components/EndedUnknown';
import { canResume, EndedActions } from '../components/EndedActions';
import { useResume } from '../components/useResume';
import { TerminalChatSwitch } from '../components/TerminalChatSwitch';
import { lazyPart, PartBoundary } from '../components/UpdatedNotice';
import { visible } from '../net/hidden';
import { t } from '../i18n';
import { endedWithError, machineKey, shownExitCode, type AgentTileModel, type ResumeAction } from '../model';
import { typingPlaces } from '../terminal/typingChoice';
import { TypingGrantChip, typingGrantChipFor } from '../terminal/TypingGrantChip';

// The terminal emulator is the heaviest part of the client; load it only when a Focus view needs it.
const TerminalView = lazyPart(() => import('../terminal/TerminalView').then((m) => ({ default: m.TerminalView })));

// Focus: one agent, full size. The terminal arrives with the hub connection; until then a placeholder.
export function Focus({ agent, approvals = [], onResolve, notice, stale = false, machineAway = false, machineSeenMs, source: live, chatSource, sendPrompt, chooseOption, helperGrants, revokeGrant, helpers = 0, onBack, onResume, previews, machines = [], onPreview, cpuCount = 0, watching, guest }: {
  agent: AgentTileModel | undefined;
  // What this agent waits on, answered here as in the window (an agent shown full size must not be left waiting).
  approvals?: readonly ApprovalModel[];
  onResolve?: (approval: ApprovalModel, approved: boolean, choice?: StartChoice, always?: boolean) => AnswerResult;
  // Why the last answer did not go through (a machine that does not trust this browser, a request gone), as Home and the phone say it:
  // an answer given here must not fail without a word.
  notice?: string;
  // The link is not live: its requests cannot be answered (T44: the dwell starts again when it is back).
  stale?: boolean;
  /** t-10652: the agent's machine is not there now (its node not connected), though the window's link may be up. */
  machineAway?: boolean;
  /** t-10753: when that away machine last reported, for the head's "Machine away, last seen …". */
  machineSeenMs?: number;
  source?: TerminalSource;
  chatSource?: ChatSource;
  sendPrompt?: PromptSend;
  chooseOption?: (agentKey: string, kind: 'mode' | 'model', id: string) => Promise<ActionResult>;
  /** ADR-0057 (t-6434, RM-21): what the agent may still start without asking, as its machine lists it, and ending it (the owner's). */
  helperGrants?: (agent: AgentTileModel) => Promise<HelperGrant[]>;
  revokeGrant?: (agent: AgentTileModel, grant: HelperGrant) => Promise<void>;
  /** How many of its helpers run now: a change reads the permissions again (the remaining count). */
  helpers?: number;
  onBack: () => void;
  /** t-14151: brings back an agent that no longer runs, as its summary and the phone do; absent where this person may not. */
  onResume?: (agent: AgentTileModel, action: ResumeAction) => Promise<string | undefined>;
  /** t-10944: the previews this window may show, the machines' names, and bringing the window's Preview pane; absent where previews are
   *  not offered. */
  previews?: { state: PreviewState; actions: PreviewActions };
  machines?: readonly { id: string; name: string; online?: boolean }[];
  onPreview?: () => void;
  /** t-11669 step 3: how many CPUs the agent's machine has, for "about 1.9 CPUs" in its figure's title; 0 when unknown. */
  cpuCount?: number;
  /** t-19136 F3: a viewer's window; the terminal says once that typing is not sent. */
  watching?: boolean;
  /** t-19464: this person is not the owner, so a missing agent may be a taken right. */
  guest?: boolean;
}) {
  const preview = agent?.preview ?? '';
  const demo = useMemo(() => demoSource(preview), [preview]);
  const source = live ?? demo;
  // T44 (`useAnswerGuard`, as Home's queue): one dwell for this agent's cards, above its terminal or its composer.
  const mine = agent ? approvals.filter((x) => x.agentId === agent.id) : [];
  // The notice sits above the cards and moves them, so a change there starts the dwell again too.
  const guard = useAnswerGuard(mine.map((x) => x.id), (status) => JSON.stringify([headerFacts(agent), agent?.terminal !== false, notice ?? '', mine.map((x) => [requestShown(x, agent), status(x.id)])]), stale);
  const { resume, resuming, resumeError } = useResume(onResume, stale);
  // ADR-0186: a different agent starts on its terminal again.
  const [chatFor, setChatFor] = useState<string>();
  // t-13780 (agent-305): once this agent's page was drawn for an ended agent the window cannot tell, it stays so (a list of kinds that
  // arrives later must not swap a conversation just shown for the terminal page) until another agent is opened or this one runs again.
  // Set while drawing, React's way to keep state derived from what is shown.
  const [heldUnknown, setHeldUnknown] = useState<string>();
  if (agent?.surfaceUnknown && agent.closed && heldUnknown !== agent.id) setHeldUnknown(agent.id);
  else if (agent && !agent.closed && heldUnknown === agent.id) setHeldUnknown(undefined); // it runs again: its own screen from now on
  const unknownSurface = !!agent && !!agent.closed && (agent.surfaceUnknown || heldUnknown === agent.id);
  const restart = useContext(RestartAgentContext);
  const [detail, setDetail] = useState<'theme' | 'about' | 'prompt'>();
  const initial = useContext(InitialConnection);
  if (!agent) {
    return (
      <><WindowFrameStrip /><main className="page">
        <p>{t(initial === 'offline' ? 'link-offline' : initial ? 'link-connecting' : guest ? 'layout-gone-or-access' : 'focus-not-found')}</p>
        <button type="button" className="link" onClick={onBack}>{t('focus-back')}</button>
      </main></>
    );
  }
  const why = agent.reportedBy === 'agent' ? t('focus-why-agent') : t('focus-why-screen');
  // Use the authorized terminal source when there is no structured conversation.
  const switchable = agent.terminal !== false && !agent.closed && !!(chatSource || live);
  // Keep the open scrollback on exit. A new TerminalView would subscribe to a terminal that has just gone.
  const readingHistory = agent.closed && agent.terminal !== false && !chatSource && !!live && chatFor === agent.id;
  const asChat = readingHistory || (switchable && chatFor === agent.id);
  const failed = endedWithError(agent);
  const code = shownExitCode(agent);
  const shown = shownState(agent, machineAway ? { online: false, lastSeenMs: machineSeenMs } : undefined);
  // Full size: the terminal takes the whole window under one slim bar, like a maximized editor tab.
  return (
    <HeadFrame scope="focus"><div className="ide" style={{ gridTemplateRows: 'auto minmax(0, 1fr)' }}>
      <WindowHeader className="ide-bar focus-agent-head min-h-10 border-b py-1">
        <button type="button" className="ide-row w-auto flex-none text-[0.8125rem] text-muted hover:text-ink" aria-label={t('focus-back')} title={t('focus-back')} onClick={onBack}><Icon name="chevron" className="size-3.5 rotate-180 rtl:rotate-0" /><span className="focus-back-word">{t('focus-back')}</span></button>
        <StateAvatar agent={agent} size="s" />
        <h1 className="m-0 truncate text-[0.8125rem] font-semibold tracking-normal">{visible(agent.name)}</h1>
        <span className="focus-state" title={`${t('focus-why')} ${why}`}><StateBadge state={shown.state} failed={failed}
          word={failed && code !== undefined ? t('closed-failed', { code }) : shown.word} /></span>
        {switchable && <TerminalChatSwitch view={asChat ? 'chat' : 'terminal'} onView={(v) => setChatFor(v === 'chat' ? agent.id : undefined)} />}
        <span className="flex-1" />
        {!agent.closed && <PreviewNotice compact agentId={agent.id} state={previews?.state} actions={previews?.actions} onPreview={onPreview}
          machineName={node => machines.find(m => m.id === node)?.name ?? node} />}
        <AgentQuotaButton agent={agent} stale={stale || machineAway} cpuCount={cpuCount} className="ide-iconbtn" />
        <ChatSlot />
        <PublicReach variant="bar" />
        <CloseAgentMenu agent={agent} first={[
          ...(!agent.closed ? previewItems(agent.id, previews?.state, previews?.actions, onPreview, node => machines.find(m => m.id === node)?.name ?? node) : []),
          ...(agent.terminal !== false && agent.machineId && restart?.prompts?.available(agent.machineId) ? [{ label: t('shared-prompt'), run: () => setDetail('prompt') }] : []),
          aboutItem(() => setDetail('about')),
          ...(!agent.closed && (agent.terminal === false || asChat && chatSource) ? [
            { label: t('chat-find-open'), run: () => searchAsk.ask('focus') },
            { label: t('chat-browse'), run: () => historyAsk.ask('focus') },
          ] : []),
          ...(agent.machineId ? [{ label: t('agent-address-copy'), run: () => void copyOrSay(agent.id) }] : []),
          { label: t('theme-chooser-open'), run: () => setDetail('theme') },
        ]} />
        {detail === 'prompt' && <PromptInfo agent={agent} requested onDismiss={() => setDetail(undefined)} />}
        {detail === 'about' && <AboutAgent agent={agent} close={() => setDetail(undefined)} />}
        <ThemePicker trigger={false} open={detail === 'theme'} onOpenChange={open => setDetail(open ? 'theme' : undefined)} />
      </WindowHeader>
      <main className="flex min-h-0 min-w-0 flex-col">
        <HeaderWarnings restart={mine.length ? guard.restart : undefined} agent={agent} />
        <CloseConfirm agent={agent} where="pane" />
        {notice && <div className="border-b border-line px-3 py-2"><Callout tone="danger" icon="warn" title={notice} alert /></div>}
        {agent.terminal === false ? null : <ApprovalBanners approvals={mine} agent={agent} guard={guard} onResolve={onResolve} />}

        <FirstMessageLeft agentKey={agent.id} stopped={!!(agent.closed || agent.interrupted)} />
        {agent.closed && <div className="flex flex-wrap items-center gap-2 border-b border-line bg-surface-1 px-3 py-2 empty:hidden" data-ended-actions="">
          {agent.interrupted?.reasonKey && <p className="m-0 basis-full text-caption text-muted" data-interruption-reason="">{t(agent.interrupted.reasonKey)}</p>}
          <EndedActions agent={agent} onResume={resume && canResume(agent) ? (action) => resume(agent, action) : undefined} resuming={resuming === agent.id}
            resumeError={resumeError?.id === agent.id ? resumeError.code : undefined} />
        </div>}
        {/* ADR-0196 (B): an address a program of the agent asked to open, offered here: one line, with Open (or Preview). */}
        {!agent.closed && <OpenUrlNotice agentId={agent.id} agentName={visible(agent.name)} state={previews?.state} actions={previews?.actions} onPreview={onPreview} />}
        {/* ADR-0196 (D2): a real browser in the agent's tree on its machine: one line, with Close. */}
        {!agent.closed && <BrowserNotice agentId={agent.id} state={previews?.state} actions={previews?.actions}
          machineName={(node) => machines.find((m) => m.id === node)?.name ?? node}
          onPreview={onPreview} machineOnline={(node) => machines.find((m) => m.id === node)?.online !== false} />}
        {/* t-6434 (RM-21): a live "more like this" permission, with Revoke, wherever the agent is opened, as in its pane; a viewer's
            window lists none (ADR-0106: the hub keeps a helper's grants from all but the owner). */}
        {helperGrants && revokeGrant && !agent.closed &&
          <HelperGrants view={agent.id} list={() => helperGrants(agent)} revoke={(g) => revokeGrant(agent, g)} refresh={helpers} live={!stale && !machineAway} />}
        <div role="group" className="pane min-h-0 flex-1 bg-surface-0 p-1.5" aria-label={unknownSurface ? visible(agent.name) : agent.terminal === false || asChat ? t('chat-log') : t('focus-terminal')}>
          <TerminalSurface key={agent.id} source={live} reading={asChat}>
          {agent.terminal === false && !unknownSurface ? <PromptBox stale={stale} machineAway={machineAway} key={agent.id} agent={agent} source={chatSource} send={sendPrompt} choose={chooseOption} approvals={mine.length ? <div className="grid gap-2"><ApprovalBanners approvals={mine} agent={agent} guard={guard} onResolve={onResolve} pinned /></div> : undefined} />
            : unknownSurface ? <EndedUnknown key={agent.id} chat={chatSource} terminal={live} away={machineAway ? agent.machine : undefined}
                renderChat={() => <PromptBox stale={stale} machineAway={machineAway} key={`${agent.id}:ended`} agent={agent} source={chatSource} />} />
            : (asChat && !chatSource || agent.terminalEnded) && live ? <TerminalHistory key={agent.id} source={live} away={machineAway ? agent.machine : undefined} ended={readingHistory ? 'while-reading' : agent.terminalEnded} /> : asChat ? <PromptBox stale={stale} machineAway={machineAway} key={`${agent.id}:chat`} agent={agent} source={chatSource} send={sendPrompt} /> : (
            <PartBoundary><Suspense fallback={<div className="terminal-host" aria-busy="true" />}>
              <TerminalView source={source} watching={watching} label={t('focus-terminal')} dropMachine={live ? machineKey(agent) : undefined} agent={visible(agent.name)} places={typingPlaces(agent)} away={machineAway ? agent.machine : undefined} imageAgent={live ? agent : undefined} />
            </Suspense></PartBoundary>
          )}
          </TerminalSurface>
        </div>
        {/* t-13964: an ended agent has no live terminal to wait for; one the window cannot tell is named, not called a terminal. */}
        {agent.terminal !== false && !agent.closed && !live && !asChat && <p className="muted m-0 border-t border-line bg-surface-1 px-3 py-1.5">{t('focus-terminal-placeholder')}</p>}
        {/* t-4403: the typing grant at the bottom, under the terminal, never in the header. One agent and no status bar here, so a grant
            for its whole project or machine shows here too. */}
        {(() => { const c = live ? typingGrantChipFor(agent) : undefined; return c && <div className="pane-typing" data-pane-typing=""><TypingGrantChip {...c} /></div>; })()}
      </main>
    </div></HeadFrame>
  );
}
