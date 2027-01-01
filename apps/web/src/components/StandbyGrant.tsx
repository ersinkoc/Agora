import * as Dialog from './kit/Dialog';
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { errorText } from '../net/errorText';
import { takeOverFailureKey, useTakeOverAccess, type TakeOverAccess, type TakeOverFailure } from '../net/standbyGrant';
import { when } from '../net/time';
import type { MachineModel } from '../net/view';
import type { MenuItem } from '../layout/Menu';
import { Icon } from './Icon';
import { Button } from './kit';

// ADR-0086 Amendment B (t-947): on the owner's machine card, whether the machine may take over this Agora, and the menu item and the
// confirm that change it. Offered only where the window can sign the change (the owner of the whole hub, with this device's key) and
// never for the machine the hub runs on.

export interface TakeOverAsk { machine: MachineModel; allow: boolean }

/** Why a change did not happen: the window's own words for the refusals a person can act on, the shared error messages for the rest
 * (another Agora, a malformed permission, a draft that did not match), and a plain "try again" for a code with neither. */
export function failureText(failure: TakeOverFailure, allow = true): string {
  // F519017: the signed permission was sent and no answer came: it may be in force already (the card shows it once the link is back).
  if (typeof failure !== 'string') return t(allow ? 'take-over-unanswered-allow' : 'take-over-unanswered-stop');
  const code = failure;
  const own = takeOverFailureKey(code);
  return own !== 'take-over-failed' ? t(own) : errorText(code) ?? t('take-over-failed');
}

/** The card's menu item for `m` (none where the window cannot change it). */
export function takeOverItems(m: MachineModel, access: TakeOverAccess | undefined, ask: (a: TakeOverAsk) => void): MenuItem[] {
  if (!access || m.hubLocal) return [];
  const allowed = !!m.takeOver?.allowed;
  return [{ label: t(allowed ? 'take-over-menu-stop' : 'take-over-menu-allow'), run: () => ask({ machine: m, allow: !allowed }) }];
}

/** The card's line while the machine may take over. */
export function TakeOverLine({ m }: { m: MachineModel }) {
  if (!m.takeOver?.allowed) return null;
  return <p className="m-0 flex items-center gap-1.5 text-xs text-muted" data-take-over>
    <Icon name="restore" className="size-3.5 shrink-0" />{t('take-over-line')}
  </p>;
}

/** ADR-0086 step 4 (t-947 4d-4): how the machine's standby copy follows, on its card (the owner's window only: nothing otherwise, and
 * nothing for a machine that keeps no copy). "Behind" says since when, when that is known. */
export function StandbyFollowingLine({ m, now, owner, confirmAddressFirst }: { m: MachineModel; now: number; owner?: boolean; confirmAddressFirst?: boolean }) {
  const f = m.following;
  if (!f) return null;
  const text = f.state === 'up-to-date' ? t('standby-following-up-to-date')
    : f.state === 'behind' ? (f.sinceMs ? t('standby-following-behind-since', { when: when(f.sinceMs, now) }) : t('standby-following-behind'))
      : t('standby-following-not-connected');
  // A fact, never amber ("needs you" only, ADR-0102): up to date in the muted tone, behind or not connected in the ink with a sign.
  const tone = f.state === 'up-to-date' ? 'text-muted' : 'text-ink';
  return <>
    <p className={`m-0 flex items-center gap-1.5 text-xs ${tone}`} data-standby-following={f.state}>
      <Icon name={f.state === 'up-to-date' ? 'restore' : 'warn'} className="size-3.5 shrink-0" />{text}
    </p>
    {owner && <p className="m-0 text-xs text-muted wrap-anywhere" data-standby-check>
      {m.notReady === '' ? t('standby-ready')
        : m.notReady && !confirmAddressFirst ? t('standby-not-ready', { reason: m.notReady, name: visible(m.name) })
          : t(confirmAddressFirst ? 'standby-check-address' : 'standby-check', { name: visible(m.name) })}
    </p>}
  </>;
}

/** ADR-0032: why an offline machine that is reached over SSH cannot be (the owner's window only). */
export function TunnelLine({ m }: { m: MachineModel }) {
  return m.tunnel ? <p className="m-0 text-xs text-muted wrap-anywhere" data-tunnel={m.tunnel}>{t('machine-tunnel', { reason: m.tunnel })}</p> : null;
}

