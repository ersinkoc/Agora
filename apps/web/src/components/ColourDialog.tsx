import { useId, useState } from 'react';
import { t } from '../i18n';
import { customOf } from '../themes/custom';
import type { ColourAsk } from './ColourChoice';
import { Button } from './kit';
import * as Dialog from './kit/Dialog';

/** Any colour: the browser's own picker beside a field for its code. Nothing changes before Use this colour. */
export default function ColourDialog({ label, from, choose, close }: ColourAsk & { close: () => void }) {
  const [text, setText] = useState<string>(from ?? '');
  const id = useId();
  const colour = customOf(text);
  const bad = text.trim() !== '' && !colour;
  return <Dialog.Root open onOpenChange={(open) => { if (!open) close(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-[80] bg-surface-0/70" />
      <Dialog.Content aria-describedby={undefined} data-colour-dialog=""
        className="fixed left-1/2 top-1/2 z-[80] max-h-[calc(100dvh-2rem)] w-[min(22rem,calc(100vw-2rem))] overflow-y-auto -translate-x-1/2 -translate-y-1/2 rounded-l border border-line bg-surface-raised p-5 text-ink shadow-pop">
        <form className="grid grid-cols-[minmax(0,1fr)] gap-3" onSubmit={(e) => { e.preventDefault(); if (colour) { choose(colour); close(); } }}>
          <Dialog.Title className="kit-dialog__title min-w-0 break-words">{label}</Dialog.Title>
          <label htmlFor={id}>{t('colour-code')}</label>
          <div className="flex flex-wrap items-center gap-2">
            <input type="color" className="h-9 w-12 flex-none cursor-pointer p-0.5" value={colour ?? '#808080'} aria-label={t('colour-pick')} onChange={(e) => setText(e.target.value)} />
            <input id={id} autoFocus className="min-w-0 flex-1 basis-[calc(7ch+1.25rem)] px-2 py-1 font-mono" value={text} placeholder="#1f8fff" spellCheck={false} autoCapitalize="off" autoComplete="off"
              aria-invalid={bad} aria-describedby={`${id}-hint`} onChange={(e) => setText(e.target.value)} />
          </div>
          <p id={`${id}-hint`} className={`m-0 text-xs ${bad ? 'text-danger' : 'text-muted'}`}>{t('colour-code-hint')}</p>
          <div className="dialog-actions flex flex-wrap justify-end gap-2">
            <Button onClick={close}>{t('layout-cancel')}</Button>
            <Button variant="primary" type="submit" disabled={!colour}>{t('colour-use')}</Button>
          </div>
        </form>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
