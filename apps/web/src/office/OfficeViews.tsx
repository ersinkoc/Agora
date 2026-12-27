import { preloadRenderer } from './rendererPart';
import { useCallback, useLayoutEffect, useState } from 'react';
import { SegmentedControl } from '../components/kit/SegmentedControl';
import { t } from '../i18n';

type View = 'office' | 'plan' | 'map';

/** Separate preferences keep a narrow phone choice from changing the desktop.
 * The explicit flat address and the full-window shortcut are for this visit. */
export function useOfficeView(device: 'phone' | 'desktop', explicit: boolean) {
  const key = 'agora.office.view.' + device;
  const [view, setView] = useState<View>(() => {
    if (explicit) return device === 'phone' ? 'map' : 'office';
    if (device === 'desktop' && typeof window !== 'undefined' && window.location.hash === '#/machines/map') return 'map';
    try {
      const saved = localStorage.getItem(key) ?? (device === 'desktop' ? localStorage.getItem('agora.map.view') : null);
      if (saved === 'office' || saved === 'plan' || saved === 'map') return saved;
    } catch { /* use the device default */ }
    return device === 'phone' ? 'plan' : 'office';
  });
  // Start alongside the Office module, before it can request the renderer itself.
  useLayoutEffect(() => { if (view === 'office') void preloadRenderer(); }, [view]);
  const choose = useCallback((next: View) => {
    setView(next);
    try { localStorage.setItem(key, next); } catch { /* use it for this visit */ }
  }, [key]);
  return [view, choose, setView] as const;
}

export function OfficeViews({ view, onChange }: { view: View; onChange: (view: View) => void }) {
  // Start the fetch on contact, even before a touch becomes a click. A swipe never changes the view.
  const prepare = ({ target }: { target: EventTarget }) => {
    if (view !== 'office' && target instanceof Element && target.closest('[role=radio]')?.querySelector('[data-office-3d]')) {
      void preloadRenderer();
    }
  };
  return <div data-office-views="" onPointerDown={prepare} onFocus={prepare}>
    <SegmentedControl label={t('shell-place-office')} value={view} onChange={onChange} items={[
      { value: 'office', label: <span data-office-3d="">{t('office-view')}</span> },
      { value: 'plan', label: t('office-plan-view') },
      { value: 'map', label: t('map-panel') },
    ]} />
  </div>;
}
