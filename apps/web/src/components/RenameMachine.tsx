import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import type { MachineModel } from '../net/view';
import { Button } from './kit';
import { isolated } from './pairChoice';

/** ADR-0073 Amendment A (t-6196): the hub's limit on a machine's display name, in characters. */
export const MAX_MACHINE_NAME = 64;

/** The words for a refused rename, by its code. */
export function renameMachineReasonKey(code: string): string {
  if (code === 'protocol.invalid_message') return 'rename-machine-invalid';
  if (code === 'node.unknown') return 'rename-machine-unknown';
  return 'rename-machine-failed';
}

// ADR-0073 Amendment A (t-6196): the owner gives a machine a name of their own. Its id never changes, so its agents, roles, history and
// grants stay tied to it; an empty name shows the host name again. `onRename` answers the error code, or undefined when the hub took it.
export function RenameMachine({ m, onRename, onClose }: {
  m: MachineModel & { displayName?: string };
  onRename: (id: string, name: string) => Promise<string | undefined>;
  onClose: () => void;
}) {
  const [name, setName] = useState(m.displayName ?? '');
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | undefined>();
  const busyRef = useRef(false);
  const genRef = useRef(0);
  useEffect(() => {
    genRef.current++;
    busyRef.current = false;
    setBusy(false);
    setFailed(undefined);
    setName(m.displayName ?? '');
    return () => { genRef.current++; busyRef.current = false; };
  }, [m.id]);
  const tooLong = [...name.trim()].length > MAX_MACHINE_NAME;
  const send = async (value: string) => {
    if (busyRef.current) return;
    busyRef.current = true;
    const gen = ++genRef.current;
    setBusy(true);
    setFailed(undefined);
    try {
      const code = await onRename(m.id, value.trim());
      if (genRef.current !== gen) return;
      if (code === undefined) onClose(); else setFailed(code);
    } finally {
      if (genRef.current === gen) {
        busyRef.current = false;
        setBusy(false);
      }
    }
  };
  const fallback = m.hostname || m.id;
  return (
    <Dialog.Root open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content aria-describedby="rename-machine-explain"
          className="kit-dialog fixed left-1/2 top-1/2 z-50 w-[min(28rem,calc(100vw-2rem))] max-h-[calc(100vh-2rem)] -translate-x-1/2 -translate-y-1/2 overflow-auto">
          <form className="grid min-w-0 gap-3 wrap-anywhere" onSubmit={(e) => { e.preventDefault(); if (!tooLong) void send(name); }}>
            <Dialog.Title className="m-0 text-base font-semibold tracking-normal text-ink normal-case">{t('rename-machine-title', { name: isolated(m.name) })}</Dialog.Title>
            <p id="rename-machine-explain" className="muted m-0">{t('rename-machine-explain', { id: isolated(m.id) })}</p>
            <label className="grid gap-1">
              <span className="text-xs text-muted">{t('rename-machine-label')}</span>
              <input className="min-w-0 py-1" value={name} placeholder={fallback} maxLength={MAX_MACHINE_NAME * 4} autoFocus disabled={busy}
                aria-invalid={tooLong || undefined} onChange={(e) => setName(e.target.value)} data-rename-input />
            </label>
            {tooLong && <span role="alert" className="text-xs text-danger">{t('rename-machine-too-long', { max: MAX_MACHINE_NAME })}</span>}
            {failed && <span role="alert" className="text-xs text-danger">{t(renameMachineReasonKey(failed))}</span>}
            <div className="flex flex-wrap items-center justify-end gap-2">
              {m.displayName && <Button type="button" variant="ghost" className="h-auto min-h-8 max-w-full py-1 whitespace-normal wrap-anywhere pointer-coarse:min-h-11" disabled={busy} onClick={() => void send('')}>{t('rename-machine-use-host', { machine: isolated(fallback) })}</Button>}
              <span className="flex-1" />
              <Button type="button" variant="ghost" disabled={busy} onClick={onClose}>{t('rename-machine-cancel')}</Button>
              <Button type="submit" disabled={busy || tooLong || name.trim() === (m.displayName ?? '')}>{t('rename-machine-save')}</Button>
            </div>
          </form>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
