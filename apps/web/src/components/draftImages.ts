import { DRAFT_IMAGE_BYTES, type ImageBudget } from '../net/reloadDrafts';
import { sniffImage } from '../net/sniffImage';
import { COMPOSER_MAX_IMAGES, type ComposerImage } from './composerImages';

// Save a whole set or none. No paths, generated previews or upload handles go into storage.
export function draftImages(images: readonly ComposerImage[], budget: ImageBudget) {
  if (!images.length) return {};
  const bytes = images.reduce((n, image) => n + image.bytes.length, 0);
  if (images.length > COMPOSER_MAX_IMAGES || bytes > budget.left) return { missingImages: true };
  budget.left -= bytes;
  return { images: images.map(({ name, bytes }) => ({ name, data: encode(bytes) })) };
}

// An image stays the same as the draft moves in a hidden tab. Release its encoding with the original bytes.
const encoded = new WeakMap<Uint8Array, string>();
function encode(bytes: Uint8Array & { toBase64?(): string }): string {
  const cached = encoded.get(bytes);
  if (cached !== undefined) return cached;
  let data: string;
  if (bytes.toBase64) data = bytes.toBase64();
  else {
    let binary = '';
    for (let i = 0; i < bytes.length; i += 8192) binary += String.fromCharCode(...bytes.subarray(i, i + 8192));
    data = btoa(binary);
  }
  encoded.set(bytes, data);
  return data;
}

export function readDraftImages(value: unknown): ComposerImage[] | undefined {
  if (value === undefined) return [];
  if (!Array.isArray(value) || value.length > COMPOSER_MAX_IMAGES) return;
  const images: ComposerImage[] = [];
  let left = DRAFT_IMAGE_BYTES;
  for (const item of value) {
    if (typeof item?.name !== 'string' || typeof item.data !== 'string' || item.data.length > Math.ceil(left / 3) * 4) return;
    let binary: string;
    try { binary = atob(item.data); } catch { return; }
    left -= binary.length;
    if (left < 0) return;
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < bytes.length; i++) bytes[i] = binary.charCodeAt(i);
    const type = sniffImage(bytes);
    if (!type) return;
    images.push({ key: images.length + 1, bytes, type, name: item.name });
  }
  return images;
}
