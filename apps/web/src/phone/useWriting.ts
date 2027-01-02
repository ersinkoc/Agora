import { useEffect, useState } from 'react';

// A seen page this low or lower has the touch keyboard open (the smallest phone is 568 px high without it).
export const LOW_PX = 560;
// How long after a press is over the bar comes back: the press's own click is delivered by then, and nothing moved under it.
export const PRESS_OVER_MS = 60;

const room = () => window.visualViewport?.height ?? window.innerHeight;
const writes = () => !!document.activeElement?.matches('.phone-pane form textarea') && room() <= LOW_PX;

/** Whether the person writes to the agent with the touch keyboard open (t-19410). True as soon as it is so; false only once no finger is
 *  down and the last press is over, so that a press on Send meets Send and not what comes back where it stood. UI state only. */
export function useWriting(): boolean {
  const [writing, setWriting] = useState(false);
  useEffect(() => {
    let down = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const look = () => {
      clearTimeout(timer);
      if (writes()) setWriting(true);
      else if (!down) timer = setTimeout(() => { if (!writes()) setWriting(false); }, PRESS_OVER_MS);
    };
    const press = () => { down = true; clearTimeout(timer); };
    const over = () => { down = false; look(); };
    const view = window.visualViewport;
    document.addEventListener('pointerdown', press, true);
    document.addEventListener('pointerup', over, true);
    document.addEventListener('pointercancel', over, true);
    document.addEventListener('click', look, true);
    document.addEventListener('focusin', look);
    document.addEventListener('focusout', look);
    view?.addEventListener('resize', look);
    window.addEventListener('resize', look);
    return () => {
      clearTimeout(timer);
      document.removeEventListener('pointerdown', press, true);
      document.removeEventListener('pointerup', over, true);
      document.removeEventListener('pointercancel', over, true);
      document.removeEventListener('click', look, true);
      document.removeEventListener('focusin', look);
      document.removeEventListener('focusout', look);
      view?.removeEventListener('resize', look);
      window.removeEventListener('resize', look);
    };
  }, []);
  return writing;
}
