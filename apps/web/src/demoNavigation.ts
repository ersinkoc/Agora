import { createContext, useCallback, useEffect, useState } from 'react';
import { phoneScreen } from './phone/nav';
import { isMachinesHash } from './net/paletteExtras';

const visit = (target: string) => { window.location.hash = target; };
export const DemoNavigation = createContext(visit);

// Only screens backed by sample data. Account settings, approvals, clipboard and previews
// still use their actual address and the window's normal sign-in check.
function samplePage(target: unknown): target is string {
  if (typeof target !== 'string') return false;
  if (target === '#/' || isMachinesHash(target)) return true;
  const screen = phoneScreen(target);
  return screen.kind === 'agents' || screen.kind === 'agent' || screen.kind === 'needs'
    || screen.kind === 'more' || screen.kind === 'office' || (screen.kind === 'details' && screen.tab !== 'clipboard');
}

// Keep the real address at #/demo. Back and Forward select a sample screen in this entry only.
// A typed address, or a window with a connection, never takes its route from the demo.
export function useDemoNavigation(active: boolean) {
  const read = () => {
    const page: unknown = window.history.state?.demoPage;
    return samplePage(page) ? page : '#/demo';
  };
  const [page, setPage] = useState(() => active ? read() : '#/demo');
  const go = useCallback((target: string) => {
    if (!active || window.location.hash !== '#/demo' || !samplePage(target)) return visit(target);
    if (target === read()) return;
    window.history.pushState({ demoPage: target }, '');
    setPage(target);
  }, [active]);
  useEffect(() => {
    if (!active) return;
    const restore = () => setPage(read());
    const follow = (event: MouseEvent) => {
      if (event.defaultPrevented || event.button || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
      const link = event.target instanceof Element && event.target.closest('a[href^="#/"]');
      if (!link || link.hasAttribute('target') || link.hasAttribute('download')) return;
      const target = link.getAttribute('href');
      if (!samplePage(target)) return;
      event.preventDefault();
      go(target);
    };
    restore();
    window.addEventListener('popstate', restore);
    window.addEventListener('click', follow);
    return () => {
      window.removeEventListener('popstate', restore);
      window.removeEventListener('click', follow);
    };
  }, [active, go]);
  return active ? { page, go } : undefined;
}
