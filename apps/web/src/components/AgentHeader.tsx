import { createContext, useContext, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import * as Dialog from './kit/Dialog';
import type { AgentTileModel } from '../model';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { AgentAddress } from './AgentAddress';
import type { MenuItem } from '../layout/Menu';
import { AccountChip } from './AccountChip';
import { AsksLessChip } from './AllowAlways';
import { ConfinedChip } from './Confined';
import { HeldTooLong } from './HeldTooLong';
import { ModelChip, SharedChip } from './ModelChip';
import { NoAskBadge, showsNoAsk } from './NoAskBadge';
import { NoMailChip, WakesOnMailChip } from './NoMailChip';
import { RunsInsideChip } from './RunsInside';
import { UnreadChip } from './UnreadChip';
import { Button } from './kit';

// One target per pane. The search, questions and history keep their conversation's state and focus.
const Slot = createContext<((el: HTMLSpanElement | null) => void) | null>(null);
export const ChatHead = createContext<{ slot: HTMLSpanElement | null; scope: string } | undefined>(undefined);
export function HeadFrame({ children, scope }: { scope: string; children: ReactNode }) {
  const [slot, setSlot] = useState<HTMLSpanElement | null>(null);
  return <Slot.Provider value={setSlot}><ChatHead.Provider value={{ slot, scope }}>{children}</ChatHead.Provider></Slot.Provider>;
}
export function ChatSlot() {
  const attach = useContext(Slot);
  return <span className="agent-head-chat" ref={attach} />;
}

// T44: include the facts that can add a line or cause a label to wrap. Never key the dwell on a ticking clock.
export function headerFacts(a?: AgentTileModel) {
  if (!a) return null;
  const h = a.heldTooLong;
  return [a.closed, showsNoAsk(a), a.resumePermissionReason, a.alwaysAllowed?.length, a.confinement, a.confinementOnRestart,
    a.leavesOpen, a.unreadMessages, a.meshReach, h?.files, h?.commits, h?.filesSinceMs, h?.commitsSinceMs];
}

export function HeaderWarnings({ agent, onMail, now, phone, restart }: { restart?: () => void; phone?: boolean; agent: AgentTileModel; onMail?: () => void; now?: number }) {
  // Resizing or wrapping warnings can move an answer even if the request itself did not change.
  const row = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = row.current;
    if (!el || !restart || typeof ResizeObserver === 'undefined') return;
    const host = el.closest('[data-pane], .phone, .ide');
    const elements = [el, ...host?.querySelectorAll<HTMLElement>('[data-pane-head], .phone__top, .agent-phone-status, .phone-tools, .focus-agent-head') ?? []];
    const heights = () => elements.map(part => part.offsetHeight).join(',');
    let previous = heights();
    const observer = new ResizeObserver(() => {
      const current = heights();
      if (current === previous) return;
      previous = current;
      restart();
    });
    elements.forEach(part => observer.observe(part));
    return () => observer.disconnect();
  }, [restart]);
  return <div ref={row} className="agent-warnings" data-agent-info="">
    <span data-chip-slot="no-ask"><NoAskBadge agent={agent} words /></span>
    <span data-chip-slot="asks-less"><AsksLessChip agent={agent} /></span>
    <span data-chip-slot="confined"><ConfinedChip agent={agent} /></span>
    {!phone && <>
      <span data-chip-slot="unread"><UnreadChip agent={agent} onOpen={onMail} /></span>
      <span data-chip-slot="no-mail"><NoMailChip agent={agent} /></span>
      <span data-chip-slot="wakes-on-mail"><WakesOnMailChip agent={agent} /></span>
    </>}
    <HeldTooLong agent={agent} now={now} />
  </div>;
}

export function aboutItem(open: () => void): MenuItem {
  return { label: t('agent-head-about'), icon: 'idCard', run: open };
}

export function AboutAgent({ agent: a, close }: { agent: AgentTileModel; close: () => void }) {
  return <Dialog.Root open onOpenChange={open => { if (!open) close(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="kit-overlay" />
      <Dialog.Content className="kit-dialog grid-cols-1 gap-3" data-agent-about="">
        <Dialog.Title className="kit-dialog__title">{t('agent-head-about')}</Dialog.Title>
        <Dialog.Description className="m-0 wrap-anywhere">{visible(a.name)}</Dialog.Description>
        <AgentFacts agent={a} />
        <Dialog.Close asChild><Button className="justify-self-end">{t('quota-details-close')}</Button></Dialog.Close>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

export function AgentFacts({ agent: a }: { agent: AgentTileModel }) {
  const rows = [
    ['machine', t('team-map-machine'), a.machine], ['project', t('team-map-project'), a.project],
    ['folder', t('start-approval-folder'), a.workspace], ['branch', t('closed-branch'), a.branch],
  ] as const;
  return <>
    <dl title={[a.machine, a.workspace, a.branch].flatMap(value => value ? [visible(value)] : []).join(' · ')} className="m-0 grid min-w-0 gap-2">
      {rows.map(([key, label, value]) => value && <div key={key} data-crumb={key} className="flex flex-wrap justify-between gap-2">
        <dt className="text-muted">{label}</dt><dd className="m-0 min-w-0 wrap-anywhere" dir="auto">{visible(value)}</dd>
      </div>)}
    </dl>
    <div className="flex flex-wrap items-center gap-2 empty:hidden">
      {a.shared && <span className="ide-chip" data-shared-mark="">{t('workspace-shared')}</span>}
      <RunsInsideChip agent={a} /><ModelChip agent={a} /><SharedChip agent={a} /><AccountChip agent={a} />
      {!a.machineId && a.parentName && <span>{t('helper-started-by', { name: visible(a.parentName) })}</span>}
    </div>
    <AgentAddress agent={a} />
  </>;
}
