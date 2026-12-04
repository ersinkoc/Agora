import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { ATTENTION_DWELL_MS } from '../net/attention';
import { Button } from '../components/kit';

// The terminal owns the pending text and keys this dialog by its request. Nothing reaches the program from this component itself.
export function PasteConfirm({ lines, onPaste, onCancel, onClose }: { lines: number; onPaste: () => void; onCancel: () => void; onClose?: () => void }) {
  const content = useRef<HTMLDivElement>(null);
  const answered = useRef(false);
  const readyNow = useRef(false);
  const [ready, setReady] = useState(false);
  useEffect(() => {
    answered.current = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const inFront = () => document.visibilityState === 'visible' && document.hasFocus();
    const restart = () => {
      readyNow.current = false;
      setReady(false);
      clearTimeout(timer);
      if (answered.current || !inFront()) return;
      timer = setTimeout(() => {
        if (answered.current || !inFront()) return;
        readyNow.current = true;
        setReady(true);
      }, ATTENTION_DWELL_MS);
    };
    window.addEventListener('focus', restart);
    window.addEventListener('blur', restart);
    document.addEventListener('visibilitychange', restart);
    restart();
    return () => {
      answered.current = true;
      readyNow.current = false;
      clearTimeout(timer);
      window.removeEventListener('focus', restart);
      window.removeEventListener('blur', restart);
      document.removeEventListener('visibilitychange', restart);
    };
  }, []);
  const decide = (paste: boolean) => {
    if (answered.current || (paste && (!readyNow.current || document.visibilityState !== 'visible' || !document.hasFocus()))) return;
    answered.current = true;
    readyNow.current = false;
    if (paste) onPaste(); else onCancel();
  };
  return (
    <Dialog.Root open onOpenChange={(open) => { if (!open) decide(false); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content data-terminal-paste-confirm role="alertdialog"
          onOpenAutoFocus={(event) => { event.preventDefault(); content.current?.querySelector<HTMLButtonElement>('[data-terminal-paste-cancel]')?.focus(); }}
          onCloseAutoFocus={(event) => { event.preventDefault(); onClose?.(); }}
          ref={content} className="kit-dialog grid-cols-1 gap-4">
          <Dialog.Title className="m-0 text-base font-semibold tracking-normal text-ink normal-case">{t('terminal-paste-title', { lines })}</Dialog.Title>
          <Dialog.Description className="m-0 text-sm text-muted">{t('terminal-paste-body')}</Dialog.Description>
          <div className="flex flex-wrap justify-end gap-2">
            <Button data-terminal-paste-cancel onClick={() => decide(false)}>{t('terminal-paste-cancel')}</Button>
            <Button data-terminal-paste-accept variant="primary" disabled={!ready} onClick={() => decide(true)}>{t('terminal-paste-confirm')}</Button>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
