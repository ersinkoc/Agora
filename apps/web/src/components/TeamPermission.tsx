// ADR-0155 slice 2 (t-2128): what the project's leader may do, as the owner sees and changes it in the Team tab. A role grants nothing;
// only the owner's permission does, for the leader's current run, for the actions it names, until it ends (its time, Remove, or a new
// leader). The window signs it with this device's key (net/teamGrant.ts) and the machine that keeps the team checks it. Words follow
// the UI vocabulary: "permission", never "grant".
import * as Dialog from '@radix-ui/react-dialog';
import { useId, useState } from 'react';
import { t } from '../i18n';
import { DEFAULT_GRANT_ACTIONS, DEFAULT_GRANT_HOURS, GRANT_ACTIONS, type GrantAction } from '../net/teamGrant';
import type { TeamError } from '../net/teamActions';
import { Icon } from './Icon';
import { TeamRefusalNote } from './TeamRefusalNote';
import { Button } from './kit';

/** The actions the dialog offers. `move_on_quota` only where the board's writer acts on it (`moveOnQuota`), on a row of its own. */
export const OFFERED_ACTIONS: readonly GrantAction[] = ['create', 'give', 'take_back_stale'];
/** The lengths the dialog offers, in hours (the writer keeps at most 24). */
export const PERMISSION_HOURS: readonly number[] = [1, 2, 4, 8, 12, 24];

export interface PermissionChoice { actions: GrantAction[]; hours: number; includeSkipPermissions: boolean }

/** The dialog that gives (or renews) the leader's permission. `initial` is the permission in force when renewing. */
export function PermissionDialog({ leader, initial, moveOnQuota, busy, error, onConfirm, onClose }: {
  leader: string; initial?: { actions: readonly string[]; includeSkipPermissions: boolean }; busy: boolean; error?: TeamError;
  /** ADR-0156 decision 10 (t-2156): the board's writer acts on `move_on_quota`, so the dialog offers it (never ticked by default). */
  moveOnQuota?: boolean;
  onConfirm: (choice: PermissionChoice) => void; onClose: () => void;
}) {
  // The grant's byte order, whatever order they were ticked in.
  const offered: readonly GrantAction[] = GRANT_ACTIONS.filter((a) => OFFERED_ACTIONS.includes(a) || (moveOnQuota && a === 'move_on_quota'));
  const [actions, setActions] = useState<readonly GrantAction[]>(() =>
    initial ? offered.filter((a) => initial.actions.includes(a)) : DEFAULT_GRANT_ACTIONS);
  const [hours, setHours] = useState(DEFAULT_GRANT_HOURS);
  const [skip, setSkip] = useState(initial?.includeSkipPermissions ?? false);
  const hoursId = useId();
  const toggle = (a: GrantAction) => setActions((now) => now.includes(a) ? now.filter((x) => x !== a) : offered.filter((x) => x === a || now.includes(x)));
  return <Dialog.Root open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-50 bg-surface-0/70 backdrop-blur-sm" />
      <Dialog.Content aria-describedby={undefined} data-team-dialog="permission" aria-busy={busy || undefined}
        onEscapeKeyDown={(e) => { if (busy) e.preventDefault(); }} onPointerDownOutside={(e) => { if (busy) e.preventDefault(); }}
        className="kit-dialog z-[60] w-[min(30rem,calc(100vw-1rem))] max-h-[calc(100dvh-2rem)]">
        <div className="col-span-2 grid min-w-0 gap-3">
          <div className="flex items-start gap-3">
            <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="shared" /></span>
            <Dialog.Title className="kit-dialog__title">{t(initial ? 'team-permission-renew-title' : 'team-permission-title')}</Dialog.Title>
          </div>
          <p className="m-0 text-sm text-muted" dir="auto">{t('team-permission-intro', { agent: leader })}</p>
          <fieldset className="m-0 grid gap-1 border-0 p-0">
            <legend className="mb-1 p-0 text-xs font-medium text-muted">{t('team-permission-actions')}</legend>
            {OFFERED_ACTIONS.map((a) => <label key={a} className="flex min-h-9 items-center gap-2 text-sm pointer-coarse:min-h-11">
              <input type="checkbox" checked={actions.includes(a)} disabled={busy} data-team-permission-action={a} onChange={() => toggle(a)} />
              {t(`team-permission-action-${a}`)}
            </label>)}
            {moveOnQuota && <label className="flex min-h-9 items-start gap-2 text-sm pointer-coarse:min-h-11">
              <input type="checkbox" className="mt-1" checked={actions.includes('move_on_quota')} disabled={busy} data-team-permission-action="move_on_quota"
                onChange={() => toggle('move_on_quota')} />
              <span className="grid gap-0.5">{t('team-permission-action-move_on_quota')}<span className="text-xs text-muted">{t('team-permission-action-move_on_quota-line')}</span></span>
            </label>}
          </fieldset>
          <label className="grid gap-1 text-sm" htmlFor={hoursId}>
            <span className="text-xs font-medium text-muted">{t('team-permission-hours')}</span>
            <select id={hoursId} className="min-h-11 rounded-s border border-line bg-surface-1 px-2 text-sm" value={hours} disabled={busy} data-team-permission-hours=""
              onChange={(e) => setHours(Number(e.target.value))}>
              {PERMISSION_HOURS.map((h) => <option key={h} value={h}>{t('team-permission-hours-value', { hours: h })}</option>)}
            </select>
          </label>
          <label className="flex min-h-9 items-start gap-2 text-sm pointer-coarse:min-h-11">
            <input type="checkbox" className="mt-1" checked={skip} disabled={busy} data-team-permission-skip="" onChange={() => setSkip((s) => !s)} />
            <span className="grid gap-0.5">{t('team-permission-skip')}<span className="text-xs text-muted">{t('team-permission-skip-line')}</span></span>
          </label>
          {error && <TeamRefusalNote error={error} className="m-0 text-sm text-danger" />}
          <div className="flex flex-wrap justify-end gap-2">
            <Button disabled={busy} onClick={onClose}>{t('team-cancel')}</Button>
            <Button variant="primary" disabled={busy || actions.length === 0} data-team-permission-confirm=""
              onClick={() => onConfirm({ actions: [...actions], hours, includeSkipPermissions: skip })}>
              {t(initial ? 'team-permission-renew' : 'team-permission-confirm')}
            </Button>
          </div>
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
