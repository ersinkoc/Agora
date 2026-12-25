import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useRef, useState } from 'react';
import type { agora } from '../gen/agora';
import { t } from '../i18n';
import { AFTER_GO_ON, AFTER_WAIT, PAUSE_WAIT_MS } from '../net/agentsPause';
import { refusalSentence } from '../net/errorText';
import { Icon } from './Icon';
import { Button } from './kit';
import { restoreDialogFocus } from './kit/dialogFocus';
import { isolated } from './pairChoice';
import { nameOf, PAUSE_OUTCOME, type PauseDialogProps } from './PauseAgents';

const MINUTE = 60_000;
const WAITS = [1, 5, 15, 30, 60, 120];

// ADR-0210: the pause of a machine's agents before a restart. The machine lists who would pause and what is lost by it; the person may
// change the words the agents get, how long they have and what happens after the restart. This device signs it. Once it is open, the
// panel on the machine's page follows it, so the dialog closes.
export default function PauseAgentsDialog({ machine, agents, actions, project, onClose, returnFocus, fallbackFocus }: PauseDialogProps) {
  const [look, setLook] = useState<agora.v1.AgentsPausePreviewResult.$Properties>();
  const [failure, setFailure] = useState<string>();
  const [message, setMessage] = useState(() => t('pause-message-default'));
  const [minutes, setMinutes] = useState(PAUSE_WAIT_MS / MINUTE);
  const [goOn, setGoOn] = useState(false);
  const [keep, setKeep] = useState(false);
  const [busy, setBusy] = useState(false);
  const mounted = useRef(true);
  const projectId = project?.id ?? '';
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  useEffect(() => {
    let current = true;
    setLook(undefined);
    setFailure(undefined);
    actions.preview(machine.id, projectId).then((l) => {
      if (!current) return;
      setLook(l);
      setGoOn(l.afterRestart === AFTER_GO_ON && !l.goOnRefused);
    }, (e: unknown) => { if (current) setFailure(refusalSentence(e, PAUSE_OUTCOME, machine.name)); });
    return () => { current = false; };
  }, [machine.id, projectId]); // eslint-disable-line react-hooks/exhaustive-deps -- asked once for each machine and project
  const rows = look?.rows ?? [];
  const send = async () => {
    if (busy || !look) return;
    setBusy(true);
    setFailure(undefined);
    try {
      await actions.pause(machine.id, {
        projectId, message: message.trim(), offMessage: t('pause-off-message'), waitMs: minutes * MINUTE, afterRestart: goOn ? AFTER_GO_ON : AFTER_WAIT, saveSetting: keep && !project,
      });
      if (mounted.current) onClose();
    } catch (e) {
      if (mounted.current) { setFailure(refusalSentence(e, PAUSE_OUTCOME, machine.name)); setBusy(false); }
    }
  };
  const windows = /windows/i.test(machine.os);
  return <Dialog.Root open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
      <Dialog.Content aria-describedby="pause-explain" data-pause-agents
        onCloseAutoFocus={(event) => restoreDialogFocus(event, returnFocus, fallbackFocus)}
        onOpenAutoFocus={(e) => { e.preventDefault(); (e.currentTarget as HTMLElement).querySelector<HTMLElement>('[data-keep]')?.focus(); }}
        className="kit-dialog fixed left-1/2 top-1/2 z-50 w-[min(34rem,calc(100vw-2rem))] max-h-[calc(100vh-2rem)] -translate-x-1/2 -translate-y-1/2 overflow-auto">
        <div className="grid min-w-0 grid-cols-1 gap-3 wrap-anywhere">
          <div className="flex items-start gap-3">
            <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="history" /></span>
            <div className="grid min-w-0 gap-1">
              <Dialog.Title className="m-0 text-base font-semibold tracking-normal text-ink normal-case">
                {project ? t('pause-dialog-title-project', { project: isolated(project.name), name: isolated(machine.name) }) : t('pause-dialog-title', { name: isolated(machine.name) })}
              </Dialog.Title>
              <p id="pause-explain" className="muted m-0">{t('pause-dialog-explain')}</p>
            </div>
          </div>
          {!look && !failure && <p role="status" className="muted m-0">{t('pause-looking')}</p>}
          {look && rows.length === 0 && <p className="m-0" data-pause-none>{t('pause-none')}</p>}
          {look && rows.length > 0 && <>
            <ul className="m-0 grid max-h-48 list-none gap-1 overflow-auto p-0" aria-label={t('pause-who')} tabIndex={0}>
              {rows.map((r) => {
                const id = `${machine.id}/${r.agentId ?? ''}`;
                const notes = [
                  r.terminal ? t('pause-who-terminal') : !r.canContinue ? t('pause-who-again') : '',
                  r.jobs ? t('pause-who-jobs', { count: r.jobs }) : '',
                  r.promptsWaiting ? t('pause-who-prompts', { count: r.promptsWaiting }) : '',
                  r.helpersElsewhere?.length ? t('pause-who-helpers', { count: r.helpersElsewhere.length }) : '',
                ].filter(Boolean);
                return <li key={id} className="grid min-w-0" data-pause-who><span className="truncate">{nameOf(agents, id)}</span>
                  {notes.length > 0 && <span className="text-xs text-muted">{notes.join(' ')}</span>}</li>;
              })}
            </ul>
            <label className="grid min-w-0 gap-1">{t('pause-message-label')}
              <textarea className="kit-textarea min-w-0 resize-y" rows={3} dir="auto" maxLength={1000} disabled={busy} value={message} onChange={(e) => setMessage(e.target.value)} /></label>
            <label className="flex flex-wrap items-center gap-2">{t('pause-wait-label')}
              <select value={minutes} disabled={busy} onChange={(e) => setMinutes(Number(e.target.value))}>
                {WAITS.map((m) => <option key={m} value={m}>{t('pause-wait-minutes', { minutes: m })}</option>)}
              </select></label>
            <div className="grid gap-1">
              <label className="flex items-start gap-2"><input type="checkbox" className="mt-1" checked={goOn} disabled={busy || !!look.goOnRefused} onChange={(e) => setGoOn(e.target.checked)} data-pause-go-on />{t('pause-go-on')}</label>
              {look.goOnRefused && <p className="muted m-0 text-xs">{t(look.goOnRefused === 'policy' ? 'pause-go-on-policy' : 'pause-go-on-unknown')}</p>}
              {goOn && windows && <p className="muted m-0 text-xs" data-pause-windows>{t('pause-go-on-windows')}</p>}
              {!project && <label className="flex items-start gap-2"><input type="checkbox" className="mt-1" checked={keep} disabled={busy} onChange={(e) => setKeep(e.target.checked)} />{t('pause-keep-setting')}</label>}
            </div>
            {!look.startsByItself && <p className="m-0" data-pause-no-start>{t('pause-no-start')} <code dir="ltr">agora</code></p>}
            {machine.hubLocal && <p className="m-0" data-pause-hub>{t('pause-hub-machine')}</p>}
          </>}
          {failure && <p role="alert" className="m-0 text-danger">{failure}</p>}
          <div className="dialog-actions flex flex-wrap justify-end gap-2">
            <Button data-keep disabled={busy} onClick={onClose}>{t('pause-dialog-close')}</Button>
            {rows.length > 0 && <Button variant="primary" disabled={busy || !machine.online || message.trim() === ''} onClick={() => { void send(); }}>{t('pause-dialog-confirm')}</Button>}
          </div>
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
