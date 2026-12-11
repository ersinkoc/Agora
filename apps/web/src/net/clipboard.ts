import { copiedFrom } from './clipboardTarget';
import { copyHistory } from './copyHistory';

/** Copy text on the window's device after a user action, including on an HTTP LAN origin. Each copy also goes to the window's history of
 *  copies (t-6188), with the pane it was made in; `record: false` for a copy taken from that history itself. */
// `shared`: the text came from the person's other devices (the shared clipboard): it is kept in the tab's list but not sent back.
// `from`: the pane or agent the copy is of, when the button pressed is not inside that pane's own area (a terminal's clipboard-offer card,
// the agent's Copy last reply); otherwise the focused pane is asked (t-6197).
export async function writeClipboardText(text: string, { record = true, shared = false, from }: {
  record?: boolean; shared?: boolean; from?: { source: string; machine?: string };
} = {}): Promise<void> {
  const where = record ? (shared ? { shared } : from ?? copiedFrom()) : undefined;
  await writeSystemClipboard(text);
  if (record) copyHistory.record(text, where);
}

async function writeSystemClipboard(text: string): Promise<void> {
  if (typeof navigator !== 'undefined' && typeof navigator.clipboard?.writeText === 'function') {
    try { await navigator.clipboard.writeText(text); return; }
    catch { /* Some webviews also allow the ordinary browser copy command. */ }
  }
  if (!copyFromSelection(text)) throw new DOMException('', 'NotAllowedError');
}

function copyFromSelection(text: string): boolean {
  if (typeof document === 'undefined' || typeof document.execCommand !== 'function') return false;
  const active = document.activeElement instanceof HTMLElement ? document.activeElement : undefined;
  const selection = document.getSelection();
  const anchor = selection?.anchorNode;
  const focus = selection?.focusNode;
  const anchorOffset = selection?.anchorOffset ?? 0;
  const focusOffset = selection?.focusOffset ?? 0;
  const ranges = selection ? Array.from({ length: selection.rangeCount }, (_, index) => selection.getRangeAt(index).cloneRange()) : [];
  const field = document.createElement('textarea');
  field.value = text;
  field.readOnly = true;
  field.tabIndex = -1;
  field.className = 'pointer-events-none fixed inset-0 z-[-1] size-px opacity-0';
  // Keep the temporary selection inside a dialog's focus trap when copying from a dialog.
  const container = active?.closest('[role="dialog"], [role="alertdialog"], dialog') ?? document.body;
  container.append(field);
  try {
    field.focus({ preventScroll: true });
    field.select();
    // Textareas normalize line endings. Use the original text when the browser supplies a clipboard event.
    field.addEventListener('copy', (event) => {
      if (!event.clipboardData) return;
      event.clipboardData.setData('text/plain', text);
      event.preventDefault();
    }, { once: true });
    return document.execCommand('copy');
  } catch {
    return false;
  } finally {
    field.remove();
    active?.focus({ preventScroll: true });
    if (selection) {
      selection.removeAllRanges();
      if (ranges.length === 1 && anchor?.isConnected && focus?.isConnected) {
        try { selection.setBaseAndExtent(anchor, anchorOffset, focus, focusOffset); }
        catch { selection.addRange(ranges[0]!); }
      } else {
        for (const range of ranges) selection.addRange(range);
      }
    }
  }
}
