import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { NODE_BACK_WITHIN_MS, RESTART_BACK_WITHIN_MS, restartAgentsLines, restartable, restartWords } from '../net/nodeRestart';
import type { MachineModel } from '../net/view';
import { Icon } from './Icon';
import { Button } from './kit';
import { restoreDialogFocus, type DialogReturnFocus } from './kit/dialogFocus';
import { isolated } from './pairChoice';
import { stringParams } from '../net/errorText';

/** Where a restart from the window stands, from what the window sees of the machine after it was sent: its link went away, then a newer
 *  one came up. `waiting` until then, `late` once that took longer than [`RESTART_BACK_WITHIN_MS`]. The hub's own machine (t-10673): the
 *  window's link comes back with the new hub before that machine's node is connected to it, so it is `connecting` until the hub lists the
 *  machine online again (a prompt sent before would not go through), and `connecting-late` after [`NODE_BACK_WITHIN_MS`] of that. */
export function restartStage(
  m: Pick<MachineModel, 'online' | 'linkGen' | 'hubLocal'>,
  sent: { gen: number; atMs: number; away: boolean; hubBackAt?: number },
  now: number,
  linkLive = true,
): 'back' | 'waiting' | 'late' | 'connecting' | 'connecting-late' {
  if (m.hubLocal) {
    if (linkLive && sent.away) {
      if (m.online) return 'back';
      return now - (sent.hubBackAt ?? now) > NODE_BACK_WITHIN_MS ? 'connecting-late' : 'connecting';
    }
  } else if (m.online && ((m.linkGen ?? 0) > sent.gen || sent.away)) return 'back';
  return now - sent.atMs > RESTART_BACK_WITHIN_MS ? 'late' : 'waiting';
}

