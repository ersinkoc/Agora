import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import {
  autoTakeoverState, DURATIONS_DAYS, listable, MIN_LISTED, onlyVotes, useAutoTakeover, type AutoTakeoverHost, type Listed,
} from '../net/autoTakeover';
import { when } from '../net/time';
import type { MachineModel } from '../net/view';
import { Icon } from './Icon';
import { Button } from './kit';
import { restoreDialogFocus, type DialogReturnFocus } from './kit/dialogFocus';

// ADR-0086 Amendment E (t-3558 S3b): automatic take-over on the owner's Machines place, under the summary. Shown only where the window
// can sign it (the owner of the whole hub, with this device's key, and a hub that states `hub.auto_takeover.v1`) and only when it is on
// or could be (two machines or more allowed to take over). Nothing changes without the owner's press in the dialog.

const nameOf = (machines: readonly MachineModel[], id: string) => visible(machines.find((m) => m.id === id)?.name ?? id);

/** The strip: off with what it would do, or on until its end with the list in order. */
export function AutoTakeoverStrip({ machines, now, onSet, onOff, host: given }: {
  machines: readonly MachineModel[];
  now: number;
  onSet: (opener: HTMLButtonElement) => void;
  onOff: (opener: HTMLButtonElement) => void;
  // The gallery's own example; by default the window's registered one.
  host?: AutoTakeoverHost;
}) {
  const registered = useAutoTakeover();
  const host = given ?? registered;
  const access = host?.access;
  const state = autoTakeoverState(host?.record, now);
  const able = listable(machines);
  if (!access || (!state.on && able.length < MIN_LISTED)) return null;
  return <section aria-labelledby="auto-takeover-title" data-auto-takeover={state.on ? 'on' : 'off'} className="kit-card auto-takeover">
    <span aria-hidden className={`kit-chip ${state.on ? 'kit-tone-accent' : 'kit-tone-plain'}`}><Icon name="restore" /></span>
    <div className="flex min-w-0 flex-1 flex-wrap items-start gap-x-3 gap-y-2">
      <div className="grid min-w-0 flex-[1_1_14rem] gap-1">
        <h2 id="auto-takeover-title" className="m-0 text-sm font-semibold">{t('auto-takeover-title')}</h2>
        {state.on
          ? <>
            <p className="m-0 text-xs text-muted">{t('auto-takeover-on', { when: when(state.untilMs, now) })}</p>
            <ol className="m-0 grid list-none gap-0.5 p-0 text-xs">
              {state.members.map((m, i) => <li key={m.nodeId} className="min-w-0 wrap-anywhere">
                {t('auto-takeover-member', { n: i + 1, name: nameOf(machines, m.nodeId), role: m.candidate ? 'candidate' : 'voter' })}
              </li>)}
            </ol>
          </>
          : <p className="m-0 text-xs text-muted">{t('auto-takeover-off', { count: able.length })}</p>}
      </div>
      <div className="flex flex-wrap items-center gap-2">
        {state.on && <Button size="sm" onClick={(event) => onOff(event.currentTarget)}>{t('auto-takeover-turn-off')}</Button>}
        <Button size="sm" variant={state.on ? 'secondary' : 'primary'} onClick={(event) => onSet(event.currentTarget)}>{t(state.on ? 'auto-takeover-change' : 'auto-takeover-set-up')}</Button>
      </div>
    </div>
  </section>;
}

/** One row of the dialog's list: on it or not, and its role. */
interface Row { id: string; on: boolean; candidate: boolean }

/** The rows to start from: the list in force in its order, then the other machines allowed to take over. */
export function startRows(machines: readonly MachineModel[], listed: readonly Listed[]): Row[] {
  const able = listable(machines);
  const known = new Set(able.map((m) => m.id));
  const kept = listed.filter((l) => known.has(l.nodeId)).map((l) => ({ id: l.nodeId, on: true, candidate: l.candidate }));
  const rest = able.filter((m) => !kept.some((k) => k.id === m.id)).map((m) => ({ id: m.id, on: kept.length === 0, candidate: !onlyVotes(m) }));
  return [...kept, ...rest].map((r) => {
    const m = able.find((x) => x.id === r.id);
    return m && onlyVotes(m) ? { ...r, candidate: false } : r;
  });
}

