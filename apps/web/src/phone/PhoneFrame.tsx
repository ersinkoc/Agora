// The phone's frame: what the window needs of the phone at any width (whether it is as narrow as one, the frame around its places, the
// bar and the way to More). The phone's screens themselves (Phone.tsx) are a part of their own (DeferredPhone.tsx, t-15604): nothing here
// may import them.
import { createContext, useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from 'react';
import { t } from '../i18n';
import { Icon, type IconName } from '../components/Icon';
import { Button } from '../components/kit';
import { inDesktopApp } from '../net/desktopNotify';
import { IS_MAC } from '../keys/strokes';
import { useMoreNews } from './moreNews';
import { PHONE_AGENTS, PHONE_DETAILS, PHONE_MORE, PHONE_QUERY, openedMoreFrom } from './nav';
import { useRootMark } from '../design/rootMark';
import './phone.css';
import { PhoneNoticeSpace } from '../components/phoneNoticeContext';

const subscribePhone = (cb: () => void) => { const m = typeof window !== 'undefined' ? window.matchMedia?.(PHONE_QUERY) : undefined; m?.addEventListener?.('change', cb); return () => m?.removeEventListener?.('change', cb); };
const isPhone = () => typeof window !== 'undefined' && !!window.matchMedia?.(PHONE_QUERY).matches;
/** Whether the window is as narrow as a phone now, outside a component. */
export const phoneNow = isPhone;
export const usePhone = () => useSyncExternalStore(subscribePhone, isPhone, () => false);

// The visible part of the page: with the touch keyboard open it is shorter than the window (iOS does not resize the page), and the
// bars must stay on screen above the keyboard.
export function useVisibleHeight(enabled = true): { height?: number; top?: number } {
  const [box, setBox] = useState<{ height?: number; top?: number }>({});
  useEffect(() => {
    const vv = window.visualViewport;
    if (!enabled || !vv) return;
    const on = () => setBox({ height: vv.height, top: vv.offsetTop });
    on();
    vv.addEventListener('resize', on);
    vv.addEventListener('scroll', on);
    return () => { vv.removeEventListener('resize', on); vv.removeEventListener('scroll', on); };
  }, [enabled]);
  return box;
}

// ADR-0048 Amendment D: in the Mac desktop app the window's title bar is drawn over the page, so a window made as narrow as a phone
// has its top bar as the title bar: the bar keeps clear of the window's buttons (phone.css) and moves the window from anywhere but its
// controls (`deep`: the app's drag script leaves buttons, links and focusable chips to their own clicks). A browser has no such script.
export const topDrag = (): { 'data-tauri-drag-region'?: 'deep' } => (IS_MAC && inDesktopApp() ? { 'data-tauri-drag-region': 'deep' } : {});

// A place change replaces the page, while the five links stay mounted in their original Tab order.
export const InPhonePlaces = createContext(false);

// Both phone frames put the same connection row immediately below their title bar.
export const PhoneLinkRow = createContext<ReactNode>(null);

/** Fixed phone pages keep the browser's Back behavior when their main content, rather than the document, scrolls. UI state only. */
export const PhonePageScroll = createContext<Map<string, number> | undefined>(undefined);

export function PhonePlaces({ current, needs, children, link = 'live', cached, onRetry }: {
  current?: PhoneTab | 'more'; needs: number; children: ReactNode;
  link?: 'live' | 'connecting' | 'offline'; cached?: boolean; onRetry?: () => void;
}) {
  // Keep the frame even without a bar. A chat room and its list share state, as do the phone and wide Machines pages.
  const machines = current === 'machines';
  const [pageScroll] = useState(() => new Map<string, number>());
  const clickedPage = useRef<string | undefined>(undefined);
  const stopNativePage = useRef<(() => void) | undefined>(undefined);
  useEffect(() => () => stopNativePage.current?.(), []);
  const { height, top } = useVisibleHeight(!!current);
  useRootMark('phone', !!current && !machines);
  // Keep the first connection visible. Once a snapshot exists, a brief reconnect (often on unlock)
  // should not move the page. A retry stays within the same interruption.
  const interrupted = !!cached && link !== 'live';
  const [prolonged, setProlonged] = useState(false);
  useEffect(() => {
    if (!interrupted) { setProlonged(false); return; }
    const timer = window.setTimeout(() => setProlonged(true), 2000);
    return () => window.clearTimeout(timer);
  }, [interrupted]);
  const warning = link === 'live' || (interrupted && !prolonged) ? null : <div role="status" className="phone-link">
    <span className="min-w-0 flex-1">{t(link === 'connecting' ? 'link-connecting' : cached ? 'fleet-offline-stale' : 'link-offline')}</span>
    {link === 'offline' && onRetry && <Button size="sm" onClick={onRetry}>{t('link-retry')}</Button>}
  </div>;
  return <PhonePageScroll.Provider value={pageScroll}><InPhonePlaces.Provider value={!!current}><PhoneLinkRow.Provider value={warning}>
    <div className={!current ? 'contents' : machines ? 'page-frame min-h-screen bg-surface-0 page-frame--phone' : 'phone'}
      onClickCapture={(e) => {
        stopNativePage.current?.();
        clickedPage.current = undefined;
        if (!pageScroll.size || e.button !== 0 || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey || !(e.target instanceof Element)) return;
        const link = e.target.closest('a[href]'), href = link?.getAttribute('href');
        if (link?.hasAttribute('download') || (link?.getAttribute('target') && link.getAttribute('target') !== '_self')) return;
        if (href?.startsWith('#/') && href !== window.location.hash) clickedPage.current = href;
      }}
      onClick={(e) => {
        const href = clickedPage.current; clickedPage.current = undefined;
        if (!href) return;
        // Forget only after this window actually goes there. A canceled draft question or a new tab keeps the saved position.
        if (window.location.hash === href) pageScroll.delete(href);
        else if (!e.defaultPrevented) {
          const event = e.nativeEvent;
          const stop = () => {
            for (const type of ['popstate', 'hashchange']) window.removeEventListener(type, arrived, true);
            window.clearTimeout(timer);
            if (stopNativePage.current === stop) stopNativePage.current = undefined;
          };
          const arrived = () => { if (!event.defaultPrevented && window.location.hash === href) pageScroll.delete(href); stop(); };
          // A native fragment can render after popstate, before hashchange. Clear on the first actual move, before restoring its view.
          const timer = window.setTimeout(stop, 1000);
          for (const type of ['popstate', 'hashchange']) window.addEventListener(type, arrived, { capture: true, once: true });
          stopNativePage.current = stop;
        }
      }}
      style={current && height ? { height, top } : undefined}>
      {children}
      {current && <PhoneNoticeSpace legacy />}
      {current && <div className={machines ? 'page-frame__phonenav' : 'phone__foot'}>
        <nav className="phone__bottom" aria-label={t('phone-nav')}>
          <PhoneBar current={current === 'more' ? undefined : current} needs={needs} />
        </nav>
      </div>}
    </div>
  </PhoneLinkRow.Provider></InPhonePlaces.Provider></PhonePageScroll.Provider>;
}

// ADR-0024 Amendment C, S7a (t-11055): the phone's bottom bar is the six places' five: Home with the Needs you count (the one attention
// badge: principle 4, attention first and once; agent-272's read, F1: the other places carry no count), Agents, Projects, Team chat and
// Machines. Settings opens from Home's header, Start from Agents' header. The screen shown is marked (aria-current). Nothing is said at 0.
export type PhoneTab = 'home' | 'agents' | 'projects' | 'chat' | 'machines';
export function PhoneBar({ current, needs }: { current?: PhoneTab; needs: number }) {
  const tab = (id: PhoneTab, href: string, icon: IconName, label: string, count = 0) => (
    <a key={id} className="phone__nav" href={href} data-phone-tab={id} aria-current={current === id ? 'page' : undefined}
      aria-label={count > 0 ? t('phone-bar-home', { count }) : undefined}>
      <span className="truncate order-last">{label}</span>{count > 0 && " "}
      <span className="relative inline-flex"><Icon name={icon} className="size-5" />{count > 0 ? <span aria-hidden className="phone__badge">{count}</span> : null}</span>
    </a>
  );
  return <>
    {tab('home', '#/', 'home', t('home-title'), needs)}
    {tab('agents', PHONE_AGENTS, 'agents', t('console-agents'))}
    {tab('projects', PHONE_DETAILS.board, 'board', t('shell-place-board'))}
    {tab('chat', PHONE_DETAILS.messages, 'chat', t('ide-tab-messages'))}
    {tab('machines', '#/machines', 'machine', t('shell-place-machines'))}
  </>;
}

// t-4421 (UI round 5, R5-4): More is a page, not a sheet over the bar. S7a (t-11055): the places it listed moved to the bar (Team chat,
// Machines), Home's header (Settings), Agents' header (Start) and an agent's screen (Clipboard, Preview); until their slices it keeps what
// has no place on the phone yet, reached from Home's header: Changes (S7b puts it in a project), Usage and the 3D Office (S7c puts them in
// Machines as Plans and Map) and Lock (S7d puts it in Settings, This window). Each with its live fact while there is one to say.
// t-11613 (the maintainer: nothing he used gets harder to reach): More is one tap from every place of the bar, the ⋯ in its header.
// t-11886: the window's dot and names (TopMore): a preview suggestion not shown yet, or an address an agent asked to open that More has not
// listed (phone/moreNews.ts), both counted as one name.
export function PhoneMoreLink() {
  const { newOffer, previewUnseen } = useMoreNews();
  const label = previewUnseen && newOffer ? t('shell-top-more-new-both') : previewUnseen ? t('shell-top-more-new-preview')
    : newOffer ? t('shell-top-more-new-open') : t('layout-more');
  return <a className="phone-iconbtn" href={PHONE_MORE} onClick={(e) => { if (!e.ctrlKey && !e.metaKey && !e.shiftKey) openedMoreFrom(window.location.hash); }} data-phone-more-link aria-label={label} title={label}>
    <Icon name="more" className="size-5" />
    {(previewUnseen || newOffer) && <span className="ide-iconbtn__dot" {...(previewUnseen ? { 'data-preview-unseen': '' } : {})} {...(newOffer ? { 'data-open-new': '' } : {})} aria-hidden />}
  </a>;
}
