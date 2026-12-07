import * as Dialog from '@radix-ui/react-dialog';
import { Button, CopyChip } from '../components/kit';
import { Icon } from '../components/Icon';
import { t } from '../i18n';
import { machineTypingText } from '../components/MachineTyping';
import type { MachineTypingSeen } from './typingOk';

// t-3854 (ADR-0041 Amendment B, A2): "Never ask on this machine" is the machine owner's choice, made on that machine only
// (`agora node typing free`, which rewrites its own policy file). The window never sends it, so nothing that reaches the machine through
// the window or its link can turn asking off. This sheet says what to run there, how to undo it and how to check it, and that a machine
// with a device limited to projects refuses it. ADR-0041 Amendment C (t-3922): above that it says what the machine last reported
// (`reported`; nothing for a machine that has not), as the machine's words and as last known while it is offline. Closing it leaves the bar as it was and gives the keyboard back to the terminal (`onClosed`):
// the dialog's own return would find nothing, since opening it never took the keyboard from the terminal.
export const TYPING_FREE = 'agora node typing free';
export const TYPING_ASK = 'agora node typing ask';
export const TYPING_STATUS = 'agora node typing status';

export function TypingNeverAsk({ open, machine, reported, onClose, onClosed }: { open: boolean; machine?: string; reported?: MachineTypingSeen; onClose: () => void; onClosed: () => void }) {
  const where = machine || t('typing-ok-this-machine');
  return (
    <Dialog.Root open={open} onOpenChange={(o) => { if (!o) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="kit-overlay" />
        <Dialog.Content className="kit-dialog" data-typing-never onCloseAutoFocus={(e) => { e.preventDefault(); onClosed(); }}>
          <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="keyboard" /></span>
          <Dialog.Title className="kit-dialog__title">{t('typing-never-title', { machine: where })}</Dialog.Title>
          <Dialog.Description className="kit-dialog__body">{t('typing-never-body', { machine: where })}</Dialog.Description>
          <div className="typing-never">
            {reported && <span className="font-medium" data-typing-reported={reported.typing.mode}>{machineTypingText(reported.typing, reported.online, reported.lastSeenMs, Date.now())}</span>}
            <span>{t('typing-never-run', { machine: where })}</span>
            <CopyChip text={TYPING_FREE} />
            <span>{t('typing-never-after')}</span>
            <span>{t('typing-never-again')}</span>
            <CopyChip text={TYPING_ASK} />
            <span>{t('typing-never-status')}</span>
            <CopyChip text={TYPING_STATUS} />
            <span className="text-muted">{t('typing-never-team', { machine: where })}</span>
          </div>
          <div className="kit-dialog__actions">
            <Button onClick={onClose}>{t('typing-never-close')}</Button>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
