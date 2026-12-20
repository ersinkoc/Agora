// A small panel beside the control that opened it (t-11669 step 3, agent-272's spec): a glance at more than the control says, never a
// form. Non-modal and in a portal like a menu (layout/Menu.tsx), placed by the same pure rule (layout/placement.ts): below the control
// when it fits, above when that has more room, clamped to the visible viewport. Focus moves into it when it opens (it is a `dialog` with a
// name, so a screen reader says it); Escape or a second press of the control closes it and focus goes back to the control; a press
// elsewhere closes it and leaves focus where the person pressed. Tab from its last item closes it and goes on from the control, and Shift+Tab
// from its first goes back to the control, so the portal does not break the page's order. Press only: nothing opens on hover.
import { DismissableLayer } from '@radix-ui/react-dismissable-layer';
import { useCallback, useEffect, useLayoutEffect, useRef, type ReactNode, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { placeMenu } from '../../layout/placement';

const TABBABLE = 'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

export function Popover({ anchor, label, onClose, align = 'end', className = '', children, ...data }: {
  /** The control that opened it: placed beside it, and focus goes back to it. */
  anchor: RefObject<HTMLElement | null>;
  /** Its name, as a screen reader says it. */
  label: string;
  /** `refocus`: the person closed it by key or by the control, so focus goes back to the control. */
  onClose: (refocus: boolean) => void;
  align?: 'start' | 'end';
  className?: string;
  children: ReactNode;
} & { [key: `data-${string}`]: string | undefined }) {
  const panel = useRef<HTMLDivElement>(null);
  const place = useCallback(() => {
    const el = panel.current;
    const r = anchor.current?.getBoundingClientRect();
    if (!el || !r) return;
    const vv = window.visualViewport;
    const view = vv ? { left: vv.offsetLeft, top: vv.offsetTop, right: vv.offsetLeft + vv.width, bottom: vv.offsetTop + vv.height } : { left: 0, top: 0, right: window.innerWidth, bottom: window.innerHeight };
    el.style.maxHeight = 'none';
    const p = placeMenu(r, { width: el.offsetWidth, height: el.scrollHeight + (el.offsetHeight - el.clientHeight) }, view, align, getComputedStyle(el).direction === 'rtl');
    el.style.left = `${p.left}px`;
    el.style.top = `${p.top}px`;
    el.style.maxHeight = `${p.maxHeight}px`;
  }, [anchor, align]);
  useLayoutEffect(() => {
    place();
    panel.current?.focus();
  }, [place]);
  // It follows its control when the window is resized or something scrolls, and is placed again when what it holds grows or shrinks
  // (a panel that reads its content after opening, such as a job's output, would otherwise keep the place of its first, short state).
  useEffect(() => {
    window.addEventListener('resize', place);
    window.addEventListener('scroll', place, true);
    // Placed on the next frame, never inside the observer's own call: placing sets the panel's max-height, a change of the size it
    // observes, which within its call is a "ResizeObserver loop" page error (WebKit, e2e-reachable machines.job-output).
    let frame = 0;
    const grows = typeof ResizeObserver === 'undefined' || !panel.current ? undefined
      : new ResizeObserver(() => { cancelAnimationFrame(frame); frame = requestAnimationFrame(place); });
    if (grows && panel.current) grows.observe(panel.current);
    return () => { window.removeEventListener('resize', place); window.removeEventListener('scroll', place, true); grows?.disconnect(); cancelAnimationFrame(frame); };
  }, [place]);
  const back = () => anchor.current?.focus();
  return createPortal(
    <DismissableLayer asChild
      onEscapeKeyDown={(e) => { e.preventDefault(); onClose(true); }}
      // The control's own press toggles it (its onClick), so a press on it is not "outside".
      onPointerDownOutside={(e) => { if (anchor.current?.contains(e.target as Node)) e.preventDefault(); else onClose(false); }}
      onFocusOutside={(e) => { if (anchor.current?.contains(e.target as Node)) e.preventDefault(); else onClose(false); }}>
      <div ref={panel} role="dialog" aria-label={label} tabIndex={-1} className={`kit-popover ${className}`} style={{ position: 'fixed', left: 0, top: 0 }} {...data}
        onKeyDown={(e) => {
          if (e.key !== 'Tab') return;
          const items = [...(panel.current?.querySelectorAll<HTMLElement>(TABBABLE) ?? [])];
          const first = items[0];
          const last = items[items.length - 1];
          const at = document.activeElement;
          if (e.shiftKey && (at === panel.current || at === first)) { e.preventDefault(); back(); onClose(false); return; }
          // Focus goes to the control first, so the Tab itself carries on from there to what follows it in the page.
          if (!e.shiftKey && (items.length === 0 || at === last)) { back(); onClose(false); }
        }}>
        {children}
      </div>
    </DismissableLayer>,
    document.body,
  );
}
