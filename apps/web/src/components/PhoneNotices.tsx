import { useCallback, useContext, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { PhoneNoticeArea, PhoneNoticeMoves } from './phoneNoticeContext';
export { PhoneNoticeSpace } from './phoneNoticeContext';

const HEIGHT = '--phone-notice-height';

/** The notice DOM stays at the window root. A frame reserves an equal-sized row, so neither focus nor selected copy text is reparented. */
export function PhoneNoticesProvider({ phone, children }: { phone: boolean; children: ReactNode }) {
  const [listeners] = useState(() => new Set<() => void>());
  const [anchors] = useState(() => new Map<HTMLElement, number>());
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const moved = useCallback(() => { for (const listener of [...listeners]) listener(); }, [listeners]);
  const subscribe = useCallback((listener: () => void) => { listeners.add(listener); return () => { listeners.delete(listener); }; }, [listeners]);
  const attach = useCallback((element: HTMLElement, priority: number) => {
    const choose = () => {
      let next: HTMLElement | null = null, highest = -Infinity;
      for (const [node, rank] of anchors) if (node.isConnected && rank >= highest) { next = node; highest = rank; }
      setAnchor(next);
    };
    anchors.set(element, priority); choose();
    return () => { anchors.delete(element); choose(); };
  }, [anchors]);
  const area = useMemo(() => ({ phone, anchor, attach, moved }), [phone, anchor, attach, moved]);
  const moves = useMemo(() => ({ subscribe }), [subscribe]);
  return <PhoneNoticeMoves.Provider value={moves}><PhoneNoticeArea.Provider value={area}>{children}</PhoneNoticeArea.Provider></PhoneNoticeMoves.Provider>;
}

/** One stable owner for all short notices. Only phone layout changes; the desktop keeps its original top/end placement. */
export function WindowNotices({ children }: { children: ReactNode }) {
  const area = useContext(PhoneNoticeArea);
  const ref = useRef<HTMLDivElement>(null);
  const phone = area?.phone, anchor = area?.anchor, moved = area?.moved;
  useLayoutEffect(() => {
    const box = ref.current;
    // A lazy screen may not have a frame yet. Keep the existing, visible window placement until its slot attaches.
    if (!box || !phone || !anchor) return;
    const frame = anchor.closest<HTMLElement>('.phone, .page-frame--phone') ?? anchor.parentElement;
    if (!frame) return;
    const frameSlot = anchor.parentElement === frame || (anchor.parentElement?.classList.contains('contents') && anchor.parentElement.parentElement === frame);
    box.classList.add('window-notices--phone');
    let height = -1, count = -1, lastTop: number | undefined, lastLeft: number | undefined;
    let footer: Element | null = null, main: Element | null = null;
    const resize = typeof ResizeObserver === 'undefined' ? undefined : new ResizeObserver(() => layout(true));
    let frameId = 0, lastWidth = '', lastMaxHeight = '';
    // `observed`: inside the observer's own call, where a new size of the notice box, which it observes too, is a "ResizeObserver loop" page
    // error (WebKit). So the box gets that size on the next frame; the answers are still invalidated at once, before anything is painted.
    const layout = (observed = false) => {
      if (!anchor.isConnected) return;
      // An agent's dock can arrive or leave while this frame, slot and notice all keep the same size.
      const nextFooter = frame.querySelector(':scope > .phone__foot, :scope > .page-frame__phonenav');
      if (nextFooter !== footer) {
        if (footer) resize?.unobserve(footer);
        footer = nextFooter;
        if (footer) resize?.observe(footer);
      }
      const nextMain = frame.querySelector(':scope > main, :scope > .contents > main');
      if (nextMain !== main) {
        if (main) resize?.unobserve(main);
        main = nextMain;
        if (main) resize?.observe(main);
      }
      const width = `${anchor.getBoundingClientRect().width}px`, maxHeight = `${frame.getBoundingClientRect().height * .35}px`;
      if (!observed) { box.style.width = lastWidth = width; box.style.maxHeight = lastMaxHeight = maxHeight; }
      else if (width !== lastWidth || maxHeight !== lastMaxHeight) {
        cancelAnimationFrame(frameId);
        frameId = requestAnimationFrame(moves);
      }
      box.style.right = 'auto';
      const nextHeight = Math.ceil(box.getBoundingClientRect().height), nextCount = box.childElementCount;
      const bottom = !!frameSlot && !footer && nextHeight > 0;
      // Invalidate ready answers before the reserved row changes any bottom-anchored control's coordinates.
      if (nextHeight !== height || nextCount !== count || bottom !== anchor.hasAttribute('data-phone-notice-bottom')) {
        if (height >= 0 || nextHeight > 0) moved?.();
        // A bar or composer already keeps its own bottom inset. A frame without either needs that space below the notice itself.
        anchor.toggleAttribute('data-phone-notice-bottom', bottom);
        anchor.style.setProperty(HEIGHT, `${nextHeight}px`);
        height = nextHeight; count = nextCount;
      }
      const rect = anchor.getBoundingClientRect();
      if (lastTop !== undefined && (rect.top !== lastTop || rect.left !== lastLeft) && height > 0) moved?.();
      lastTop = rect.top; lastLeft = rect.left;
      box.style.top = `${rect.top}px`; box.style.left = `${rect.left}px`;
    };
    const moves = () => layout();
    layout();
    resize?.observe(box); resize?.observe(frame); resize?.observe(anchor);
    // The following footer/composer can grow without resizing the frame itself.
    if (anchor.nextElementSibling) resize?.observe(anchor.nextElementSibling);
    const changed = typeof MutationObserver === 'undefined' ? undefined : new MutationObserver(moves);
    changed?.observe(box, { childList: true });
    changed?.observe(frame, { childList: true });
    if (anchor.parentElement && anchor.parentElement !== frame) changed?.observe(anchor.parentElement, { childList: true });
    window.addEventListener('resize', moves);
    const viewport = window.visualViewport;
    viewport?.addEventListener('resize', moves); viewport?.addEventListener('scroll', moves);
    return () => {
      cancelAnimationFrame(frameId); resize?.disconnect(); changed?.disconnect(); window.removeEventListener('resize', moves);
      viewport?.removeEventListener('resize', moves); viewport?.removeEventListener('scroll', moves);
      if (height > 0) moved?.();
      anchor.style.removeProperty(HEIGHT);
      anchor.removeAttribute('data-phone-notice-bottom');
      box.classList.remove('window-notices--phone');
      for (const name of ['top', 'left', 'right', 'width', 'max-height']) box.style.removeProperty(name);
    };
  }, [phone, anchor, moved]);
  return <div ref={ref} className="window-notices">{children}</div>;
}
