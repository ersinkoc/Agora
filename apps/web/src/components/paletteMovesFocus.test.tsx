// @vitest-environment jsdom
// t-6414: the keyboard goes back to what had it when the palette opened, unless what was chosen put it somewhere (Radix's dialog handed
// it to a trigger the palette does not have, so it was left on nothing). A command that moves the keyboard (to the window's notice, a
// typing bar) runs as the palette closes; others run at once.
import * as Dialog from '@radix-ui/react-dialog';
import { act, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { CommandPalette, type PaletteItem } from './CommandPalette';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); document.body.replaceChildren(); });

/** A window with an opener, a target and, for `opens`, a dialog of its own that a command opens (as Start an agent or Settings do). */
let openDialog: () => void = () => {};
function Window({ item }: { item: PaletteItem }) {
  const [open, setOpen] = useState(false);
  const [dialog, setDialog] = useState(false);
  openDialog = () => setDialog(true);
  return <>
    <button type="button" data-opener="" onClick={() => setOpen(true)}>open</button>
    <button type="button" data-target="">target</button>
    {open && <CommandPalette items={[item]} onClose={() => setOpen(false)} />}
    {dialog && <Dialog.Root open onOpenChange={setDialog}><Dialog.Portal><Dialog.Content aria-describedby={undefined} data-own-dialog="">
      <Dialog.Title>Start an agent</Dialog.Title><input data-own-field="" />
    </Dialog.Content></Dialog.Portal></Dialog.Root>}
  </>;
}

/** Opens the palette from the opener, chooses its one item with Enter, and lets the palette's close finish. */
async function chooseFrom(item: PaletteItem) {
  act(() => root.render(<Window item={item} />));
  const opener = document.querySelector<HTMLButtonElement>('[data-opener]')!;
  opener.focus();
  act(() => opener.click());
  const input = document.querySelector<HTMLInputElement>('.palette input')!;
  expect(document.activeElement).toBe(input);
  act(() => { input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); });
  await act(async () => { await new Promise((r) => setTimeout(r, 20)); });
  expect(document.querySelector('.palette')).toBeNull();
}

describe('a palette command that moves the keyboard (t-6414)', () => {
  it('runs as the palette closes, and the keyboard stays where it put it', async () => {
    const seen: (Element | null)[] = [];
    await chooseFrom({ id: 'notice', label: 'Go to the notice', movesFocus: true, run: () => {
      seen.push(document.querySelector('.palette'));
      document.querySelector<HTMLButtonElement>('[data-target]')?.focus();
    } });
    expect(seen).toEqual([null]);
    expect(document.activeElement).toBe(document.querySelector('[data-target]'));
  });
  it('leaves the hand-back to the opener when it finds nothing to take the keyboard', async () => {
    const run = vi.fn();
    await chooseFrom({ id: 'notice', label: 'Go to the notice', movesFocus: true, run });
    expect(run).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(document.querySelector('[data-opener]'));
  });
  it('gives the keyboard back to the opener when the palette is closed with Esc', async () => {
    act(() => root.render(<Window item={{ id: 'x', label: 'X', run: () => {} }} />));
    const opener = document.querySelector<HTMLButtonElement>('[data-opener]')!;
    opener.focus();
    act(() => opener.click());
    act(() => { document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    await act(async () => { await new Promise((r) => setTimeout(r, 20)); });
    expect(document.querySelector('.palette')).toBeNull();
    expect(document.activeElement).toBe(opener);
  });
  it('leaves the keyboard in a dialog the command opened (Start an agent, Settings), not back on the opener', async () => {
    await chooseFrom({ id: 'agent.start', label: 'Start an agent', run: () => openDialog() });
    const own = document.querySelector('[data-own-dialog]');
    expect(own).not.toBeNull();
    expect(own?.contains(document.activeElement)).toBe(true);
    expect(document.activeElement).not.toBe(document.querySelector('[data-opener]'));
  });
  it('runs any other command at once, and the keyboard goes back to the opener', async () => {
    let palette: Element | null | undefined;
    await chooseFrom({ id: 'other', label: 'Other', run: () => { palette = document.querySelector('.palette'); } });
    expect(palette).not.toBeNull();
    expect(document.activeElement).toBe(document.querySelector('[data-opener]'));
  });
});
