// t-16000: a sent picture, large, over the window. Escape, Close and a press beside it close it, and the keyboard goes back to the picture
// in the conversation. The arrow keys and the two buttons go through the pictures of the same message.
import { useEffect, useState, type KeyboardEvent } from 'react';
import { t } from '../i18n';
import { dataUrl, saveName, type SentPicture } from '../net/viewImage';
import { Icon } from './Icon';
import { Button } from './kit';
import * as Dialog from './kit/Dialog';

export interface ViewedPicture { id: string; title: string; words: string; name: string; picture: SentPicture }

export default function ImageView({ pictures, start, onClose }: { pictures: readonly ViewedPicture[]; start: string; onClose: () => void }) {
  const [id, setId] = useState(start);
  const at = Math.max(0, pictures.findIndex((p) => p.id === id));
  const shown = pictures[at]!;
  const { small, width, height, large } = shown.picture;
  const [full, setFull] = useState<{ id: string; url: string }>();
  useEffect(() => {
    if (!large) return;
    let here = true;
    void dataUrl(large.bytes, large.type).then((url) => { if (here && url) setFull({ id: shown.id, url }); });
    return () => { here = false; };
  }, [shown.id, large]);
  const go = (step: number) => { const next = pictures[at + step]; if (next) setId(next.id); };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey || (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight')) return;
    e.preventDefault();
    e.stopPropagation();
    go((e.key === 'ArrowRight') === (document.documentElement.dir !== 'rtl') ? 1 : -1);
  };
  const save = () => {
    if (!large) return;
    const link = document.createElement('a');
    const url = URL.createObjectURL(new Blob([large.bytes as BlobPart], { type: large.type }));
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    link.href = url;
    link.download = saveName(shown.name, large.type);
    link.click();
  };
  return (
    <Dialog.Root open onOpenChange={(o) => { if (!o) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="kit-overlay" />
        <Dialog.Content className="image-view" aria-describedby={undefined} onKeyDown={onKeyDown} data-image-view>
          <div className="image-view__bar">
            <Dialog.Title className="image-view__title">{shown.title}</Dialog.Title>
            {large && <Button size="sm" onClick={save} data-image-save><Icon name="download" className="size-4" />{t('chat-image-save')}</Button>}
            <Dialog.Close asChild><Button size="sm" variant="ghost" aria-label={t('chat-image-close')}><Icon name="close" className="size-4" /></Button></Dialog.Close>
          </div>
          <img src={full?.id === shown.id ? full.url : small} alt={shown.words} width={width} height={height} className="image-view__picture" draggable={false} />
          {pictures.length > 1 && (
            <div className="image-view__steps">
              <Button size="sm" variant="ghost" aria-label={t('chat-image-previous')} aria-disabled={at === 0} onClick={() => go(-1)}><Icon name="chevron" className="size-4 rotate-180 rtl:rotate-0" /></Button>
              <span role="status" className="tabular-nums" data-image-place>{t('chat-image-place', { n: at + 1, total: pictures.length })}</span>
              <Button size="sm" variant="ghost" aria-label={t('chat-image-next')} aria-disabled={at === pictures.length - 1} onClick={() => go(1)}><Icon name="chevron" className="size-4 rtl:rotate-180" /></Button>
            </div>
          )}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
