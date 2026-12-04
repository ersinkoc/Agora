import { sanitizePaste } from './clipboard';

/** A paste that can submit commands needs the person's answer before any of its text reaches the program. */
export type PasteConfirm = (text: string, decide: (paste: boolean) => void) => void;

/** Logical lines in pasted text: CRLF is one break, and the final break does not add an empty line of its own. */
export function pasteLines(text: string): number {
  const breaks = text.match(/\r\n|\r|\n/g)?.length ?? 0;
  return Math.max(1, breaks + (/[\r\n]$/.test(text) ? 0 : 1));
}

/** One renderer's paste decisions. A pending question keeps its original text; disposing the renderer invalidates its answer. */
export class PasteGate {
  private pending = false;
  private disposed = false;

  paste(text: string, bracketed: boolean, send: (clean: string) => void, confirm?: PasteConfirm): void {
    if (this.disposed || this.pending) return;
    const clean = sanitizePaste(text);
    if (!clean) return;
    // A trailing break (even on just one command), or a lone CR, can submit a command too. The displayed line count is not the test.
    if (bracketed || !/[\r\n]/.test(clean)) { send(clean); return; }
    if (!confirm) return;
    this.pending = true;
    let waiting = true;
    confirm(clean, (paste) => {
      if (!waiting) return;
      waiting = false;
      this.pending = false;
      if (paste && !this.disposed) send(clean);
    });
  }

  dispose(): void { this.disposed = true; this.pending = false; }
}
