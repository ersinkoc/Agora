import { writeClipboardText } from './clipboard';

// t-6414: a copy chosen from a menu or the palette, where nothing stays on screen to say what happened. When the browser refuses it
// (both the clipboard API and the copy command), the window's notice says so and shows the text to select by hand
// (components/CopyRefusedNotice.tsx). One at a time: a new refusal replaces it, and a copy that works closes it.
type Listener = () => void;
let refused: string | undefined;
const listeners = new Set<Listener>();
const tell = () => { for (const listener of listeners) listener(); };

export const copyRefused = {
  get: (): string | undefined => refused,
  subscribe: (listener: Listener): (() => void) => { listeners.add(listener); return () => { listeners.delete(listener); }; },
  show: (text: string): void => { refused = text; tell(); },
  close: (): void => { if (refused === undefined) return; refused = undefined; tell(); },
};

/** Copies `text`; a refusal is said in the window's notice instead of being dropped. Whether it copied, for a "Copied" of the caller's. */
export async function copyOrSay(text: string): Promise<boolean> {
  try {
    await writeClipboardText(text);
    copyRefused.close();
    return true;
  } catch {
    copyRefused.show(text);
    return false;
  }
}
