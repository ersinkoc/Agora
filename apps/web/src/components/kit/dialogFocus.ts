export type DialogFocusTarget = () => HTMLElement | null;

export interface DialogReturnFocus {
  returnFocus?: DialogFocusTarget;
  fallbackFocus?: DialogFocusTarget;
}

/** Give Radix's close focus to the opener, or to a stable control when the action disabled or removed it. */
export function restoreDialogFocus(event: Event, returnFocus?: DialogFocusTarget, fallbackFocus?: DialogFocusTarget) {
  for (const getTarget of [returnFocus, fallbackFocus]) {
    const target = getTarget?.();
    if (!target?.isConnected || target.matches(':disabled')) continue;
    target.focus();
    if (target.ownerDocument.activeElement === target) {
      event.preventDefault();
      return;
    }
  }
}
