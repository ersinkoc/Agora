import { t } from '../i18n';
import { dismissFirst, firstNote, retryFirst, useInstructionVersion, type FirstNote } from '../readyAgent/instruction';

export function FirstMessageLeft({ agentKey, stopped = false }: { agentKey: string; stopped?: boolean }) {
  useInstructionVersion();
  const note = firstNote(agentKey);
  if (!note) return null;
  return <FirstMessageNote note={note} dismiss={() => dismissFirst(agentKey)}
    retry={stopped ? undefined : () => retryFirst(agentKey)} />;
}

export function FirstMessageNote({ note, retry, dismiss }: {
  note: FirstNote; retry?: () => void; dismiss: () => void;
}) {
  const waiting = note.state === 'waiting';
  const words = waiting ? 'ready-first-waiting' : note.state === 'typed' ? 'ready-first-typed'
    : note.state === 'unknown' ? 'ready-first-unknown' : 'ready-first-unsent';
  return (
    <div role="note" data-first-message={note.state} data-first-message-left={note.state === 'typed' ? '' : undefined}
      className="min-w-0 shrink-0 border-b border-line bg-surface-1 px-3 py-2 text-caption text-muted">
      <p className="m-0" role="status">{t(words)}</p>
      {!waiting && <>
        <p dir="auto" className="my-1 max-h-20 overflow-auto whitespace-pre-wrap wrap-anywhere select-text text-body text-ink">{note.text}</p>
        <div className="flex flex-wrap gap-2">
          {note.state === 'unsent' && retry && <button type="button" className="kit-btn kit-btn--sm pointer-coarse:min-h-11"
            data-first-retry="" onClick={retry}>{t('chat-send-again')}</button>}
          <button type="button" className="kit-btn kit-btn--sm pointer-coarse:min-h-11" data-first-dismiss=""
            onClick={dismiss}>{t('team-chat-check-dismiss')}</button>
        </div>
      </>}
    </div>
  );
}