/** Whether to warn the owner: there is a standby machine, and none of them is up to date. */
export function noStandbyUpToDate(machines: readonly MachineModel[]): boolean {
  const standbys = machines.filter((m) => m.following);
  return standbys.length > 0 && standbys.every((m) => m.following?.state !== 'up-to-date');
}

/** The owner's warning on the machines page when no standby machine is up to date (see [`noStandbyUpToDate`]). */
export function StandbyWarning({ machines }: { machines: readonly MachineModel[] }) {
  if (!noStandbyUpToDate(machines)) return null;
  // A risk to what the owner keeps: the danger tone, as risky choices are (visual-language.md §2).
  return <p role="status" data-standby-warning className="m-0 flex items-center gap-2 text-sm text-danger">
    <Icon name="warn" className="size-4 shrink-0" />{t('standby-warning')}
  </p>;
}

/** The confirm: what changes, Cancel first with the focus, then the change, signed by this device and sent only on its press. */
export function TakeOverConfirm({ ask, onClose }: { ask: TakeOverAsk; onClose: () => void }) {
  const access = useTakeOverAccess();
  const hasAccess = !!access;
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<TakeOverFailure | undefined>();
  const content = useRef<HTMLDivElement>(null);
  const busyRef = useRef(false);
  const genRef = useRef(0);
  useEffect(() => {
    genRef.current++;
    busyRef.current = false;
    setBusy(false);
    setFailed(undefined);
    return () => { genRef.current++; busyRef.current = false; };
  }, [ask.machine.id, ask.allow, hasAccess]);
  const name = visible(ask.machine.name);
  const go = async () => {
    if (!access || busyRef.current) return;
    busyRef.current = true;
    const gen = ++genRef.current;
    setBusy(true);
    setFailed(undefined);
    try {
      const code = await access.set(ask.machine.id, ask.allow);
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
        <Dialog.Content ref={content} data-take-over-confirm /* with large text its icon stands over the words */ aria-describedby="take-over-body"
          onOpenAutoFocus={(e) => { e.preventDefault(); content.current?.querySelector<HTMLButtonElement>('[data-take-over-cancel]')?.focus({ focusVisible: true, preventScroll: true } as FocusOptions); }}
          onEscapeKeyDown={(e) => { if (busy) e.preventDefault(); }}
          onPointerDownOutside={(e) => { if (busy) e.preventDefault(); }}
          onKeyDown={(e) => { if (e.key === 'Escape' || (!e.ctrlKey && !e.metaKey && !e.altKey && e.key.length === 1)) e.stopPropagation(); }}
          className="@container fixed left-1/2 top-1/2 z-50 grid max-h-[calc(100dvh-2rem)] w-[min(30rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 grid-cols-[auto_minmax(0,1fr)] items-start gap-x-3 gap-y-1 overflow-auto rounded-l border border-line bg-surface-raised p-5 max-[13rem]:p-3 text-ink shadow-pop">
          <span aria-hidden className={`kit-chip row-span-2 @max-[10rem]:col-span-2 @max-[10rem]:row-span-1 ${ask.allow ? 'kit-tone-accent' : 'kit-tone-plain'}`}><Icon name="restore" /></span>
          <Dialog.Title className="m-0 min-w-0 break-words text-title font-semibold normal-case tracking-normal text-ink @max-[10rem]:col-span-2">
            {t(ask.allow ? 'take-over-allow-title' : 'take-over-stop-title', { name })}
          </Dialog.Title>
          <div id="take-over-body" className="col-start-2 m-0 min-w-0 wrap-anywhere text-muted @max-[10rem]:col-span-2 @max-[10rem]:col-start-1">
            <p className="m-0">{t(ask.allow ? 'take-over-allow-body' : 'take-over-stop-body', { name })}</p>
            {failed && <p role="alert" className="m-0 mt-1 text-danger">{failureText(failed, ask.allow)}</p>}
          </div>
          <div className="col-span-2 mt-4 flex flex-wrap justify-end gap-2">
            <Button data-take-over-cancel disabled={busy} onClick={onClose}>{t('take-over-cancel')}</Button>
            <Button variant={ask.allow ? 'primary' : 'secondary'} disabled={busy || !access} onClick={() => void go()}>
              {t(ask.allow ? 'take-over-allow-confirm' : 'take-over-stop-confirm')}
            </Button>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