// ADR-0019 Amendment D (t-6297 D5, t-6340): the owner restarts a machine's Agora (or the hub's own machine via HubRestartPlain)
// from its card, without an update. Before anything is sent the dialog says what happens to its agents (D4: kept on Linux and macOS
// but the confined ones, F2662; ended and resumed on Windows); Cancel is the focused answer. Once sent, the dialog follows the machine or hub link going away and
// coming back ("Restarted"), or says after 2 minutes that it is not back yet and where to look. For the hub's own machine it says it waits
// for that machine until the new hub lists it again, and after a minute, calmly, that it has not connected yet (t-10673).
export function RestartMachine({ machine, agents = [], hubCanPlainRestart = false, linkLive = true, onRestart, onClose, returnFocus, fallbackFocus }: {
  machine: MachineModel;
  /** The window's agents, for those of this machine that stop (F2662: confined ones). */
  agents?: readonly AgentTileModel[];
  hubCanPlainRestart?: boolean;
  linkLive?: boolean;
  onRestart: (node: string) => Promise<void>;
  onClose: () => void;
} & DialogReturnFocus) {
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<{ code: string; params?: Record<string, string>; unanswered?: boolean; retry?: number }>();
  const [sent, setSent] = useState<{ gen: number; atMs: number; away: boolean; hubBackAt?: number }>();
  const [now, setNow] = useState(() => Date.now());
  const busyRef = useRef(false);
  const genRef = useRef(0);
  useEffect(() => {
    genRef.current++;
    busyRef.current = false;
    setBusy(false);
    setFailure(undefined);
    setSent(undefined);
    return () => { genRef.current++; busyRef.current = false; };
  }, [machine.id]);
  // Away once after the send: a link that comes back after that is the restarted one, even where the window missed its generation.
  useEffect(() => {
    const down = machine.hubLocal ? !linkLive || !machine.online : !machine.online;
    if (sent && !sent.away && down) setSent({ ...sent, away: true });
    // t-10673: when the new hub answers, from when the window waits for the machine's node.
    if (sent && sent.away && machine.hubLocal && linkLive && sent.hubBackAt === undefined) { setNow(Date.now()); setSent({ ...sent, hubBackAt: Date.now() }); }
  }, [sent, machine.online, machine.hubLocal, linkLive]);
  const stage = sent ? restartStage(machine, sent, now, linkLive) : undefined;
  useEffect(() => {
    if (!sent || stage === 'back') return;
    const id = setInterval(() => setNow(Date.now()), 5000);
    return () => clearInterval(id);
  }, [sent, stage]);
  const stale = !sent && !restartable(machine, hubCanPlainRestart);
  // t-10983: Restart is disabled while the request is out and gone once it is sent, so a keyboard's focus on it falls out of the dialog;
  // when nothing is being sent, it comes back to Close (Cancel).
  const content = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const box = content.current;
    // The focus scope moves a lost focus to the dialog itself; that counts as lost too.
    if (busy || !box || (document.activeElement !== box && box.contains(document.activeElement))) return;
    box.querySelector<HTMLElement>('[data-keep]')?.focus();
  }, [busy, sent]);
  const send = async () => {
    if (busyRef.current) return;
    busyRef.current = true;
    const reqGen = ++genRef.current;
    setBusy(true);
    setFailure(undefined);
    const gen = machine.linkGen ?? 0;
    try {
      await onRestart(machine.id);
      if (genRef.current === reqGen) { setNow(Date.now()); setSent({ gen, atMs: Date.now(), away: false }); }
    } catch (e) {
      const err = e as { code?: string; params?: Record<string, unknown> };
      const retry = Number(err?.params?.retry_after_s);
      if (genRef.current === reqGen) setFailure({ code: err?.code ?? 'error', params: stringParams(e), ...(typeof (e as { unanswered?: unknown })?.unanswered === 'boolean' ? { unanswered: (e as { unanswered: boolean }).unanswered } : {}), ...(Number.isFinite(retry) && retry > 0 ? { retry } : {}) });
    } finally {
      if (genRef.current === reqGen) {
        busyRef.current = false;
        setBusy(false);
      }
    }
  };
  const name = isolated(machine.name);
  const stageText = stage === 'back' ? t('machine-restart-back') : stage === 'late' ? t('machine-restart-late', { name })
    : stage === 'connecting' ? t('machine-restart-connecting', { name }) : stage === 'connecting-late' ? t('machine-restart-connecting-late', { name })
      : t('machine-restart-waiting');
  return (
    <Dialog.Root open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content ref={content} role="alertdialog" aria-describedby="machine-restart-explain"
          onCloseAutoFocus={(event) => restoreDialogFocus(event, returnFocus, fallbackFocus)}
          onEscapeKeyDown={(e) => { if (busy) e.preventDefault(); }}
          onPointerDownOutside={(e) => { if (busy) e.preventDefault(); }}
          onOpenAutoFocus={(e) => { e.preventDefault(); (e.currentTarget as HTMLElement).querySelector<HTMLElement>('[data-keep]')?.focus(); }}
          className="kit-dialog fixed left-1/2 top-1/2 z-50 w-[min(30rem,calc(100vw-2rem))] max-h-[calc(100vh-2rem)] -translate-x-1/2 -translate-y-1/2 overflow-auto"
          data-restart-machine>
          <div className="grid min-w-0 grid-cols-1 gap-3 wrap-anywhere">
            <div className="flex items-start gap-3">
              <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="history" /></span>
              <div className="grid min-w-0 gap-1">
                <Dialog.Title className="m-0 text-base font-semibold tracking-normal text-ink normal-case">
                  {t('machine-restart-title', { name: isolated(machine.name) })}
                </Dialog.Title>
                <p id="machine-restart-explain" className="muted m-0">{t(machine.hubLocal ? 'machine-restart-explain-hub' : 'machine-restart-explain')}</p>
              </div>
            </div>
            <p className="m-0" data-restart-agents>{restartAgentsLines(machine, agents).map(([key, count]) => t(key, { count })).join(' ')}</p>
            {/* t-10983: the status is in the dialog from the start and only its words change, so a screen reader says each stage (one put in
                with its words is often not said). Not back after 2 minutes is an alert of its own. */}
            <p role="status" className={sent && stage !== 'late' ? 'm-0' : 'sr-only'} data-restart-stage={sent && stage !== 'late' ? stage : undefined}>
              {sent && stage !== 'late' ? stageText : ''}
            </p>
            {stage === 'late' && <p role="alert" className="m-0" data-restart-stage="late">{stageText}</p>}
            {failure && <p role="alert" className="m-0 text-danger">
              {failure.code === 'node.restart_too_soon' && failure.retry
                ? t('machine-restart-err-too-soon-in', { seconds: failure.retry })
                : restartWords(failure, machine.name || undefined)}
            </p>}
            {stale && <p className="muted m-0">{t('machine-restart-stale')}</p>}
            <div className="dialog-actions flex flex-wrap justify-end gap-2">
              <Button data-keep variant="secondary" disabled={busy} onClick={onClose}>{t(sent ? 'machine-restart-close' : 'machine-restart-cancel')}</Button>
              {!sent && <Button variant="primary" disabled={busy || stale} onClick={() => { void send(); }}>{t('machine-restart-confirm')}</Button>}
            </div>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
