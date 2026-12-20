import * as Dialog from '@radix-ui/react-dialog';
import type { ReactNode } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { visible } from '../net/hidden';

/** The phone's More for an agent card: the card's back (its actions) in a bottom sheet over the list (docs/ux/agent-cards.md section 3).
 *  The list's rows are short on a phone and take no turning card, so the same actions open as a sheet; a tap outside or Escape closes it,
 *  and focus returns to the row's More button (the caller). */
export function AgentSheet({ agent, onClose, children }: { agent: AgentTileModel; onClose: () => void; children: ReactNode }) {
  return (
    <Dialog.Root open onOpenChange={(o) => { if (!o) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="menu-scrim" />
        <Dialog.Content className="menu-sheet phone-sheet" aria-describedby={undefined} data-agent-sheet={agent.id}
          onCloseAutoFocus={(e) => { e.preventDefault(); }}>
          <div className="menu-sheet__grab" aria-hidden />
          <Dialog.Title className="sr-only">{t('agent-more-for', { name: visible(agent.name) })}</Dialog.Title>
          {children}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
