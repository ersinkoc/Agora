// t-16000: the two copies of a sent image the conversation shows: a small one for its bubble, and a large one for the press on it. Made
// from the bytes that were sent, whose metadata is gone already (attachImage.ts). Loaded with the first image a person adds.
import type { ImageType } from './attachImage';

export interface SentPicture {
  /** The bubble's copy, a `data:` address (the page's policy draws no other), and the shape of the picture. */
  small: string;
  width: number;
  height: number;
  /** The copy that opens large and that Save image saves; gone once newer ones need the room. */
  large?: { bytes: Uint8Array; type: ImageType };
}

/** The bubble draws a picture at most 320 CSS pixels long; twice that for sharp screens. */
export const SMALL_SIDE = 640;
/** A large copy is what was sent, up to here; a larger one is drawn again, smaller. */
export const LARGE_MAX_BYTES = 1024 * 1024;

const fitted = (w: number, h: number, side: number) => {
  const scale = Math.min(1, side / Math.max(w, h));
  return { width: Math.max(1, Math.round(w * scale)), height: Math.max(1, Math.round(h * scale)) };
};

function draw(bitmap: ImageBitmap, side: number): HTMLCanvasElement | undefined {
  const canvas = document.createElement('canvas');
  Object.assign(canvas, fitted(bitmap.width, bitmap.height, side));
  const ctx = canvas.getContext('2d');
  if (!ctx) return undefined;
  ctx.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
  return canvas;
}

const blobOf = (canvas: HTMLCanvasElement, type: string, quality: number) => new Promise<Blob | null>((done) => canvas.toBlob(done, type, quality));
const written = (blob: Blob): ImageType => (blob.type === 'image/webp' || blob.type === 'image/jpeg' ? blob.type : 'image/png');

/** Undefined when this browser cannot draw it: the bubble then shows its tile. */
export async function sentPicture(bytes: Uint8Array, type: ImageType): Promise<SentPicture | undefined> {
  if (typeof createImageBitmap !== 'function') return undefined;
  const bitmap = await createImageBitmap(new Blob([bytes as BlobPart], { type })).catch(() => undefined);
  if (!bitmap) return undefined;
  try {
    const { width, height } = bitmap;
    // WebP keeps what is see-through; a browser that cannot write it (an old Safari) writes PNG instead. A photo has nothing see-through.
    const as = type === 'image/jpeg' ? 'image/jpeg' : 'image/webp';
    const small = draw(bitmap, SMALL_SIDE)?.toDataURL(as, 0.8);
    if (!small?.startsWith('data:image/')) return undefined;
    if (bytes.length <= LARGE_MAX_BYTES) return { small, width, height, large: { bytes, type } };
    for (const side of [2048, 1600, 1200, 900]) {
      const canvas = draw(bitmap, side);
      const blob = canvas && await blobOf(canvas, as, 0.85);
      if (blob && blob.size <= LARGE_MAX_BYTES) return { small, width, height, large: { bytes: new Uint8Array(await blob.arrayBuffer()), type: written(blob) } };
    }
    return { small, width, height };
  } catch {
    return undefined;
  } finally {
    bitmap.close();
  }
}

/** Bytes as an address the page may draw. */
export const dataUrl = (bytes: Uint8Array, type: string) => new Promise<string | undefined>((done) => {
  const reader = new FileReader();
  reader.onload = () => done(typeof reader.result === 'string' ? reader.result : undefined);
  reader.onerror = () => done(undefined);
  reader.readAsDataURL(new Blob([bytes as BlobPart], { type }));
});

const EXT: Record<ImageType, string> = { 'image/png': 'png', 'image/jpeg': 'jpg', 'image/gif': 'gif', 'image/webp': 'webp' };
/** The name a saved picture gets: its own (without a path), with the ending of what is saved. */
export function saveName(name: string, type: ImageType): string {
  const own = name.replace(/[\u0000-\u001f\u007f<>:"/\\|?*]+/g, ' ').replace(/\.(png|jpe?g|gif|webp)$/i, '').replace(/^[. ]+|[. ]+$/g, '').slice(0, 80);
  return `${own || 'image'}.${EXT[type]}`;
}
