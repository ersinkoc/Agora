import { useRef, type ReactNode } from 'react';
import { t } from '../i18n';
import { Icon } from '../components/Icon';
import * as Dialog from '../components/kit/Dialog';
import { visible } from '../net/hidden';

/** The project's dialog (`BoardView`) while its code is on its way, or when it cannot come: the same frame, name and close. */
export function ProjectDialogFrame({ project, onClose, returnFocus, children }: { project: string; onClose: () => void; returnFocus?: HTMLElement | SVGElement; children: ReactNode }) {
  const closed = useRef(false);
  return <Dialog.Root open onOpenChange={(open) => { if (!open) { closed.current = true; onClose(); } }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
      <Dialog.Content aria-describedby={undefined} data-project-dialog-frame=""
        // Replaced by the dialog itself, it leaves the focus there; closed by the person, it gives it back.
        onCloseAutoFocus={(event) => { event.preventDefault(); if (closed.current && returnFocus?.isConnected) returnFocus.focus(); }}
        onKeyDown={(event) => { if (!event.ctrlKey && !event.metaKey && !event.altKey && event.key.length === 1) event.stopPropagation(); }}
        className="fixed inset-2 z-50 flex flex-col overflow-hidden rounded-l border border-line bg-surface-raised shadow-pop md:inset-x-[3vw] md:inset-y-[4vh]">
        <header className="flex flex-none items-center gap-3 border-b border-line px-4 py-3">
          <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="folder" className="size-4" /></span>
          <Dialog.Title dir="auto" className="m-0 min-w-0 flex-1 truncate text-base font-semibold tracking-normal text-ink normal-case">{visible(project)}</Dialog.Title>
          <Dialog.Close className="ide-iconbtn" aria-label={t('diff-close')} title={t('diff-close')}><Icon name="close" /></Dialog.Close>
        </header>
        {children}
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
