import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { errorText } from '../net/errorText';
import { takeOverFailureKey, useTakeOverAccess, type TakeOverAccess } from '../net/standbyGrant';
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
export function failureText(code: string): string {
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

/** The confirm: what changes, Cancel first with the focus, then the change, signed by this device and sent only on its press. */
export function TakeOverConfirm({ ask, onClose }: { ask: TakeOverAsk; onClose: () => void }) {
  const access = useTakeOverAccess();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | undefined>();
  const content = useRef<HTMLDivElement>(null);
  const live = useRef(true);
  useEffect(() => () => { live.current = false; }, []);
  const name = visible(ask.machine.name);
  const go = async () => {
    if (!access || busy) return;
    setBusy(true);
    setFailed(undefined);
    const code = await access.set(ask.machine.id, ask.allow);
    if (!live.current) return;
    setBusy(false);
    if (code === undefined) onClose(); else setFailed(code);
  };
  return (
    <Dialog.Root open onOpenChange={(o) => { if (!o && !busy) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content ref={content} data-take-over-confirm aria-describedby="take-over-body"
          onOpenAutoFocus={(e) => { e.preventDefault(); content.current?.querySelector<HTMLButtonElement>('[data-take-over-cancel]')?.focus({ focusVisible: true } as FocusOptions); }}
          onEscapeKeyDown={(e) => { if (busy) e.preventDefault(); }}
          onPointerDownOutside={(e) => { if (busy) e.preventDefault(); }}
          onKeyDown={(e) => { if (e.key === 'Escape' || (!e.ctrlKey && !e.metaKey && !e.altKey && e.key.length === 1)) e.stopPropagation(); }}
          className="fixed left-1/2 top-1/2 z-50 grid max-h-[calc(100dvh-2rem)] w-[min(30rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 grid-cols-[auto_minmax(0,1fr)] items-start gap-x-3 gap-y-1 overflow-auto rounded-l border border-line bg-surface-raised p-5 text-ink shadow-pop">
          <span aria-hidden className={`kit-chip row-span-2 ${ask.allow ? 'kit-tone-accent' : 'kit-tone-plain'}`}><Icon name="restore" /></span>
          <Dialog.Title className="m-0 min-w-0 break-words text-title font-semibold normal-case tracking-normal text-ink">
            {t(ask.allow ? 'take-over-allow-title' : 'take-over-stop-title', { name })}
          </Dialog.Title>
          <div id="take-over-body" className="col-start-2 m-0 min-w-0 text-muted">
            <p className="m-0">{t(ask.allow ? 'take-over-allow-body' : 'take-over-stop-body', { name })}</p>
            {failed && <p role="alert" className="m-0 mt-1 text-danger">{failureText(failed)}</p>}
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
