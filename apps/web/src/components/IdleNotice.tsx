import { useEffect, useState, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { fleetPart } from '../net/fleet';
import { visible } from '../net/hidden';
import { idleLine } from '../net/idleLine';
import { onScreen } from '../net/onScreen';
import { Icon } from './Icon';

/** How long the line stays once the person can see it. */
export const IDLE_LINE_MS = 8000;
const front = () => document.visibilityState === 'visible' && document.hasFocus();
function useFront(): boolean {
  return useSyncExternalStore((l) => {
    window.addEventListener('focus', l); window.addEventListener('blur', l); document.addEventListener('visibilitychange', l);
    return () => { window.removeEventListener('focus', l); window.removeEventListener('blur', l); document.removeEventListener('visibilitychange', l); };
  }, front, () => false);
}

/** t-17930: "agent-5 has finished and is idle", in the place and look of the window's short notices. It takes no focus and goes by itself;
 *  its time runs only while the window is in front and neither the pointer nor the focus is on it. An agent that works again, or that the
 *  person looks at, leaves it. `onOpen`: one agent; `onAll`: where several are seen. */
export function IdleNotice({ agents, onOpen, onAll }: { agents: readonly AgentTileModel[]; onOpen: (id: string) => void; onAll: () => void }) {
  const entries = useSyncExternalStore(idleLine.subscribe, idleLine.get);
  const screen = useSyncExternalStore(onScreen.subscribe, onScreen.get, onScreen.get);
  const inFront = useFront();
  const [over, setOver] = useState(false);
  const [focus, setFocus] = useState(false);
  useEffect(() => {
    const idle = new Set(agents.filter((a) => fleetPart(a) === 'idle').map((a) => a.id));
    idleLine.keep((e) => idle.has(e.agent) && !(inFront && screen.visible.has(e.agent)));
  }, [agents, entries, screen, inFront]);
  // A line that went under the pointer sends no leave: the next one starts afresh.
  const none = entries.length === 0;
  useEffect(() => { if (none) { setOver(false); setFocus(false); } }, [none]);
  const held = over || focus;
  useEffect(() => {
    if (none || held || !inFront) return;
    const timer = setTimeout(idleLine.close, IDLE_LINE_MS);
    return () => clearTimeout(timer);
  }, [entries, none, held, inFront]);
  const one = entries.length === 1 ? agents.find((a) => a.id === entries[0]!.agent) : undefined;
  if (none || (entries.length === 1 && !one)) return null;
  const name = one ? visible(one.name) : '';
  const task = entries[0]!.task;
  return (
    <div role="status" aria-live="polite" data-idle-notice="" className="updated-notice" onPointerEnter={() => setOver(true)} onPointerLeave={() => setOver(false)}
      onFocus={() => setFocus(true)} onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) setFocus(false); }}>
      <span className="updated-notice__text break-words">
        {one ? task ? t('idle-notice-task', { name, task }) : t('idle-notice-one', { name }) : t('idle-notice-many', { count: entries.length })}
      </span>
      <button type="button" className="button" onClick={() => { idleLine.close(); if (one) onOpen(one.id); else onAll(); }}>{t('action-open')}</button>
      <button type="button" className="ide-iconbtn" aria-label={t('app-updated-close')} title={t('app-updated-close')} onClick={idleLine.close}><Icon name="close" /></button>
    </div>
  );
}
