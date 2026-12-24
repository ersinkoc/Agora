import { keepDraft } from '../../net/reloadDrafts';
import { useId, useLayoutEffect, useState } from 'react';
import { t } from '../../i18n';
import { ConfirmDialog } from './ConfirmDialog';
import type { DialogFocusTarget } from './dialogFocus';

// The open form still owns its text. Only a flag is needed until it closes.
export function useUnsavedForm(changed: boolean) {
  const id = useId();
  useLayoutEffect(() => {
    if (!changed) return;
    const key = 'open-form:' + id;
    keepDraft(key, true);
    return () => keepDraft(key, undefined);
  }, [changed, id]);
}

/** Guard user dismissal only. Successful actions still call onClose directly.
 * Render the question inside the dialog so a second Escape returns to the form. */
export function useDiscardChanges(changed: boolean | (() => boolean), onClose: () => void, fallbackFocus?: DialogFocusTarget) {
  // Reload checks all forms at the time of the press, without subscribing to each edit.
  useUnsavedForm(changed === true);
  const [from, setFrom] = useState<HTMLElement | null>();
  const requestClose = () => {
    if (from !== undefined) return;
    const dirty = typeof changed === 'function' ? changed() : changed;
    if (!dirty) { onClose(); return; }
    const focused = document.activeElement;
    setFrom(focused instanceof HTMLElement && focused !== document.body ? focused : null);
  };
  const question = from !== undefined && <ConfirmDialog open stacked keepFirst
    title={t('draft-discard-title')} body={typeof changed === 'function' ? t('draft-reload-body') : t('draft-discard-body')}
    cancel={t('draft-keep-editing')} confirm={t('draft-discard')}
    returnFocus={() => from} fallbackFocus={fallbackFocus}
    onCancel={() => setFrom(undefined)} onConfirm={() => { setFrom(undefined); onClose(); }} />;
  return { requestClose, question };
}
