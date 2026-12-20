import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useRef, type PointerEvent, type ReactNode } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { visible } from '../net/hidden';

/** The history entry an open sheet stands on, so the phone's Back closes the sheet and stays on the page (t-11990). */
const SHEET_STATE = 'agoraSheet';
/** How far down a drag from the grab or the head has to go to close the sheet; a shorter one springs back. */
export const SHEET_SWIPE_CLOSE = 64;

let openSheets = 0;
let skipping = false;
const onSheetEntry = () => !!(history.state as Record<string, unknown> | null)?.[SHEET_STATE];

/** Back from a page an action of the sheet opened lands on the entry the closed sheet stood on (it cannot be taken out from under the
 *  newer one): with no sheet open there, the entry is stepped over, so one Back is one step the person sees. */
function stepOverStale() {
  if (skipping) return;
  skipping = true;
  window.addEventListener('popstate', () => { if (openSheets === 0 && onSheetEntry()) history.back(); });
}

/** The phone's More for an agent card: the card's back (its actions) in a bottom sheet over the list (docs/ux/agent-cards.md section 3).
 *  The list's rows are short on a phone and take no turning card, so the same actions open as a sheet. A tap outside, Escape, a swipe down
 *  from its grab or head, or the phone's Back closes it, and focus returns to the row's More button (the caller). */
export function AgentSheet({ agent, onClose, children }: { agent: AgentTileModel; onClose: () => void; children: ReactNode }) {
  const close = useRef(onClose);
  close.current = onClose;
  // Back: opening pushes one entry on the same address; Back pops it and closes the sheet. Any other close takes the entry back off, so
  // the next Back leaves the page as before. Counted, not per instance, so StrictMode's second mount neither pushes twice nor goes back.
  useEffect(() => {
    stepOverStale();
    openSheets += 1;
    if (!onSheetEntry()) history.pushState({ ...(history.state as object | null), [SHEET_STATE]: true }, '');
    const back = () => { if (!onSheetEntry()) close.current(); };
    window.addEventListener('popstate', back);
    return () => {
      window.removeEventListener('popstate', back);
      openSheets -= 1;
      setTimeout(() => { if (openSheets === 0 && onSheetEntry()) history.back(); }, 0);
    };
  }, []);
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
        <Dialog.Content ref={sheet} className="menu-sheet phone-sheet" aria-describedby={undefined} data-agent-sheet={agent.id}
          onCloseAutoFocus={(e) => { e.preventDefault(); }} onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up}>
          <div className="menu-sheet__grab" data-sheet-drag aria-hidden />
          <Dialog.Title className="sr-only">{t('agent-more-for', { name: visible(agent.name) })}</Dialog.Title>
          {children}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
