import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { RESTART_BACK_WITHIN_MS, restartAgentsKey, restartErrorKey, restartable } from '../net/nodeRestart';
import type { MachineModel } from '../net/view';
import { Icon } from './Icon';
import { Button } from './kit';
import { isolated } from './pairChoice';

/** Where a restart from the window stands, from what the window sees of the machine after it was sent: its link went away, then a newer
 *  one came up. `waiting` until then, `late` once that took longer than [`RESTART_BACK_WITHIN_MS`]. */
export function restartStage(m: Pick<MachineModel, 'online' | 'linkGen'>, sent: { gen: number; atMs: number; away: boolean }, now: number): 'back' | 'waiting' | 'late' {
  if (m.online && ((m.linkGen ?? 0) > sent.gen || sent.away)) return 'back';
  return now - sent.atMs > RESTART_BACK_WITHIN_MS ? 'late' : 'waiting';
}

// ADR-0019 Amendment D (t-6297 D5): the owner restarts a machine's Agora from its card, without an update. Before anything is sent the
// dialog says what happens to its agents (D4: kept on Linux and macOS, ended and resumed on Windows); Cancel is the focused answer. The
// device signs the decision (`agora-node-restart-v1`) and the machine checks it again. Once sent, the dialog follows the machine: its
// link goes away and comes back as a new one ("Restarted"), or it says after 2 minutes that the machine is not back yet and where to
// look. `onRestart` signs and sends; it rejects with the refusal's code.
export function RestartMachine({ machine, onRestart, onClose }: {
  machine: MachineModel;
  onRestart: (node: string) => Promise<void>;
  onClose: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<{ code: string; retry?: number }>();
  const [sent, setSent] = useState<{ gen: number; atMs: number; away: boolean }>();
  const [now, setNow] = useState(() => Date.now());
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  // Away once after the send: a link that comes back after that is the restarted one, even where the window missed its generation.
  useEffect(() => { if (sent && !sent.away && !machine.online) setSent({ ...sent, away: true }); }, [sent, machine.online]);
  const stage = sent ? restartStage(machine, sent, now) : undefined;
  useEffect(() => {
    if (!sent || stage === 'back') return;
    const id = setInterval(() => setNow(Date.now()), 5000);
    return () => clearInterval(id);
  }, [sent, stage]);
  const stale = !sent && !restartable(machine);
  const send = async () => {
    if (busy) return;
    setBusy(true);
    setFailure(undefined);
    const gen = machine.linkGen ?? 0;
    try {
      await onRestart(machine.id);
      if (mounted.current) { setNow(Date.now()); setSent({ gen, atMs: Date.now(), away: false }); }
    } catch (e) {
      const err = e as { code?: string; params?: Record<string, unknown> };
      const retry = Number(err?.params?.retry_after_s);
      if (mounted.current) setFailure({ code: err?.code ?? 'error', ...(Number.isFinite(retry) && retry > 0 ? { retry } : {}) });
    } finally {
      if (mounted.current) setBusy(false);
    }
  };
  const stageText = stage === 'back' ? t('machine-restart-back') : stage === 'late' ? t('machine-restart-late', { name: isolated(machine.name) }) : t('machine-restart-waiting');
  return (
    <Dialog.Root open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content role="alertdialog" aria-describedby="machine-restart-explain"
          onEscapeKeyDown={(e) => { if (busy) e.preventDefault(); }}
          onPointerDownOutside={(e) => { if (busy) e.preventDefault(); }}
          onOpenAutoFocus={(e) => { e.preventDefault(); (e.currentTarget as HTMLElement).querySelector<HTMLElement>('[data-keep]')?.focus(); }}
          className="kit-dialog fixed left-1/2 top-1/2 z-50 w-[min(30rem,calc(100vw-2rem))] max-h-[calc(100vh-2rem)] -translate-x-1/2 -translate-y-1/2 overflow-auto"
          data-restart-machine>
          <div className="grid gap-3">
            <div className="flex items-start gap-3">
              <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="history" /></span>
              <div className="grid min-w-0 gap-1">
                <Dialog.Title className="m-0 text-base font-semibold tracking-normal text-ink normal-case">
                  {t('machine-restart-title', { name: isolated(machine.name) })}
                </Dialog.Title>
                <p id="machine-restart-explain" className="muted m-0">{t('machine-restart-explain')}</p>
              </div>
            </div>
            <p className="m-0">{t(restartAgentsKey(machine.os), { count: machine.agentsRunning })}</p>
            {sent && <p role={stage === 'late' ? 'alert' : 'status'} className="m-0" data-restart-stage={stage}>{stageText}</p>}
            {failure && <p role="alert" className="m-0 text-danger">
              {failure.code === 'node.restart_too_soon' && failure.retry
                ? t('machine-restart-err-too-soon-in', { seconds: failure.retry })
                : t(restartErrorKey(failure.code))}
            </p>}
            {stale && <p className="muted m-0">{t('machine-restart-stale')}</p>}
            <div className="flex flex-wrap justify-end gap-2">
              <Button data-keep variant="secondary" disabled={busy} onClick={onClose}>{t(sent ? 'machine-restart-close' : 'machine-restart-cancel')}</Button>
              {!sent && <Button variant="primary" disabled={busy || stale} onClick={() => { void send(); }}>{t('machine-restart-confirm')}</Button>}
            </div>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
