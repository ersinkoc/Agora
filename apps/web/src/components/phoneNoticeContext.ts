import { createContext, createElement, useCallback, useContext, useRef } from 'react';

/** Phone notices can move bottom-anchored answers without changing a request's own layout key. */
export const PhoneNoticeMoves = createContext<{ subscribe: (listener: () => void) => () => void } | undefined>(undefined);

export const PhoneNoticeArea = createContext<{
  phone: boolean;
  anchor: HTMLElement | null;
  attach: (element: HTMLElement, priority: number) => () => void;
  moved: () => void;
} | undefined>(undefined);

/** Only the window's shared phone host replaces UpdatedToast's old, individual portal. */
export const usePhoneNoticeDocked = () => {
  const area = useContext(PhoneNoticeArea);
  return !!area?.phone && !!area.anchor;
};

/** Frames reserve the ordinary footer row; a composer can use priority1 just above its input. */
export function PhoneNoticeSpace({ priority = 0, legacy = false }: { priority?: number; legacy?: boolean }) {
  const area = useContext(PhoneNoticeArea);
  const attach = area?.phone ? area.attach : undefined;
  const release = useRef<(() => void) | undefined>(undefined);
  const ref = useCallback((node: HTMLDivElement | null) => {
    release.current?.(); release.current = undefined;
    if (node && attach) release.current = attach(node, priority);
  }, [attach, priority]);
  if (area ? !area.phone : !legacy) return null;
  return createElement('div', { ref, 'data-phone-update-slot': '', 'data-phone-notice-space': attach ? '' : undefined });
}
