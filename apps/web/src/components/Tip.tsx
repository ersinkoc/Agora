import { useEffect, useLayoutEffect, useRef, useState, type FocusEvent as ReactFocusEvent, type HTMLAttributes, type MouseEvent as ReactMouseEvent, type PointerEvent as ReactPointerEvent, type ReactNode, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { claimTip, leaveTip, releaseTip, type TipOwner } from './tipOwner';

// The kit's tooltip: a short label's whole meaning, drawn over the page (a portal, app.css `.tip-bubble`) so a row that clips its content or
// the window's edge never cuts it. It opens on hover, on keyboard focus and on a tap (a tap focuses a focusable chip; a sign inside a
// control opens it without pressing that control), stays open while the pointer is on it (WCAG 1.4.13, hoverable) and while keyboard focus
// holds it (persistent), and Esc, a press elsewhere or a scroll closes it (dismissable). It shows at once with no motion, so reduced motion
// needs nothing of its own. It is hidden from screen readers: the label's accessible name already says the same.
// First the acts-without-asking sign's (ADR-0059, #1004); t-12188 gives it to every chip that carries `data-tip`.

const CONTROL = 'button, a[href], [tabindex], [role="tab"], input, select, textarea';

export function focusVisible(el: Element): boolean {
  try { return el.matches(':focus-visible'); } catch { return true; } // a browser that does not know :focus-visible: show it on any focus
}

/** The tooltip's state for the element `ref` names. `nested`: it sits inside a button or a tab, which must stay the one stop, so it is not
 *  focusable there; the tooltip then opens when that control has keyboard focus, and a tap on it shows it without pressing the control.
 *  Returns the handlers for that element (`own`: its focus or tap ones) and the bubble to render as its child, or null while closed. */
export function useTip(ref: RefObject<HTMLElement | null>, text: string, nested: boolean, mark: Record<string, string> = {}) {
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  // Bumped by a scroll while keyboard focus holds the tooltip open: the bubble is placed again where its label now is.
  const [moved, setMoved] = useState(0);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const pointer = useRef('');
  // The control that holds a nested label (its row, tab or tile).
  const host = () => (nested ? ref.current?.parentElement?.closest<HTMLElement>(CONTROL) ?? null : null);
  // The pointer may move from the label onto its tooltip and stay there: leaving waits a moment, and entering the tooltip keeps it open.
  // While keyboard focus still opens it (the label's own, or its control's), the pointer leaving does not close it (Codex review of #1004).
  const focused = () => {
    const at = document.activeElement;
    if (at && at === ref.current) return true;
    const ctrl = host();
    return !!ctrl && at === ctrl && focusVisible(ctrl);
  };
  // One owner for the label's whole life (tipOwner.ts knows it by identity); its calls go to the latest render's functions.
  const live = useRef(focused);
  live.current = focused;
  const owner = useRef<TipOwner>(undefined);
  owner.current ??= {
    focused: () => live.current(),
    show: () => {
      const el = ref.current;
      if (!el) return;
      claimTip(owner.current!);
      clearTimeout(timer.current);
      setAnchor(el);
    },
    close: () => { clearTimeout(timer.current); setAnchor(null); },
  };
  const self = owner.current;
  const show = self.show;
  const hide = () => { releaseTip(self); self.close(); };
  const leave = () => {
    clearTimeout(timer.current);
    if (focused()) return;
    timer.current = setTimeout(() => { if (!live.current()) leaveTip(self); }, 300);
  };
  useEffect(() => () => { clearTimeout(timer.current); releaseTip(self); }, []);
  // Inside a control: the tooltip follows that control's keyboard focus (not a mouse click, which would only flash it).
  useEffect(() => {
    const ctrl = host();
    if (!ctrl) return;
    // Only the control's own focus: a focus inside it that bubbles up (a dialog that holds the label, say) is not the control's.
    const on = (e: FocusEvent) => { if (e.target === ctrl) { if (focusVisible(ctrl)) show(); else hide(); } };
    const off = (e: FocusEvent) => { if (e.target === ctrl) hide(); };
    ctrl.addEventListener('focusin', on);
    ctrl.addEventListener('focusout', off);
    return () => { ctrl.removeEventListener('focusin', on); ctrl.removeEventListener('focusout', off); };
  }, [nested]);
  // Esc closes it (tipOwner.ts); a scroll would leave it behind, so a scroll closes it too; so does a tap or click anywhere else. One that keyboard focus
  // holds open follows its label instead: a Tab onto a row the list scrolls into view must not close it as it opens.
  useEffect(() => {
    if (!anchor) return;
    const away = (e: PointerEvent) => { const at = e.target as Node | null; if (at && !ref.current?.contains(at) && !(at instanceof Element && at.closest('[data-tip-bubble]'))) hide(); };
    const scrolled = () => { if (focused()) setMoved((n) => n + 1); else hide(); };
    document.addEventListener('pointerdown', away, true);
    window.addEventListener('scroll', scrolled, true);
    return () => { document.removeEventListener('pointerdown', away, true); window.removeEventListener('scroll', scrolled, true); };
  }, [anchor]);
  // A tap on a label inside a row, tab or tile shows what it means and does not press that control (a tap elsewhere on it still does). A
  // mouse click goes to the control as before: hovering already shows the tooltip.
  const tap = nested ? {
    onPointerDown: (e: ReactPointerEvent) => { pointer.current = e.pointerType; },
    onClick: (e: ReactMouseEvent) => { if (pointer.current === 'touch' || pointer.current === 'pen') { e.preventDefault(); e.stopPropagation(); show(); } pointer.current = ''; },
  } : {};
  const focus = { onFocus: show, onBlur: hide };
  const own = nested ? tap : { tabIndex: 0, ...focus };
  return {
    hover: { onMouseEnter: show, onMouseLeave: leave },
    focus,
    own,
    bubble: anchor ? <Bubble key={moved} anchor={anchor} text={text} onEnter={show} onLeave={leave} mark={mark} /> : null,
  };
}

// The tooltip itself, placed under its label (above it at the bottom of the window) and kept inside the window on both sides.
function Bubble({ anchor, text, onEnter, onLeave, mark }: { anchor: HTMLElement; text: string; onEnter: () => void; onLeave: () => void; mark: Record<string, string> }) {
  const ref = useRef<HTMLSpanElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number }>();
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const a = anchor.getBoundingClientRect();
    const b = el.getBoundingClientRect();
    const margin = 8;
    const width = document.documentElement.clientWidth || window.innerWidth;
    const rtl = getComputedStyle(anchor).direction === 'rtl';
    const left = Math.max(margin, Math.min(rtl ? a.right - b.width : a.left, width - b.width - margin));
    // A label inside a bar marked `data-tip-below` (the phone's top bar) opens its tooltip past the whole bar, so it never covers the bar's
    // taller buttons beside the label (Next on the phone's agent screen, t-12188).
    const bar = anchor.closest('[data-tip-below]')?.getBoundingClientRect();
    const row = bar ? { top: Math.min(a.top, bar.top), bottom: Math.max(a.bottom, bar.bottom) } : a;
    const below = row.bottom + 4;
    const top = below + b.height > window.innerHeight - margin ? Math.max(margin, row.top - 4 - b.height) : below;
    setPos({ left, top });
  }, [anchor, text]);
  return createPortal(
    // It is a React child of its label: a press on it must not reach the row or tab that holds the label.
    <span ref={ref} aria-hidden data-tip-bubble {...mark} className="tip-bubble" onMouseEnter={onEnter} onMouseLeave={onLeave} onClick={(e) => e.stopPropagation()} onPointerDown={(e) => e.stopPropagation()} style={pos ? { left: pos.left, top: pos.top } : { left: 0, top: 0, visibility: 'hidden' }}>{text}</span>,
    document.body,
  );
}

