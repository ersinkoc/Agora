import { InitialConnection } from '../net/agentLife';
import { TerminalSurface } from '../components/TerminalSurface';
import { TerminalHistory } from '../components/TerminalHistory';
import { type StartChoice } from '../components/StartApproval';
import { ApprovalBanners } from '../components/ApprovalBanner';
import { requestShown, useAnswerGuard, type AnswerResult } from '../components/useAnswerGuard';
import { AgentAddress } from '../components/AgentAddress';
import { HelperGrants, type HelperGrant } from '../components/HelperGrants';
import { FirstMessageLeft } from '../components/FirstMessageLeft';
import { PreviewNotice } from '../components/PreviewNotice';
import { OpenUrlNotice } from '../components/OpenUrlNotice';
import { BrowserNotice } from '../components/BrowserNotice';
import type { PreviewActions, PreviewState } from '../layout/panels';
import { ThemePicker } from '../components/ThemePicker';
import { WindowFrameStrip, WindowHeader } from '../shell/WindowButtons';
import { PublicReach } from '../components/SignedIn';
import { PromptBox } from '../components/PromptBox';
import { AgentUseFigure } from '../components/AgentUse';
import type { PromptSend } from '../components/chatActions';
import type { ActionResult } from '../net/refusal';
import type { ChatSource } from '../net/chat';
import { Icon } from '../components/Icon';
import { Callout } from '../components/kit/Callout';
import { CloseAgentMenu, CloseConfirm } from '../components/CloseAgent';
import { when } from '../net/time';
import { shownState, StateBadge } from '../components/StateBadge';
import { NoAskBadge } from '../components/NoAskBadge';
import { AsksLessChip } from '../components/AllowAlways';
import { RunsInsideChip } from '../components/RunsInside';
import { ModelChip } from '../components/ModelChip';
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
export function Focus({ agent, approvals = [], onResolve, notice, stale = false, machineAway = false, machineSeenMs, source: live, chatSource, sendPrompt, chooseOption, helperGrants, revokeGrant, helpers = 0, onBack, onResume, previews, machines = [], onPreview, cpuCount = 0 }: {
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
}) {
  const preview = agent?.preview ?? '';
  const demo = useMemo(() => demoSource(preview), [preview]);
  const source = live ?? demo;
  // T44 (`useAnswerGuard`, as Home's queue): one dwell for this agent's cards, above its terminal or its composer.
  const mine = agent ? approvals.filter((x) => x.agentId === agent.id) : [];
  // The notice sits above the cards and moves them, so a change there starts the dwell again too.
  const guard = useAnswerGuard(mine.map((x) => x.id), (status) => JSON.stringify([agent?.terminal !== false, notice ?? '', mine.map((x) => [requestShown(x, agent), status(x.id)])]), stale);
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
  const initial = useContext(InitialConnection);
  if (!agent) {
    return (
      <><WindowFrameStrip /><main className="page">
        <p>{t(initial === 'offline' ? 'link-offline' : initial ? 'link-connecting' : 'focus-not-found')}</p>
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
    <div className="ide" style={{ gridTemplateRows: 'auto minmax(0, 1fr)' }}>
      <WindowHeader className="ide-bar min-h-10 flex-wrap border-b py-1">
        <button type="button" className="ide-row w-auto flex-none text-[0.8125rem] text-muted hover:text-ink" onClick={onBack}><Icon name="chevron" className="size-3.5 rotate-180 rtl:rotate-0" />{t('focus-back')}</button>
        <h1 className="m-0 truncate text-[0.8125rem] font-semibold tracking-normal">{visible(agent.name)}</h1>
        {/* A live chat agent's state and tokens are said once, in its session bar (`PromptBox`); a terminal or a closed agent keeps them here. */}
        {/* An agent whose program failed says so here, with its exit code, as Home and its tab do (RM-13, RM-65): never "Finished". */}
        {!(agent.terminal === false && !agent.closed) && !(asChat && chatSource) && <span title={`${t('focus-why')} ${why}`}><StateBadge state={shown.state} failed={failed}
          word={failed && code !== undefined ? t('closed-failed', { code }) : shown.word} /></span>}
        {switchable && <TerminalChatSwitch view={asChat ? 'chat' : 'terminal'} onView={(v) => setChatFor(v === 'chat' ? agent.id : undefined)} />}
        <RunsInsideChip agent={agent} />
        {/* t-12351 (ADR-0123): the model and effort, as on its row, pane head and card, in the same order as the pane's chips. */}
        <ModelChip agent={agent} />
        <NoAskBadge agent={agent} />
        <AsksLessChip agent={agent} />
        <span className="hidden min-w-0 items-center gap-1.5 truncate text-xs text-muted md:flex"><Icon name="machine" className="size-3.5" />{visible(agent.machine)}<Icon name="chevron" className="size-3 rtl:rotate-180" /><Icon name="folder" className="size-3.5" />{visible(agent.project || agent.workspace)}{agent.branch && <><Icon name="branch" className="ms-1 size-3.5" /><span className="font-mono">{visible(agent.branch)}</span></>}</span>
        <span className="flex-1" />
        {/* ADR-0197 window step 3 (t-11669): what the agent uses, with its breakdown behind it; only with a reading. */}
        {!agent.closed && <AgentUseFigure name={visible(agent.name)} resources={agent.resources} helpers={agent.helpers} cpuCount={cpuCount} jobs={agent.jobs && { ...agent.jobs, machineId: agent.machineId, machine: agent.machine }}
          className="ide-chip cursor-pointer tabular-nums hover:text-ink pointer-coarse:min-h-11 max-[40rem]:hidden" />}
        {agent.tokens && agent.terminal !== false && !(asChat && chatSource) ? <span className="ide-chip">{t('agent-tokens', { count: agent.tokens })}</span> : null}
        <PublicReach variant="bar" />
        <CloseAgentMenu agent={agent} />
        <ThemePicker />
      </WindowHeader>
      <main className="flex min-h-0 min-w-0 flex-col">
        <CloseConfirm agent={agent} where="pane" />
        {notice && <div className="border-b border-line px-3 py-2"><Callout tone="danger" icon="warn" title={notice} alert /></div>}
        {agent.terminal === false ? null : <ApprovalBanners approvals={mine} agent={agent} guard={guard} onResolve={onResolve} />}
        <AgentAddress key={agent.id} agent={agent} />
        <FirstMessageLeft agentKey={agent.id} stopped={!!(agent.closed || agent.interrupted)} />
        {agent.closed && <div className="flex flex-wrap items-center gap-2 border-b border-line bg-surface-1 px-3 py-2 empty:hidden" data-ended-actions="">
          {agent.interrupted?.reasonKey && <p className="m-0 basis-full text-caption text-muted" data-interruption-reason="">{t(agent.interrupted.reasonKey)}</p>}
          <EndedActions agent={agent} onResume={resume && canResume(agent) ? (action) => resume(agent, action) : undefined} resuming={resuming === agent.id}
            resumeError={resumeError?.id === agent.id ? resumeError.code : undefined} />
        </div>}
        {/* t-10944: a server the agent started, as its machine noticed it or the agent said: one line, with Preview. */}
        {!agent.closed && <PreviewNotice agentId={agent.id} state={previews?.state} actions={previews?.actions} onPreview={onPreview}
          machineName={(node) => machines.find((m) => m.id === node)?.name ?? node} />}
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
              <TerminalView source={source} label={t('focus-terminal')} dropMachine={live ? machineKey(agent) : undefined} agent={visible(agent.name)} places={typingPlaces(agent)} away={machineAway ? agent.machine : undefined} imageAgent={live ? agent : undefined} />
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
    </div>
  );
}
