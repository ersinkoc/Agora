import { RestartClosed } from './RestartClosed';
import { Icon } from './Icon';
import { resumeReasonKey } from '../net/directory';
import type { AgentTileModel, ResumeAction } from '../model';
import { t } from '../i18n';

/** Whether an agent that no longer runs can be resumed or started again from here (ADR-0060, ADR-0179). */
export const canResume = (a: AgentTileModel): boolean => !!a.closed && !!(a.interrupted || a.restartable?.resumable);

/** What brings an ended agent back, and why it did not: the same on its summary (the Agents place, the phone) and on its full page
 *  (t-14151). `onResume` is there only where this person may do it. */
export function EndedActions({ agent, onResume, resuming, resumeError }: {
  agent: AgentTileModel;
  onResume?: (action: ResumeAction) => void;
  resuming?: boolean;
  resumeError?: string;
}) {
  return (
    <>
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
    </>
  );
}
