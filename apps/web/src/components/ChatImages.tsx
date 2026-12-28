// ADR-0199 Amendment A (docs/ux/image-paste.md section 5a): the images a person's message carried, above its words. A picture this window
// sent shows as itself (net/sentImages.ts, t-16000), and a press opens it large; any other (another window, an older message) is a tile
// with its size, and its type in its name. Nothing here reads an image from a machine: an id names nothing that can be fetched.
import { lazy, Suspense, useState, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import type { ChatImageLine, ChatImageType } from '../net/chat';
import { sentImage, sentVersion, subscribeSent } from '../net/sentImages';
import { bytesLabel } from '../net/view';
import { visible } from '../net/hidden';
import type { SentPicture } from '../net/viewImage';
import { Icon } from './Icon';

/** One picture stands in its own shape, at most 320 px on its longer side and never larger than it is. */
const shape = ({ width, height }: SentPicture) => ({ inlineSize: `${Math.round(width * Math.min(1, 320 / Math.max(width, height)))}px`, blockSize: 'auto', aspectRatio: `${width} / ${height}` });

const ImageView = lazy(() => import('./ImageView'));

const IMAGE_TYPE: Record<ChatImageType, string> = { 'image/png': 'PNG', 'image/jpeg': 'JPEG', 'image/gif': 'GIF', 'image/webp': 'WebP' };

export function SentImages({ images }: { images: readonly ChatImageLine[] }) {
  useSyncExternalStore(subscribeSent, sentVersion, sentVersion);
  const [open, setOpen] = useState<string>();
  const drawn = images.map((image) => {
    const held = sentImage(image.id);
    const size = bytesLabel(image.size);
    const words = size ? t('chat-image', { kind: IMAGE_TYPE[image.mime], size }) : t('chat-image-type', { kind: IMAGE_TYPE[image.mime] });
    return { id: image.id, size, words, title: held?.name ? visible(held.name) : words, name: held?.name ?? '', thumb: held?.thumb, picture: held?.picture };
  });
  const pictures = drawn.flatMap(({ picture, ...rest }) => (picture ? [{ ...rest, picture }] : []));
  return (
    <>
      <ul className="chat-images" aria-label={t('chat-images', { count: images.length })} data-chat-images data-single={images.length === 1 || undefined}>
        {drawn.map(({ id, size, words, title, thumb, picture }, i) => (
          <li key={`${i}-${id}`} className="chat-images__item" title={title} data-chat-image={picture ? 'picture' : thumb ? 'thumb' : 'tile'}>
            {/* Focused by hand: a mouse press focuses no button in WebKit, and the view gives the keyboard back to what had it. */}
            {picture
              ? <button type="button" className="chat-images__open" style={images.length === 1 ? shape(picture) : undefined} aria-label={t('chat-image-open', { what: words })} aria-haspopup="dialog" onClick={(e) => { e.currentTarget.focus(); setOpen(id); }}>
                  <img src={picture.small} alt="" width={picture.width} height={picture.height} className="chat-images__picture" draggable={false} />
                </button>
              : thumb
                ? <img src={thumb} alt={words} className="chat-images__thumb" draggable={false} />
                : <span className="chat-images__tile" role="img" aria-label={words}><Icon name="image" className="size-4 flex-none" />{size && <span aria-hidden className="tabular-nums">{size}</span>}</span>}
          </li>
        ))}
      </ul>
      {open !== undefined && pictures.some((p) => p.id === open) && (
        <Suspense fallback={null}><ImageView pictures={pictures} start={open} onClose={() => setOpen(undefined)} /></Suspense>
      )}
    </>
  );
}
