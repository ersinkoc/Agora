import { RestartClosed } from './RestartClosed';
import { useEffect, useState } from 'react';
import { t } from '../i18n';
import { noticeText, type ChatLine, type ChatSource } from '../net/chat';
import { forgetWords } from '../net/forget';
import type { Refusal } from '../net/errorText';
import { resumeReasonKey } from '../net/directory';
import { endedWithError, shownExitCode, type AgentTileModel, type ResumeAction } from '../model';
import { ago, duration } from '../net/time';
import { Icon } from './Icon';
import { showsWakesOnMail } from './NoMailChip';
import { StateMark } from './StateBadge';
import { StatusMark } from './kit';
import { visible } from '../net/hidden';

// What a closed agent leaves behind: how it ended, how long it ran, what it changed and how many tokens it used. Its terminal is gone, so this is shown
// in its place, with the ways to look at the work and to clear it from the list.
// #902: the node's give-up notice in a chat agent's conversation (`adapter.gave_up`), the last one said, or undefined. The conversation is
// replaced by this summary once the agent is closed, so the summary says why it ended.
function useGaveUp(source: ChatSource | undefined): ChatLine | undefined {
  const [line, setLine] = useState<ChatLine>();
  useEffect(() => {
    setLine(undefined);
    if (!source) return;
    const sub = source.connect((lines, replace) => setLine((had) => {
      const last = [...lines].reverse().find((l) => l.kind === 'notice' && l.code === 'adapter.gave_up');
      return last ?? (replace ? undefined : had);
    }));
    return () => sub.close();
  }, [source]);
  return line;
}

