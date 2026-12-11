// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { writeClipboardText } from './clipboard';
import { registerClipboardTarget } from './clipboardTarget';
import { copyHistory } from './copyHistory';

const nativeCopy = (copy: () => boolean) => Object.defineProperty(document, 'execCommand', { configurable: true, value: copy });

afterEach(() => {
  vi.unstubAllGlobals();
  Reflect.deleteProperty(document, 'execCommand');
  document.body.replaceChildren();
});

describe('copy on the window device', () => {
  it('uses the modern clipboard when it is available', async () => {
    const writeText = vi.fn(async (_text: string) => {});
    const fallback = vi.fn(() => false);
    vi.stubGlobal('navigator', { clipboard: { writeText } });
    nativeCopy(fallback);
    await writeClipboardText('hello');
    expect(writeText).toHaveBeenCalledWith('hello');
    expect(fallback).not.toHaveBeenCalled();
  });

  it('copies immediately on an HTTP origin and restores a dialog’s focus', async () => {
    vi.stubGlobal('navigator', {});
    const dialog = document.createElement('div');
    dialog.setAttribute('role', 'dialog');
    const button = document.createElement('button');
    dialog.append(button);
    document.body.append(dialog);
    button.focus();
    const setData = vi.fn();
    const copy = vi.fn(() => {
      const field = document.activeElement as HTMLTextAreaElement;
      expect(dialog.contains(field)).toBe(true);
      expect(field.selectionEnd).toBe(field.value.length);
      field.dispatchEvent(Object.assign(new Event('copy', { cancelable: true }), { clipboardData: { setData } }));
      return true;
    });
    nativeCopy(copy);
    const pending = writeClipboardText('a\r\nb\r\n');
    expect(copy).toHaveBeenCalledWith('copy');
    await pending;
    expect(setData).toHaveBeenCalledWith('text/plain', 'a\r\nb\r\n');
    expect(document.activeElement).toBe(button);
    expect(dialog.querySelector('textarea')).toBeNull();
  });

  it('tries the ordinary copy command when the webview rejects the Clipboard API', async () => {
    vi.stubGlobal('navigator', { clipboard: { writeText: vi.fn().mockRejectedValue(new Error('denied')) } });
    const copy = vi.fn(() => false);
    nativeCopy(copy);
    await expect(writeClipboardText('not copied')).rejects.toMatchObject({ name: 'NotAllowedError' });
    expect(copy).toHaveBeenCalledOnce();
    expect(document.querySelector('textarea')).toBeNull();
  });

  it('retains the direction of the original text selection', async () => {
    vi.stubGlobal('navigator', {});
    nativeCopy(() => true);
    const text = document.createTextNode('abcdef');
    document.body.append(text);
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(text, 5, text, 2);
    await writeClipboardText('copy something else');
    expect(selection.toString()).toBe('cde');
    expect(selection.anchorOffset).toBe(5);
    expect(selection.focusOffset).toBe(2);
  });

  // t-6197: a terminal's clipboard-offer card and the agent's Copy last reply are beside the pane, not in it: they name the pane.
  it('records the copy under the pane it names, whatever has the focus, and under the focused pane otherwise', async () => {
    vi.stubGlobal('navigator', { clipboard: { writeText: vi.fn(async () => {}) } });
    const pane = document.createElement('div');
    const field = document.createElement('textarea');
    pane.append(field);
    document.body.append(pane);
    const off = registerClipboardTarget(pane, () => true, { label: 'codex · teal', machine: 'build', kind: 'terminal' });
    try {
      field.focus();
      await writeClipboardText('make test');
      expect(copyHistory.state().items[0]).toMatchObject({ text: 'make test', source: 'codex · teal', machine: 'build' });
      await writeClipboardText('offered reply\nsecond line', { from: { source: 'claude · amber', machine: 'laptop' } });
      expect(copyHistory.state().items[0]).toMatchObject({ text: 'offered reply\nsecond line', source: 'claude · amber', machine: 'laptop' });
    } finally {
      off();
      copyHistory.clear();
    }
  });
});
