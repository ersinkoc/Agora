import * as Dialog from '@radix-ui/react-dialog';
import { t } from '../i18n';
import { Button } from './kit';
import { restoreDialogFocus, type DialogReturnFocus } from './kit/dialogFocus';

/**
 * A yes or no question in the window's own dialog. The browser's `confirm` is not an option: the macOS desktop app's webview shows no
 * question and answers no (t-13191). Cancel has the focus and Escape cancels.
 */
export function AskDialog({ question, action, danger, onYes, onClose, ...focus }: {
  question: string; action: string; danger?: boolean; onYes: () => void; onClose: () => void;
} & DialogReturnFocus) {
  return <Dialog.Root open onOpenChange={(open) => { if (!open) onClose(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
      <Dialog.Content data-ask="" role="alertdialog" aria-describedby={undefined} className="kit-dialog grid-cols-1 gap-4"
        onCloseAutoFocus={(event) => restoreDialogFocus(event, focus.returnFocus, focus.fallbackFocus)}>
        <Dialog.Title className="m-0 text-base font-semibold tracking-normal text-ink normal-case">{question}</Dialog.Title>
        <div className="flex flex-wrap justify-end gap-2">
          <Button autoFocus onClick={onClose}>{t('team-cancel')}</Button>
          <Button data-ask-yes="" variant={danger ? 'danger' : 'primary'} onClick={() => { onClose(); onYes(); }}>{action}</Button>
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
