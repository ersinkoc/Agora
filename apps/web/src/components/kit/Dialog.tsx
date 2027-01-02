import * as Radix from '@radix-ui/react-dialog';
import { createContext, forwardRef, useContext, useMemo, useState } from 'react';
import { restoreDialogFocus } from './dialogFocus';

export { Close, Description, Overlay, Portal, Title, Trigger } from '@radix-ui/react-dialog';

// The menu restores its button before it runs a choice. Remember that button at open, before
// the commit can remove it and before a field in the portal can take focus.
export function origin() {
  const button = typeof document === 'undefined' ? null : document.activeElement;
  if (!(button instanceof HTMLElement) || button === document.body) return;
  const region = button.parentElement?.closest<HTMLElement>('[role="dialog"], [role="alertdialog"], [data-pane], main, aside, nav');
  return { button, region };
}
const Origin = createContext<ReturnType<typeof origin>>(undefined);
/** What opened a dialog whose code came late (`dialogPart`), by then no longer where the keyboard is. For the dialog itself, not for one it opens. */
export const OpenedFrom = createContext<ReturnType<typeof origin>>(undefined);

export function Root(props: Radix.DialogProps) {
  const late = useContext(OpenedFrom);
  const from = useMemo(() => props.open ? late ?? origin() : undefined, [props.open]);
  return <OpenedFrom.Provider value={undefined}><Origin.Provider value={from}><Radix.Root {...props} /></Origin.Provider></OpenedFrom.Provider>;
}

export const Content = forwardRef<HTMLDivElement, Radix.DialogContentProps>(function Content(props, ref) {
  // A closing animation can outlive open=true on the root. Keep the origin until this content unmounts.
  const opened = useContext(Origin);
  const [from] = useState(() => opened ?? origin());
  const close = (event: Event) => {
    // A follow-up question or navigation may already have put the keyboard elsewhere.
    if (document.activeElement !== document.body) { event.preventDefault(); return; }
    if (!from) return;
    // Returning to a text field on touch can reopen the software keyboard over the page.
    const field = from.button.matches('input, textarea') || from.button.isContentEditable;
    if (!field || !window.matchMedia?.('(pointer: coarse)').matches) {
      restoreDialogFocus(event, () => from.button);
    } else if (!from.region) {
      event.preventDefault();
      return;
    }
    const region = from.region;
    if (event.defaultPrevented || !region?.isConnected || region.closest('[inert], [hidden]')) return;
    // Do not put an extra stop in the Tab order or activate another button by guessing.
    const temporary = !region.hasAttribute('tabindex');
    if (temporary) region.tabIndex = -1;
    restoreDialogFocus(event, () => region);
    if (temporary) {
      const undo = () => { if (region.getAttribute('tabindex') === '-1') region.removeAttribute('tabindex'); };
      if (event.defaultPrevented) region.addEventListener('blur', undo, { once: true });
      else undo();
    }
  };
  return <Radix.Content {...props} ref={ref} onCloseAutoFocus={props.onCloseAutoFocus ?? close} />;
});
