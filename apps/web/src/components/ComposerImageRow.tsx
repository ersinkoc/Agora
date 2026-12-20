// ADR-0199 step 2b (docs/ux/image-paste.md section 5): the images a chat composer will send, as one row of thumbnails above its text box.
// Each is a 56 px square (or its name when the browser could not draw it) with a remove button; the row scrolls sideways when it is full.
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { Icon } from './Icon';
import type { ComposerImage } from './composerImages';

export function ComposerImageRow({ images, onRemove }: { images: readonly ComposerImage[]; onRemove: (key: number) => void }) {
  if (images.length === 0) return null;
  return <ul className="composer-images" aria-label={t('image-row', { count: images.length })} data-composer-images>
    {images.map((image, i) => {
      const alt = t('image-alt', { n: i + 1 });
      return <li key={image.key} className="composer-images__item" title={image.name ? visible(image.name) : undefined} data-composer-image>
        {image.thumb
          ? <img src={image.thumb} alt={alt} className="composer-images__thumb" draggable={false} />
          : <span className="composer-images__name" role="img" aria-label={alt}><Icon name="image" className="size-4 flex-none" /><span className="truncate">{image.name ? visible(image.name) : alt}</span></span>}
        <button type="button" className="composer-images__remove" aria-label={t('image-remove', { n: i + 1 })} title={t('image-remove', { n: i + 1 })}
          onClick={() => onRemove(image.key)} data-composer-image-remove><Icon name="close" className="size-3" /></button>
      </li>;
    })}
  </ul>;
}
