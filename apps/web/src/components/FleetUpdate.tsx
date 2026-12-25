import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { alreadyThere, fits, fleetOrder, follow, stopAfter, wentBack, type FleetStep } from '../net/fleetUpdate';
import type { UpdateActions, UpdateOffer } from '../net/nodeUpdate';
import type { AgentTileModel } from '../model';
import { updateAgentsLines } from '../net/nodeRestart';
import type { MachineModel } from '../net/view';
import { Icon } from './Icon';
import { Button } from './kit';
import { restoreDialogFocus, type DialogReturnFocus } from './kit/dialogFocus';
import { restartStatus, updateFailureText } from './MachineUpdate';

// ADR-0019 Amendment A decision 8 (t-645 step 3): updating the whole fleet from the window. The dialog lists the machines that can move
// (name, version now and new, the agents that keep running) and the hub's version, each one chosen; Cancel is focused. Then one machine
// at a time: its decision is signed when its turn comes, and the next is asked only after it said `done` and runs the new version. The
// first failure or put-back stops the rest and says where. "Stop after this machine" never stops a machine mid-update. The hub's own
// machine goes last (`hubMachine`); while the window cannot tell which machine that is, the dialog says what an update does there.
// The machines and offers are frozen when the dialog opens; each machine is checked against its live self again before it is asked.
// `autoStart` (ADR-0019 Amendment C, C3c): the rest of "Update everything", already confirmed there, starts at once with every machine.
export function FleetUpdate({ machines, agents = [], entries, hubVersion, hubMachine, actions, onClose, autoStart = false, returnFocus, fallbackFocus }: {
  /** The live machines (their progress and versions as they come). */
  machines: readonly MachineModel[];
  /** The window's agents, for those of each machine that stop (F2662: confined ones). */
  agents?: readonly AgentTileModel[];
  /** The machines and their offers as they were when the dialog opened. */
  entries: readonly { machine: MachineModel; offer: UpdateOffer }[];
  hubVersion: string;
  /** The machine that runs the hub, when the window knows it: updated last. */
  hubMachine?: string;
  actions: UpdateActions;
  onClose: () => void;
  autoStart?: boolean;
} & DialogReturnFocus) {
  const [steps, setSteps] = useState<FleetStep[]>(() => fleetOrder(entries, hubMachine).map((e) => ({ ...e, state: 'waiting' })));
  const [chosen, setChosen] = useState<ReadonlySet<string>>(() => new Set(entries.map((e) => e.machine.id)));
  const [phase, setPhase] = useState<'choose' | 'running' | 'ended'>('choose');
  const [stopping, setStopping] = useState(false);
  const stepsRef = useRef(steps);
  const liveRef = useRef(machines);
  liveRef.current = machines;
  const stoppingRef = useRef(false);
  const startedRef = useRef(false);
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  const commit = (next: FleetStep[]) => { stepsRef.current = next; if (mounted.current) setSteps(next); };
  const end = (next: FleetStep[]) => { commit(next); if (mounted.current) setPhase('ended'); };
  const live = (id: string) => machines.find((m) => m.id === id);
  const usable = steps.filter((s) => chosen.has(s.machine.id) && fits(live(s.machine.id), s.offer));

  // A machine counted done that went back (a put-back said later, or the previous version again): it fails there, and no machine
  // after it is asked. The list with it marked, or undefined.
  const back = (list: FleetStep[]): FleetStep[] | undefined => {
    const at = list.findIndex((s) => wentBack(s, liveRef.current.find((m) => m.id === s.machine.id)));
    return at < 0 ? undefined : stopAfter(list.map((s, j) => (j === at ? { ...s, state: 'failed', code: 'put_back' } : s)), at);
  };

  // Asks the machine at `from` (or the next one that still needs it), unless the run was stopped or a machine done went back.
  const run = async (from: number) => {
    for (let i = from; i < stepsRef.current.length; i++) {
      const list = stepsRef.current;
      const step = list[i];
      if (!step || step.state !== 'waiting') continue;
      if (stoppingRef.current) { end(stopAfter(list, i - 1)); return; }
      const wentBackList = back(list);
      if (wentBackList) { end(wentBackList); return; }
      const now = liveRef.current.find((m) => m.id === step.machine.id);
      if (alreadyThere(now, step.offer)) { commit(list.map((s, j) => (j === i ? { ...s, state: 'skipped' } : s))); continue; }
      if (!fits(now, step.offer)) { end(stopAfter(list.map((s, j) => (j === i ? { ...s, state: 'failed', code: 'stale' } : s)), i)); return; }
      const since = now?.update?.atMs ?? 0;
      commit(list.map((s, j) => (j === i ? { ...s, state: 'sending', since } : s)));
      try {
        await actions.update(step.machine.id, step.offer);
        commit(stepsRef.current.map((s, j) => (j === i ? { ...s, state: 'updating' } : s)));
      } catch (e) {
        const code = (e as { code?: string })?.code ?? 'error';
        end(stopAfter(stepsRef.current.map((s, j) => (j === i ? { ...s, state: 'failed', code } : s)), i));
      }
      return; // the next one is asked when this one is done (below)
    }
    end(stepsRef.current);
  };

  // Follows the machine being updated; once it is done, the next one is asked; a failure stops the rest.
  // A result can arrive while the command is still sending; check it once that step becomes updating, too.
  useEffect(() => {
    if (phase !== 'running') return;
    // A machine done that goes back while another is updated: the one in hand finishes on its machine, nothing after it is asked.
    const marked = back(stepsRef.current);
    if (marked) {
      stoppingRef.current = true;
      setStopping(true);
      if (marked.some((s) => s.state === 'updating' || s.state === 'sending')) commit(marked);
      else { end(marked); return; }
    }
    const list = stepsRef.current;
    const i = list.findIndex((s) => s.state === 'updating');
    const step = list[i];
    if (!step) return;
    const next = follow(step, machines.find((m) => m.id === step.machine.id));
    if (next === step) return;
    const updated = list.map((s, j) => (j === i ? next : s));
    if (next.state === 'failed') end(stopAfter(updated, i));
    else { commit(updated); if (next.state === 'done') void run(i + 1); }
  }, [machines, phase, steps]); // eslint-disable-line react-hooks/exhaustive-deps

  const start = () => {
    if (startedRef.current || phase !== 'choose') return;
    startedRef.current = true;
    const picked = stepsRef.current.filter((s) => usable.includes(s));
    commit(picked);
    setPhase('running');
    void run(0);
  };
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => { if (autoStart) start(); }, []);
  const stop = () => { stoppingRef.current = true; setStopping(true); };
  const toggle = (id: string) => setChosen((cur) => { const next = new Set(cur); if (next.has(id)) next.delete(id); else next.add(id); return next; });

  const failedAt = steps.find((s) => s.state === 'failed');
  const ended = phase === 'ended';
  const summary = !ended ? undefined
    : failedAt ? t('fleet-update-ended-failed', { name: failedAt.machine.name })
      : steps.some((s) => s.state === 'not_sent') ? t('fleet-update-ended-stopped')
        : t('fleet-update-ended-done', { count: steps.length });
  const hubKnown = !!hubMachine && steps.some((s) => s.machine.id === hubMachine);
  const stateText = (s: FleetStep) => {
    switch (s.state) {
      case 'waiting': return t(phase === 'choose' ? 'fleet-update-row-ready' : 'fleet-update-row-waiting');
      case 'sending': return t('machine-update-stage-sent');
      case 'updating': return s.stage === 'restarting' ? restartStatus(live(s.machine.id), s.offer.version, s.since)
        : t(`machine-update-stage-${(s.stage ?? 'sent').replace('_', '-')}`);
      case 'done': return t('machine-update-done', { version: s.offer.version });
      case 'skipped': return t('fleet-update-row-skipped', { version: s.offer.version });
      case 'failed': return s.code === 'stale' ? t('fleet-update-row-stale') : updateFailureText(s.code ?? 'error', s.offer, hubVersion);
      case 'not_sent': return t('fleet-update-row-not-sent');
    }
  };

  return (
    <Dialog.Root open onOpenChange={(open) => { if (!open && phase !== 'running') onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content role="alertdialog" aria-describedby="fleet-update-explain"
          onCloseAutoFocus={(event) => restoreDialogFocus(event, returnFocus, fallbackFocus)}
          onEscapeKeyDown={(e) => { if (phase === 'running') e.preventDefault(); }}
          onPointerDownOutside={(e) => { if (phase === 'running') e.preventDefault(); }}
          onOpenAutoFocus={(e) => { e.preventDefault(); (e.currentTarget as HTMLElement).querySelector<HTMLElement>('[data-keep]')?.focus(); }}
          className="kit-dialog machine-update fleet-update">
          <div className="flex items-start gap-3">
            <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="download" /></span>
            <div className="grid min-w-0 gap-1">
              <Dialog.Title className="m-0 text-base font-semibold tracking-normal text-ink normal-case">
                {t('fleet-update-title', { count: phase === 'choose' ? usable.length : steps.length })}
              </Dialog.Title>
              <p id="fleet-update-explain" className="muted m-0">{t('fleet-update-explain')}</p>
            </div>
          </div>
          <p className="m-0 text-sm">{t('fleet-update-agora-version', { version: hubVersion })}</p>
          <ol className="fleet-update__list m-0 list-none p-0">
            {steps.map((s) => {
              const m = live(s.machine.id) ?? s.machine;
              const fitsNow = fits(m, s.offer);
              const failed = s.state === 'failed';
              return (
                <li key={s.machine.id} className="fleet-update__row" data-state={s.state}>
                  {phase === 'choose'
                    ? <input type="checkbox" aria-label={m.name} checked={chosen.has(s.machine.id) && fitsNow} disabled={!fitsNow} onChange={() => toggle(s.machine.id)} />
                    : <span aria-hidden className={`fleet-update__mark fleet-update__mark--${s.state}`} />}
                  <div className="grid min-w-0 gap-0.5">
                    <span className="truncate">
                      <bdi className="font-medium">{m.name}</bdi>
                      {m.name !== m.id && <> <bdi className="font-mono text-xs text-muted">{m.id}</bdi></>}
                      {' '}<bdi className="font-mono text-xs">{s.machine.build}</bdi> → <bdi className="font-mono text-xs">{s.offer.version}</bdi>
                    </span>
                    <span className="text-xs text-muted">{updateAgentsLines(m, agents).map(([key, count]) => t(key, { count })).join(' ')}</span>
                    {hubKnown && s.machine.id === hubMachine && <span className="text-xs text-muted">{t('fleet-update-row-agora', { version: s.offer.version })}</span>}
                    <span role={failed ? 'alert' : undefined} className={failed ? 'text-xs text-danger' : 'text-xs'}>
                      {phase === 'choose' && !fitsNow ? t('fleet-update-row-stale') : stateText(s)}
                    </span>
                  </div>
                </li>
              );
            })}
          </ol>
          <p className="m-0">{t('machine-update-restarts')}</p>
          {!hubMachine && <p className="muted m-0">{t('fleet-update-agora-note')}</p>}
          {summary && <p role="status" className={failedAt ? 'm-0 text-danger' : 'm-0'}>{summary}</p>}
          <div className="flex flex-wrap justify-end gap-2">
            {phase === 'choose' && <>
              <Button data-keep variant="secondary" onClick={onClose}>{t('machine-update-cancel')}</Button>
              <Button variant="primary" disabled={usable.length === 0} onClick={start}>{t('fleet-update-confirm', { count: usable.length })}</Button>
            </>}
            {phase === 'running' && <Button data-keep variant="secondary" disabled={stopping} onClick={stop}>{t(stopping ? 'fleet-update-stopping' : 'fleet-update-stop')}</Button>}
            {ended && <Button data-keep variant="secondary" onClick={onClose}>{t('machine-update-close')}</Button>}
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