/** A chip with its meaning in `text`: outside a control it can be focused (and so tapped) and draws the kit's tooltip (t-12188); `nested`
 *  inside a button or tile, it takes no focus of its own and `text` is the browser's tooltip, as before. It keeps `data-tip` for what
 *  reads the meaning off the page. `as="button"`: a chip that is itself a button (focusable already). */
export function Tipped({ text, nested, as = 'span', children, ...rest }: { text: string; nested?: boolean; as?: 'span' | 'button'; children: ReactNode } & HTMLAttributes<HTMLElement> & Record<`data-${string}`, string | number | boolean | undefined> & { type?: 'button' }) {
  const ref = useRef<HTMLElement>(null);
  const tip = useTip(ref, text, false);
  const pointer = useRef('');
  if (nested) {
    const Tag = as;
    return <Tag {...rest} title={text}>{children}</Tag>;
  }
  // A chip that is itself a button (the unread chip opens Team chat): a tap presses it, so a tap never opens the tooltip. It opens on a mouse
  // or pen's hover and on keyboard focus only. A plain chip opens it on any focus, as a tap focuses it: that is how a touch screen reads it.
  const own = as === 'button'
    ? { onFocus: (e: ReactFocusEvent<HTMLElement>) => { if (focusVisible(e.currentTarget)) tip.focus.onFocus(); }, onBlur: tip.focus.onBlur }
    : {
      tabIndex: 0, ...tip.focus,
      // A tap shows it whether or not the browser focuses a tapped span (agent-249's S1: iOS may not), as a nested sign's tap does.
      // A plain chip takes no onClick or onPointerDown of its own: these come after `rest` and would replace it (a chip that acts is `as="button"`).
      onPointerDown: (e: ReactPointerEvent<HTMLElement>) => { pointer.current = e.pointerType; },
      onClick: () => { if (pointer.current === 'touch' || pointer.current === 'pen') tip.focus.onFocus(); },
    };
  const hover = {
    onPointerEnter: (e: ReactPointerEvent<HTMLElement>) => { if (e.pointerType !== 'touch') tip.hover.onMouseEnter(); },
    onPointerLeave: (e: ReactPointerEvent<HTMLElement>) => { if (e.pointerType !== 'touch') tip.hover.onMouseLeave(); },
  };
  const Tag = as;
  return (
    <Tag ref={ref as RefObject<never>} {...rest} data-tip={text} {...hover} {...own}>
      {children}
      {tip.bubble}
    </Tag>
  );
}