/** The dialog: set the list (machines, order, roles, how long) or take it off. Cancel first with the focus; sent only on the press. */
export function AutoTakeoverDialog({ machines, now, off, onClose, host: given, returnFocus, fallbackFocus }: {
  machines: readonly MachineModel[];
  now: number;
  off?: boolean;
  onClose: () => void;
  host?: AutoTakeoverHost;
} & DialogReturnFocus) {
  const registered = useAutoTakeover();
  const host = given ?? registered;
  const access = host?.access;
  const state = autoTakeoverState(host?.record, now);
  const [rows, setRows] = useState<Row[]>(() => startRows(machines, state.on ? state.members : []));
  const [days, setDays] = useState<number>(DURATIONS_DAYS[0]);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | undefined>();
  const content = useRef<HTMLDivElement>(null);
  const busyRef = useRef(false);
  const genRef = useRef(0);
  const hasAccess = !!access;
  useEffect(() => {
    genRef.current++;
    busyRef.current = false;
    setBusy(false);
    setFailed(undefined);
    return () => { genRef.current++; busyRef.current = false; };
  }, [!!off, hasAccess]);
  const chosen = rows.filter((r) => r.on);
  const ready = off || (chosen.length >= MIN_LISTED && chosen.some((r) => r.candidate));
  const move = (i: number, by: -1 | 1) => setRows((rs) => {
    const j = i + by;
    if (j < 0 || j >= rs.length) return rs;
    const next = [...rs];
    [next[i], next[j]] = [next[j]!, next[i]!];
    return next;
  });
  const change = (i: number, patch: Partial<Row>) => setRows((rs) => rs.map((r, k) => (k === i ? { ...r, ...patch } : r)));
  const go = async () => {
    if (!access || busyRef.current || !ready) return;
    busyRef.current = true;
    const gen = ++genRef.current;
    setBusy(true);
    setFailed(undefined);
    try {
      const code = await access.set(off ? null : chosen.map((r) => ({ nodeId: r.id, candidate: r.candidate })), days);
      if (genRef.current !== gen) return;
      if (code === undefined) onClose(); else setFailed(code);
    } catch {
      if (genRef.current === gen) setFailed('take-over-failed');
    } finally {
      if (genRef.current === gen) { busyRef.current = false; setBusy(false); }
    }
  };
  return (
    <Dialog.Root open onOpenChange={(o) => { if (!o && !busy) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content ref={content} data-auto-takeover-dialog aria-describedby="auto-takeover-body"
          onCloseAutoFocus={(event) => restoreDialogFocus(event, returnFocus, fallbackFocus)}
          onOpenAutoFocus={(e) => { e.preventDefault(); content.current?.querySelector<HTMLButtonElement>('[data-auto-takeover-cancel]')?.focus({ focusVisible: true } as FocusOptions); }}
          onEscapeKeyDown={(e) => { if (busy) e.preventDefault(); }}
          onPointerDownOutside={(e) => { if (busy) e.preventDefault(); }}
          onKeyDown={(e) => { if (e.key === 'Escape' || (!e.ctrlKey && !e.metaKey && !e.altKey && e.key.length === 1)) e.stopPropagation(); }}
          className="fixed left-1/2 top-1/2 z-50 grid max-h-[calc(100dvh-2rem)] w-[min(34rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 grid-cols-[auto_minmax(0,1fr)] items-start gap-x-3 gap-y-1 overflow-auto rounded-l border border-line bg-surface-raised p-5 text-ink shadow-pop">
          <span aria-hidden className={`kit-chip row-span-2 ${off ? 'kit-tone-plain' : 'kit-tone-accent'}`}><Icon name="restore" /></span>
          <Dialog.Title className="m-0 min-w-0 break-words text-title font-semibold normal-case tracking-normal text-ink">
            {t(off ? 'auto-takeover-off-title' : 'auto-takeover-set-title')}
          </Dialog.Title>
          <div id="auto-takeover-body" className="col-start-2 m-0 grid min-w-0 gap-3 text-muted">
            <p className="m-0">{t(off ? 'auto-takeover-off-body' : 'auto-takeover-set-body')}</p>
            {!off && <>
              <ol className="@container/takeover m-0 grid min-w-0 list-none gap-1 p-0" aria-label={t('auto-takeover-list')}>
                {rows.map((r, i) => {
                  const m = machines.find((x) => x.id === r.id);
                  const votesOnly = !!m && onlyVotes(m);
                  const name = nameOf(machines, r.id);
                  return <li key={r.id} data-auto-takeover-row={r.id} className="flex flex-wrap items-center gap-2 rounded-s border border-edge bg-surface-0 px-2 py-1.5 text-ink">
                    <label className="flex min-w-0 flex-1 items-center gap-2 @max-[24rem]/takeover:flex-[0_0_100%]">
                      <input type="checkbox" checked={r.on} disabled={busy} onChange={(e) => change(i, { on: e.target.checked })} />
                      <span className="min-w-0 wrap-anywhere text-sm">{name}</span>
                    </label>
                    <select aria-label={t('auto-takeover-role', { name })} className="max-w-full text-xs" value={r.candidate ? 'candidate' : 'voter'}
                      disabled={busy || !r.on || votesOnly} onChange={(e) => change(i, { candidate: e.target.value === 'candidate' })}>
                      <option value="candidate">{t('auto-takeover-role-candidate')}</option>
                      <option value="voter">{t('auto-takeover-role-voter')}</option>
                    </select>
                    <div className="contents @max-[24rem]/takeover:flex @max-[24rem]/takeover:gap-2">
                      <Button size="sm" variant="ghost" data-bare="" aria-label={t('auto-takeover-up', { name })} disabled={busy || i === 0} onClick={() => move(i, -1)}><Icon name="arrowUp" className="size-3.5" /></Button>
                      <Button size="sm" variant="ghost" data-bare="" aria-label={t('auto-takeover-down', { name })} disabled={busy || i === rows.length - 1} onClick={() => move(i, 1)}><Icon name="arrowUp" className="size-3.5 rotate-180" /></Button>
                    </div>
                    {votesOnly && <p className="m-0 basis-full text-xs text-muted">{t('auto-takeover-windows')}</p>}
                  </li>;
                })}
              </ol>
              <fieldset className="m-0 flex flex-wrap items-center gap-3 border-0 p-0 text-sm">
                <legend className="mb-1 p-0 text-xs">{t('auto-takeover-for')}</legend>
                {DURATIONS_DAYS.map((d) => <label key={d} className="flex items-center gap-1.5 text-ink">
                  <input type="radio" name="auto-takeover-days" checked={days === d} disabled={busy} onChange={() => setDays(d)} />{t('auto-takeover-days', { count: d })}
                </label>)}
              </fieldset>
              {!ready && <p className="m-0 text-xs">{t('auto-takeover-need')}</p>}
            </>}
            {failed && <p role="alert" className="m-0 text-danger">{t(failed)}</p>}
          </div>
          <div className="col-span-2 mt-4 flex flex-wrap justify-end gap-2">
            <Button data-auto-takeover-cancel disabled={busy} onClick={onClose}>{t('auto-takeover-cancel')}</Button>
            <Button variant={off ? 'secondary' : 'primary'} disabled={busy || !access || !ready} onClick={() => void go()}>
              {t(off ? 'auto-takeover-off-confirm' : 'auto-takeover-set-confirm')}
            </Button>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
