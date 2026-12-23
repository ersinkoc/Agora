// ADR-0199 Amendment A (the window step, docs/ux/image-paste.md section 5a): the thumbnails of the images this window uploaded, by upload
// id, so the bubble of a message that carried them shows them. Only in memory and only in this window: another window, a reload or an
// image this window did not send shows a placeholder with the type and size the node named. An id names nothing that can be read back, so
// this is the only place a picture comes from.
//
// Filled when an image is uploaded, before its message is sent: the node names the ids in the person's entry as soon as the agent took the
// message, which can reach the window before the reply to the send does. An id of a message the agent refused stays here unused (it is
// random, so nothing else ever names it) until newer ones push it out.

/** How many images the window remembers: ten messages of six. */
export const SENT_IMAGES_MAX = 60;

export interface SentImage {
  /** A small `data:` picture (the composer's thumbnail), or undefined when the browser could not draw it. */
  thumb?: string;
  /** The file's own name, or empty for a pasted image. */
  name: string;
}

const held = new Map<string, SentImage>();
/** F518909: which session the window is in; an upload that ends after a new session began remembers nothing of the one before. */
let era = 0;
export const sentEra = (): number => era;

/** An upload id as the window keys it: lowercase hex. */
export const idHex = (id: Uint8Array): string => Array.from(id, (b) => b.toString(16).padStart(2, '0')).join('');

/** Remembers an uploaded image; the oldest go once there are more than `SENT_IMAGES_MAX`. */
export function rememberSent(id: Uint8Array, image: SentImage, since = era): void {
  if (since !== era) return;
  const key = idHex(id);
  held.delete(key);
  held.set(key, image);
  for (const oldest of held.keys()) {
    if (held.size <= SENT_IMAGES_MAX) break;
    held.delete(oldest);
  }
}

/** The image this window uploaded under `hex`, if it still remembers it. */
export const sentImage = (hex: string): SentImage | undefined => held.get(hex);

/** Forgets every thumbnail: a new session (F518909; a bubble then shows its tile with type and size), and tests. */
export function forgetSent(): void {
  held.clear();
  era += 1;
}
