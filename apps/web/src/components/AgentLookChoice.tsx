import { useEffect, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import { agentKind, type AgentTileModel } from '../model';
import { dialogPart } from './DialogPart';

export interface AgentLookTarget { id: string; name: string; kind: string; accent: string; returnFocus?: () => HTMLElement | null }
const Dialog = dialogPart(() => import('./AgentLookDialog'), ({ target, close }) => ({ title: t('agent-look-choose'), close, returnFocus: target.returnFocus }));
let asked: AgentLookTarget | undefined;
const listeners = new Set<() => void>();
const subscribe = (fn: () => void) => { listeners.add(fn); return () => { listeners.delete(fn); }; };
export function askAgentLook(agent?: AgentTileModel): void {
  if (agent) {
    const active = typeof document === 'undefined' ? null : document.activeElement;
    const element = typeof HTMLElement !== 'undefined' && active instanceof HTMLElement ? active : null;
    const activeBack = element?.closest<HTMLElement>('[data-agent-back]');
    const openBack = (panel: HTMLElement) => {
      const sheet = panel.closest<HTMLElement>('[data-agent-sheet]');
      return panel.dataset.agentBack === agent.id && !panel.closest('[hidden]')
        && (!sheet || sheet.dataset.agentSheet === agent.id && sheet.dataset.state !== 'closed');
    };
    let back = activeBack && openBack(activeBack) ? activeBack : undefined;
    // Safari can leave focus on body or the sheet after a tap. The still-open back identifies its agent and list.
    const activeSheet = element?.closest<HTMLElement>('[data-agent-sheet]');
    if (!back && typeof document !== 'undefined'
      && (!element || element === document.body || activeSheet?.dataset.agentSheet === agent.id)) {
      const backs = [...document.querySelectorAll<HTMLElement>('[data-agent-back]')].filter(openBack);
      back = backs.find(panel => panel.closest('[data-agent-sheet]')) ?? backs[0];
    }
    // Closing a card back recreates More. Resolve it when the chooser closes, in the same list as the outgoing back.
    const waiting = back?.id.startsWith('agent-back-waiting-');
    const origin = element && element !== document.body ? element : null;
    const returnFocus = back ? () => [...document.querySelectorAll<HTMLElement>('[data-agent-more]')].find(el =>
      el.dataset.agentMore === agent.id && !!el.closest('[data-needs-you]') === waiting) ?? origin : origin ? () => origin : undefined;
    asked = { id: agent.id, name: agent.name, kind: agentKind(agent), accent: agent.accent || 'var(--agent-slate)', ...(returnFocus ? { returnFocus } : {}) };
  } else asked = undefined;
  listeners.forEach(fn => fn());
}
/** One lazy dialog above every desktop/phone place; choosing a menu row only opens its draft. */
export function AgentLookDialogHost({ agents }: { agents: readonly AgentTileModel[] }) {
  const target = useSyncExternalStore(subscribe, () => asked, () => undefined);
  const present = !target || agents.some(agent => agent.id === target.id);
  useEffect(() => { if (!present) askAgentLook(); }, [present]);
  useEffect(() => () => askAgentLook(), []);
  return target && present ? <Dialog key={target.id} target={target} close={() => askAgentLook()} /> : null;
}
