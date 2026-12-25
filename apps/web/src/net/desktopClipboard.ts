// ADR-0204: an image from the clipboard in the Linux desktop app, whose webview refuses the page's own read. The app reads it (one PNG of
// at most 8 MiB, never text) and only within a second of an Alt+V it saw itself, once, so this is called at once after the
// refusal. A browser, an app on another system and an older app give nothing.
import type { DropRefusal } from './desktopDrop';
import { shellInvoke } from './desktopShell';

/** The image, or that it is too large to send; `undefined` when there is none to take. */
export interface ClipboardImage { files: File[]; refused: readonly DropRefusal[] }

export async function shellClipboardImage(w: unknown = typeof window !== 'undefined' ? window : undefined): Promise<ClipboardImage | undefined> {
  const invoke = shellInvoke(w);
  if (!invoke) return undefined;
  try {
    const v = await invoke('read_clipboard_image', {});
    const bytes = v instanceof ArrayBuffer ? new Uint8Array(v) : v instanceof Uint8Array ? v
      : Array.isArray(v) && v.every((b) => typeof b === 'number') ? Uint8Array.from(v as number[]) : undefined;
    return bytes && bytes.length > 0 ? { files: [new File([bytes as BlobPart], 'clipboard-1.png', { type: 'image/png' })], refused: [] } : undefined;
  } catch (e) {
    return e === 'clipboard.too_large' ? { files: [], refused: ['too-large'] } : undefined;
  }
}
