import * as Dialog from '@radix-ui/react-dialog';
import { useRef, type PointerEvent, type ReactNode, type RefObject } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { visible } from '../net/hidden';

/** How far down a drag from the grab or the head has to go to close the sheet; a shorter one springs back. */
export const SHEET_SWIPE_CLOSE = 64;

/** The phone's More for an agent card: the card's back (its actions) in a bottom sheet over the list (docs/ux/agent-cards.md section 3).
 *  The list's rows are short on a phone and take no turning card, so the same actions open as a sheet. A tap outside, Escape, a swipe down
 *  from its grab or head, or the phone's Back (net/backCloses.ts) closes it, and focus returns to the row's More button (the caller). */
export function AgentSheet({ agent, onClose, children }: { agent: AgentTileModel; onClose: () => void; children: ReactNode }) {
  return <PhoneSheet title={t('agent-more-for', { name: visible(agent.name) })} onClose={onClose} data-agent-sheet={agent.id}>{children}</PhoneSheet>;
}

/** The sheet itself, for any phone screen. Without `shownTitle` its title is for a screen reader alone. Focus goes back to
 *  `opener`, or it is the caller's. */
export function PhoneSheet({ title, shownTitle, opener, onClose, children, ...data }: { title: string; shownTitle?: boolean; opener?: RefObject<HTMLElement | null>; onClose: () => void; children: ReactNode; [data: `data-${string}`]: string }) {
  const close = useRef(onClose);
  close.current = onClose;
  // A swipe down from the grab or the head: the sheet follows the finger and closes past SHEET_SWIPE_CLOSE, else springs back.
  const drag = useRef<{ id: number; y: number; dy: number } | null>(null);
  const sheet = useRef<HTMLDivElement>(null);
  const place = (dy: number, settle = false) => {
    const el = sheet.current;
    if (!el) return;
    el.style.transition = settle ? '' : 'none';
    el.style.transform = dy > 0 ? `translateY(${dy}px)` : '';
  };
  const down = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0 || !(e.target as Element).closest('[data-sheet-drag]')) return;
    drag.current = { id: e.pointerId, y: e.clientY, dy: 0 };
  };
  const move = (e: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d || d.id !== e.pointerId) return;
    d.dy = Math.max(0, e.clientY - d.y);
    // Held once it moves, so the finger may leave the grab; a tap on the head's close button stays a tap.
    if (d.dy > 4 && e.currentTarget.hasPointerCapture?.(e.pointerId) === false) e.currentTarget.setPointerCapture?.(e.pointerId);
    place(d.dy);
  };
  const up = (e: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d || d.id !== e.pointerId) return;
    drag.current = null;
    if (e.type === 'pointerup' && d.dy >= SHEET_SWIPE_CLOSE) { close.current(); return; }
    place(0, true);
  };
  return (
    <Dialog.Root open onOpenChange={(o) => { if (!o) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="menu-scrim" />
        <Dialog.Content ref={sheet} className="menu-sheet phone-sheet" aria-describedby={undefined} {...data}
          onCloseAutoFocus={(e) => { e.preventDefault(); opener?.current?.focus(); }} onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up}>
          <div className="menu-sheet__grab" data-sheet-drag aria-hidden />
          <Dialog.Title className={shownTitle ? 'menu-sheet__title' : 'sr-only'} data-sheet-drag={shownTitle ? '' : undefined}>{title}</Dialog.Title>
          {children}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