export function ClosedSummary({ agent, now, source, onReview, onHistory, onFiles, onDismiss, onForget, forgetError, onStart, onResume, resuming, resumeError, onRemoveWorkspace }: {
  agent: AgentTileModel;
  now: number;
  /** A chat agent's conversation: said once closed when the node gave up restarting it (#902). */
  source?: ChatSource;
  onReview?: () => void;
  onHistory?: () => void;
  onFiles?: () => void;
  onDismiss: () => void;
  onForget?: () => void;
  /** ADR-0064 decision 3: the worktree the machine made for it can be removed (it opens the clean-up for that workspace alone). */
  onRemoveWorkspace?: () => void;
  // Why the hub did not forget it (an error code), shown instead of hiding the agent.
  forgetError?: string | Refusal;
  onStart?: () => void;
  // ADR-0060, for an agent that was running when its machine stopped: Resume (its own session) or Start again (a new one there).
  onResume?: (action: ResumeAction) => void;
  resuming?: boolean;
  resumeError?: string;
}) {
  // A non-zero exit code is drawn as an error (a neutral cross and the words, never the green check); the code itself is stated too.
  const gaveUp = useGaveUp(agent.terminal === false || agent.surfaceUnknown ? source : undefined);
  // The node sends exit code 1 when it does not know how the last process ended (#902); its notice then has none, and neither has this.
  const code = gaveUp && gaveUp.params?.exit_code === undefined ? undefined : shownExitCode(agent);
  const failed = endedWithError(agent);
  const stopped = !!agent.interrupted && !failed;
  const ran = agent.startedMs && agent.endedMs ? duration(agent.endedMs - agent.startedMs) : undefined;
  const changes = agent.filesChanged ?? 0;
  const waitsForMail = showsWakesOnMail(agent);
  return (
    <div className="min-h-0 flex-1 overflow-y-auto p-6">
      <div className="mx-auto grid max-w-xl gap-4">
        <div className="flex items-start gap-3">
          {/* An agent stopped with its machine did not finish: a neutral mark and its own words (real-machine run 2026-12-03, RM-20). */}
          {stopped ? <StatusMark state="idle" label={t('interrupted-state')} /> : <span className={failed ? undefined : 'text-finished'}><StateMark state="finished" failed={failed} /></span>}
          <div className="min-w-0">
            <h2 className="m-0 text-base normal-case tracking-normal text-ink">{visible(agent.name)}</h2>
            <p className={`m-0 ${failed ? 'text-ink' : stopped ? 'text-muted' : 'text-finished'}`}>{failed ? t(code === undefined ? 'closed-failed-signal' : 'closed-failed', { code: code ?? 0 }) : stopped ? t('interrupted-state') : t('closed-ok')}</p>
          </div>
        </div>
        {gaveUp && <p className="m-0" data-gave-up>{noticeText(gaveUp, t)}</p>}
        {/* t-13964: the note names Resume, Stop or Start again only where their buttons are (a viewer who may not resume has none;
            the phone has them since t-14000), and an agent that works through requests has no terminal to be gone. */}
        <p className="muted m-0">{t(agent.interrupted ? (!onResume ? 'interrupted-note-plain' : agent.interrupted.stillRunning ? 'interrupted-note-running' : agent.interrupted.resumable ? (agent.interrupted.chatResume === false ? 'interrupted-note' : 'interrupted-note-chat') : 'interrupted-note-new') : agent.restartable?.resumable && onResume ? (agent.terminal === false ? 'closed-note-resume-chat' : 'closed-note-resume') : agent.terminal === false ? 'closed-note-chat' : 'closed-note')}</p>
        {/* t-11462 (ADR-0167 Amendment C): a run its machine keeps for mail says so, with Remove beside it, so a person who closed it
            can keep it closed. */}
        {waitsForMail && <div className="flex flex-wrap items-center gap-2 rounded-m border border-line bg-surface-1 p-3" data-closed-wakes>
          <p className="m-0 min-w-0 flex-1">{t('closed-wakes-on-mail')}</p>
          {onForget && <button type="button" className="button" onClick={onForget}>{t('closed-forget')}</button>}
        </div>}
        <RestartClosed key={agent.id} agent={agent} />
        {agent.interrupted?.stillRunning && onResume && <div className="flex flex-wrap gap-2">
          <button type="button" className="button button--primary" disabled={resuming} onClick={() => onResume('stop')}>{t('action-stop-old')}</button>
        </div>}
        {agent.interrupted && !agent.interrupted.stillRunning && onResume && <div className="flex flex-wrap gap-2">
          {agent.interrupted.resumable && <button type="button" className="button button--primary" disabled={resuming} onClick={() => onResume('resume')}><Icon name="play" className="size-4" />{t('action-resume')}</button>}
          <button type="button" className={agent.interrupted.resumable ? 'button' : 'button button--primary'} disabled={resuming} onClick={() => onResume('again')}>{t('action-start-again')}</button>
        </div>}
        {!agent.interrupted && agent.restartable?.resumable && onResume && <div className="flex flex-wrap gap-2">
          <button type="button" className="button" disabled={resuming} onClick={() => onResume('resume')}><Icon name="play" className="size-4" />{t('action-resume')}</button>
        </div>}
        {resumeError && <p role="alert" className="m-0 text-danger">{t(resumeReasonKey(resumeError))}</p>}
        <dl className="m-0 grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1.5 rounded-m border border-line bg-surface-1 p-4 text-[0.8125rem]">
          <dt className="text-muted">{t('closed-machine')}</dt><dd className="m-0 truncate">{visible(agent.machine)}</dd>
          <dt className="text-muted">{t('closed-folder')}</dt><dd className="m-0 break-all font-mono text-xs">{visible(agent.workspace || agent.project || '—')}</dd>
          {agent.branch && <><dt className="text-muted">{t('closed-branch')}</dt><dd className="m-0 font-mono text-xs">{visible(agent.branch)}</dd></>}
          <dt className="text-muted">{t('closed-ended-label')}</dt><dd className="m-0">{agent.endedMs ? ago(agent.endedMs, now) : t('closed-earlier')}</dd>
          {ran && <><dt className="text-muted">{t('closed-ran-label')}</dt><dd className="m-0">{ran}</dd></>}
          <dt className="text-muted">{t('closed-changes-label')}</dt><dd className="m-0">{changes > 0 ? t('changes-files', { count: changes }) : t('closed-changes-none')}</dd>
          {!!agent.tokens && <><dt className="text-muted">{t('closed-tokens-label')}</dt><dd className="m-0">{t('agent-tokens', { count: agent.tokens })}</dd></>}
        </dl>
        <div className="flex flex-wrap gap-2">
          {onReview && changes > 0 && <button type="button" className="button button--primary" onClick={onReview}>{t('closed-review')}</button>}
          {onHistory && <button type="button" className="button" onClick={onHistory}><Icon name="history" className="size-4" />{t('console-history')}</button>}
          {onFiles && <button type="button" className="button" onClick={onFiles}><Icon name="files" className="size-4" />{t('console-files')}</button>}
          {onStart && <button type="button" className="button" onClick={onStart}><Icon name="plus" className="size-4" />{t('action-start-agent')}</button>}
          <span className="flex-1" />
          <button type="button" className="button" onClick={onDismiss}>{t('closed-dismiss')}</button>
          {onForget && !waitsForMail && <button type="button" className="button" onClick={onForget}>{t('closed-forget')}</button>}
          {onRemoveWorkspace && <button type="button" className="button" onClick={onRemoveWorkspace}><Icon name="trash" className="size-4" />{t('closed-remove-workspace')}</button>}
        </div>
        {forgetError && <p role="alert" className="m-0 text-danger">{forgetWords(forgetError)}</p>}
      </div>
    </div>
  );
}
