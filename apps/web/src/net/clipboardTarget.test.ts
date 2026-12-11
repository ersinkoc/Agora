// @vitest-environment jsdom
// t-6188: the paste targets the Clipboard tab names, the one the person used last, and the checks at the moment of the paste.
import { afterEach, describe, expect, it, vi } from 'vitest';
import { focusedClipboardTarget, pasteTargets, registerClipboardTarget, subscribeTargets } from './clipboardTarget';

const unregister: (() => void)[] = [];
afterEach(() => {
  for (const off of unregister.splice(0)) off();
  document.body.replaceChildren();
});

function pane(label: string, kind: 'terminal' | 'draft' = 'terminal', paste = vi.fn((_text: string, _refused: () => void) => true)) {
  const element = document.createElement('div');
  const field = document.createElement('textarea');
  element.append(field);
  document.body.append(element);
  element.getClientRects = () => [{}] as unknown as DOMRectList;
  unregister.push(registerClipboardTarget(element, paste, { label, machine: 'laptop', kind }));
  return { element, field, paste };
}

describe('paste targets', () => {
  it('lists the labelled targets on screen, the last focused first', () => {
    const a = pane('claude · amber');
    const b = pane('codex · teal', 'draft');
    expect(pasteTargets().map((x) => [x.label, x.last])).toEqual([['claude · amber', false], ['codex · teal', false]]);
    b.field.focus();
    expect(pasteTargets().map((x) => [x.label, x.last])).toEqual([['codex · teal', true], ['claude · amber', false]]);
    a.field.focus();
    expect(pasteTargets()[0]?.label).toBe('claude · amber');
  });

  it('leaves out a target that is hidden or gone, and forgets it when it unregisters', () => {
    const a = pane('claude · amber');
    pane('codex · teal');
    a.field.focus();
    a.element.getClientRects = () => [] as unknown as DOMRectList;
    expect(pasteTargets().map((x) => x.label)).toEqual(['codex · teal']);
    unregister.shift()?.();
    a.element.getClientRects = () => [{}] as unknown as DOMRectList;
    expect(pasteTargets().map((x) => x.label)).toEqual(['codex · teal']);
  });

  it('pastes through the target’s own paste, then puts the focus there', () => {
    const a = pane('claude · amber');
    const outside = document.createElement('button');
    document.body.append(outside);
    outside.focus();
    expect(pasteTargets()[0]?.paste('ls -la', () => {})).toBe(true);
    expect(a.paste).toHaveBeenCalledWith('ls -la', expect.any(Function));
    expect(document.activeElement).toBe(a.field);
  });

  it('checks again at the paste: a target that left the page or refuses takes nothing', () => {
    const refusing = pane('claude · amber', 'terminal', vi.fn(() => false));
    const target = pasteTargets()[0]!;
    expect(target.paste('x', () => {})).toBe(false);
    expect(document.activeElement).not.toBe(refusing.field);
    const b = pane('codex · teal');
    const other = pasteTargets().find((x) => x.label === 'codex · teal')!;
    b.element.remove();
    expect(other.paste('x', () => {})).toBe(false);
    expect(b.paste).not.toHaveBeenCalled();
  });

  it('tells its listeners when the last focused one changes', () => {
    const seen = vi.fn();
    const off = subscribeTargets(seen);
    const a = pane('claude · amber');
    seen.mockClear();
    a.field.focus();
    expect(seen).toHaveBeenCalledTimes(1);
    off();
  });

  it('still answers the focused target for the clipboard dialog, labelled or not', () => {
    const element = document.createElement('div');
    const field = document.createElement('textarea');
    element.append(field);
    document.body.append(element);
    element.getClientRects = () => [{}] as unknown as DOMRectList;
    const paste = vi.fn(() => true);
    unregister.push(registerClipboardTarget(element, paste));
    field.focus();
    expect(focusedClipboardTarget()?.('pwd', () => {})).toBe(true);
    expect(pasteTargets()).toEqual([]);
  });
});
