import { createContext } from 'react';
import type { ClipboardText } from '../net/clipboardCrypto';

// The signed-in window offers this only after the device has opted in and its enrollment matches.
export const ClipboardShare = createContext<((draft: ClipboardText) => boolean) | undefined>(undefined);

const MAX_BYTES = 64 * 1024;
const encoder = new TextEncoder();

export function fitsClipboardText(text: string): boolean {
  return text.length <= MAX_BYTES && encoder.encode(text).length <= MAX_BYTES;
}
