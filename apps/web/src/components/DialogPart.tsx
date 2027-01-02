// A dialog whose code is fetched when it is opened (t-19513). Its file may not come: then a small dialog stands in its place, with the
// name of what was opened, what did not happen, and another try, instead of nothing or a line under a menu that has shut.
import { useState, type ComponentProps, type ComponentType, type ReactNode } from 'react';
import { t } from '../i18n';
import { Icon } from './Icon';
import * as Dialog from './kit/Dialog';
import { restoreDialogFocus, type DialogReturnFocus } from './kit/dialogFocus';
import { latePart } from './UpdatedNotice';

interface Asked extends DialogReturnFocus { title: ReactNode; close: () => void; words?: string /* '' : none */ }

// `any` is lazy's own bound: a component of any props.
export function dialogPart<T extends ComponentType<any>>(load: () => Promise<{ default: T }>, asked: (props: ComponentProps<T>) => Asked) {
  const Part = latePart(load, { around: (note, props) => <NotCome {...asked(props)}>{note}</NotCome> });
  return function DialogPart(props: ComponentProps<T>) {
    // What the person pressed: the small dialog and then the real one give the keyboard back to it.
    const [from] = useState(Dialog.origin);
    return <Dialog.OpenedFrom.Provider value={from}><Part {...props} /></Dialog.OpenedFrom.Provider>;
  };
}

function NotCome({ title, close, words, returnFocus, fallbackFocus, children }: Asked & { children: ReactNode }) {
  return <Dialog.Root open onOpenChange={(open) => { if (!open) close(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-[80] bg-surface-0/70" />
      <Dialog.Content aria-describedby={undefined} data-part-dialog=""
        onOpenAutoFocus={(event) => {
          const again = (event.currentTarget as HTMLElement).querySelector<HTMLElement>('[data-part-again]');
          if (again) { event.preventDefault(); again.focus(); }
        }}
        {...(returnFocus && { onCloseAutoFocus: (event: Event) => {
          // The real dialog came in its place and has the keyboard.
          if (document.activeElement !== document.body) event.preventDefault(); else restoreDialogFocus(event, returnFocus, fallbackFocus);
        } })}
        className="fixed left-1/2 top-1/2 z-[80] grid max-h-[calc(100dvh-2rem)] w-[min(26rem,calc(100vw-2rem))] grid-cols-[minmax(0,1fr)] gap-3 overflow-y-auto -translate-x-1/2 -translate-y-1/2 rounded-l border border-line bg-surface-raised p-5 text-ink shadow-pop">
        <div className="flex items-start justify-between gap-2">
          <Dialog.Title className="kit-dialog__title min-w-0 wrap-anywhere">{title}</Dialog.Title>
          <Dialog.Close className="ide-iconbtn flex-none" aria-label={t('app-updated-close')} title={t('app-updated-close')}><Icon name="close" /></Dialog.Close>
        </div>
        {words !== '' && <p className="m-0 text-sm">{words ?? t('part-nothing-changed')}</p>}
        <div className="[&>.part-updated]:p-0">{children}</div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
