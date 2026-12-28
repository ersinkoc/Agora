// ADR-0199 Amendment A (the window step, docs/ux/image-paste.md section 5a): the pictures of the images this window uploaded, by upload
// id, so the bubble of a message that carried them shows them. Only in memory and only in this window: another window, a reload or an
// image this window did not send shows a placeholder with the type and size the node named. An id names nothing that can be read back, so
// this is the only place a picture comes from.
//
// Filled when an image is uploaded, before its message is sent: the node names the ids in the person's entry as soon as the agent took the
// message, which can reach the window before the reply to the send does. An id of a message the agent refused stays here unused (it is
// random, so nothing else ever names it) until newer ones push it out.

import type { SentPicture } from './viewImage';

/** How many images the window remembers: ten messages of six. */
export const SENT_IMAGES_MAX = 60;
/** What their large copies may come to; the oldest give theirs up first and open as their small one. */
export const SENT_LARGE_BYTES = 24 * 1024 * 1024;

export interface SentImage {
  /** A small `data:` picture (the composer's thumbnail), or undefined when the browser could not draw it. */
  thumb?: string;
  /** The file's own name, or empty for a pasted image. */
  name: string;
  /** What the bubble shows and a press opens (t-16000), once it is drawn; undefined when the browser could not draw it. */
  picture?: SentPicture;
}

const held = new Map<string, SentImage>();
/** F518909: which session the window is in; an upload that ends after a new session began remembers nothing of the one before. */
let era = 0;
export const sentEra = (): number => era;

/** Raised with each change, for the bubbles that are drawn already: a picture can come after its message. */
let version = 0;
const listeners = new Set<() => void>();
export const sentVersion = (): number => version;
export function subscribeSent(on: () => void): () => void {
  listeners.add(on);
  return () => { listeners.delete(on); };
}
function changed(): void {
  version += 1;
  for (const on of listeners) on();
}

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
  changed();
}

/** Adds the picture of an image remembered before, unless it was forgotten meanwhile. */
export function addPicture(id: Uint8Array, picture: SentPicture, since = era): void {
  const key = idHex(id);
  const image = held.get(key);
  if (since !== era || !image) return;
  held.set(key, { ...image, picture });
  let bytes = 0;
  for (const [k, v] of [...held].reverse()) {
    const large = v.picture?.large;
    if (!v.picture || !large) continue;
    bytes += large.bytes.length;
    if (bytes > SENT_LARGE_BYTES) held.set(k, { ...v, picture: { ...v.picture, large: undefined } });
  }
  changed();
}

/** The image this window uploaded under `hex`, if it still remembers it. */
export const sentImage = (hex: string): SentImage | undefined => held.get(hex);

/** Forgets every thumbnail: a new session (F518909; a bubble then shows its tile with type and size), and tests. */
export function forgetSent(): void {
  held.clear();
  era += 1;
  changed();
}
