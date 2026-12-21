import { cloneElement, useEffect, useId, useRef, useState, type ReactElement } from 'react';
import { claimTip, leaveTip, releaseTip, type TipOwner } from '../tipOwner';

// A short name or explanation for a control, shown on hover and on keyboard focus, under it (an overlay: the raised surface and the one
// shadow). It is added to the control's description (aria-describedby, after any it already has), so the control keeps its own name.
// WCAG 1.4.13: hover and focus are tracked apart, so it stays while either holds (the pointer leaving a focused control, or focus leaving
// a hovered one, does not close it); the pointer can move onto it (leaving waits a moment); Esc closes it until the next hover or focus.
// It shares one owner with the chips' tooltip (tipOwner.ts): one shows at a time, and Esc closes it before the dialog under it.
export function Tooltip({ text, children }: { text: string; children: ReactElement<{ 'aria-describedby'?: string }> }) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const hover = useRef(false);
  const focus = useRef(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const owner = useRef<TipOwner>(undefined);
  owner.current ??= {
    focused: () => focus.current,
    show: () => { claimTip(owner.current!); setOpen(true); },
    close: () => setOpen(false),
  };
  const self = owner.current;
  const enter = () => { clearTimeout(timer.current); hover.current = true; self.show(); };
  const leave = () => {
    clearTimeout(timer.current);
    timer.current = setTimeout(() => { hover.current = false; if (!focus.current) leaveTip(self); }, 200);
  };
  const onFocus = () => { focus.current = true; self.show(); };
  const onBlur = () => { focus.current = false; if (!hover.current) { releaseTip(self); self.close(); } };
  useEffect(() => () => { clearTimeout(timer.current); releaseTip(self); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const described = [children.props['aria-describedby'], id].filter(Boolean).join(' ');
  return (
    <span className="kit-tip-host" onMouseEnter={enter} onMouseLeave={leave} onFocus={onFocus} onBlur={onBlur}>
      {cloneElement(children, { 'aria-describedby': described })}
      <span id={id} role="tooltip" className="kit-tip" hidden={!open}>{text}</span>
    </span>
  );
}
