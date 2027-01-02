// ADR-0199 Amendment A (docs/ux/image-paste.md section 5a): the images a person's message carried, above its words. A picture this window
// sent shows as itself (net/sentImages.ts, t-16000), and a press opens it large; any other (another window, an older message) is a tile
// with its size, and its type in its name. Where the agent's machine keeps the pictures (ADR-0199 Amendment C, net/chatPictures.ts), a tile
// in view becomes its picture; one over 512 KB waits for a press. Its box has one size from the start, so a late picture moves nothing.
import { createContext, useContext, useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import type { ChatImageLine, ChatImageType } from '../net/chat';
import { askPicture, comesByItself, leavePicture, pictureOf, picturesVersion, subscribePictures, type PictureSource } from '../net/chatPictures';
import { sentImage, sentVersion, subscribeSent } from '../net/sentImages';
import { bytesLabel } from '../net/view';
import { visible } from '../net/hidden';
import type { SentPicture } from '../net/viewImage';
import { dialogPart } from './DialogPart';
import { Icon } from './Icon';

/** One picture stands in its own shape, at most 320 px on its longer side and never larger than it is. */
const shape = ({ width, height }: SentPicture) => ({ inlineSize: `${Math.round(width * Math.min(1, 320 / Math.max(width, height)))}px`, blockSize: 'auto', aspectRatio: `${width} / ${height}` });

const ImageView = dialogPart(() => import('./ImageView'), ({ pictures, start, onClose }) => ({ title: pictures.find((p) => p.id === start)?.title, close: onClose, words: '' }));

const IMAGE_TYPE: Record<ChatImageType, string> = { 'image/png': 'PNG', 'image/jpeg': 'JPEG', 'image/gif': 'GIF', 'image/webp': 'WebP' };

/** Where the conversation's pictures are read; none on a machine that keeps none. */
export const PictureSourceContext = createContext<PictureSource | undefined>(undefined);

export function SentImages({ images }: { images: readonly ChatImageLine[] }) {
  useSyncExternalStore(subscribeSent, sentVersion, sentVersion);
  useSyncExternalStore(subscribePictures, picturesVersion, picturesVersion);
  const source = useContext(PictureSourceContext);
  const list = useRef<HTMLUListElement>(null);
  const [open, setOpen] = useState<string>();
  const missing = source ? images.filter((image) => !sentImage(image.id)) : [];
  const missed = missing.map((image) => image.id).join();
  useEffect(() => {
    if (!source || source.away || !missing.length || !list.current || typeof IntersectionObserver === 'undefined') return;
    const watch = new IntersectionObserver((entries) => {
      const seen = entries.at(-1)?.isIntersecting;
      for (const image of missing) (seen ? askPicture : leavePicture)(source, image, watch);
    });
    watch.observe(list.current);
    return () => { watch.disconnect(); for (const image of missing) leavePicture(source, image, watch); };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `missed` names them
  }, [source, missed]);
  const drawn = images.map((image) => {
    const held = sentImage(image.id);
    const size = bytesLabel(image.size);
    const words = size ? t('chat-image', { kind: IMAGE_TYPE[image.mime], size }) : t('chat-image-type', { kind: IMAGE_TYPE[image.mime] });
    const kept = held ? undefined : pictureOf(source, image);
    const picture = held?.picture ?? (kept?.state === 'here' ? kept.picture : undefined);
    // A press brings one that is large, or that did not come. Its button stays one and the same while the picture is on its way, when it is
    // there and when it is gone, so that the keyboard stays on it; it does nothing while there is nothing to ask for.
    const waits = !!source && !held && (kept?.state === 'failed' || (kept?.state !== 'here' && !!kept?.button) || !comesByItself(image));
    const ask = waits && !source.away && (!kept || kept.state === 'failed') ? () => askPicture(source, image) : undefined;
    return { id: image.id, size, words, title: held?.name ? visible(held.name) : words, name: held?.name ?? '', thumb: held?.thumb, picture, waits, ask, away: !!source?.away, state: kept?.state, read: !!source && !held };
  });
  const pictures = drawn.flatMap(({ picture, waits: _waits, ask: _ask, away: _away, state: _state, read: _read, ...rest }) => (picture ? [{ ...rest, picture }] : []));
  return (
    <>
      <ul ref={list} className="chat-images" aria-label={t('chat-images', { count: images.length })} data-chat-images data-single={images.length === 1 || undefined}>
        {drawn.map(({ id, size, words, title, thumb, picture, waits, ask, away, state, read }, i) => {
          const note = state === 'gone' ? t('chat-image-gone') : waits && away ? t('agent-machine-away') : state === 'failed' ? t('chat-image-failed') : undefined;
          const said = note ? `${words}. ${note}` : words;
          const tile = <span className="chat-images__tile" role={waits ? undefined : 'img'} aria-label={waits ? undefined : said} aria-busy={(!waits && state === 'loading') || undefined}><Icon name="image" className="size-4 flex-none" />{note ? <span aria-hidden className="chat-images__note">{note}</span> : size && <span aria-hidden className="tabular-nums">{ask ? t('chat-image-show-size', { size }) : size}</span>}</span>;
          return (
          <li key={`${i}-${id}`} className="chat-images__item" title={note ? `${title}. ${note}` : title} data-chat-image={picture ? 'picture' : thumb ? 'thumb' : 'tile'} data-chat-image-state={state} data-chat-image-read={read || undefined}>
            {/* Focused by hand: a mouse press focuses no button in WebKit, and the view gives the keyboard back to what had it. */}
            {picture || (waits && !thumb)
              ? <button type="button" className="chat-images__open" data-show={picture ? undefined : ''} style={picture && images.length === 1 && !read ? shape(picture) : undefined}
                  aria-label={picture ? t('chat-image-open', { what: words }) : !ask ? said : note ? `${note} ${t('chat-image-show', { what: words })}` : t('chat-image-show', { what: words })}
                  aria-haspopup={picture ? 'dialog' : undefined} aria-disabled={(!picture && !ask) || undefined} aria-busy={state === 'loading' || undefined}
                  onClick={(e) => { e.currentTarget.focus(); if (picture) setOpen(id); else ask?.(); }}>
                  {picture ? <img src={picture.small} alt="" width={picture.width} height={picture.height} className="chat-images__picture" draggable={false} /> : tile}
                </button>
              : thumb
                ? <img src={thumb} alt={words} className="chat-images__thumb" draggable={false} />
                : tile}
          </li>
          );
        })}
      </ul>
      {open !== undefined && pictures.some((p) => p.id === open) && (
        <ImageView pictures={pictures} start={open} onClose={() => setOpen(undefined)} />
      )}
    </>
  );
}
