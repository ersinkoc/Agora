// @vitest-environment jsdom
// t-6385: a right-click menu (drawn by the window's one host, outside the dialog) works inside a modal dialog: it takes the focus,
// Escape closes it and not the dialog, a choice in it runs and leaves the dialog open, and a press outside it closes only the menu.
import * as Dialog from '@radix-ui/react-dialog';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { ContextMenuHost, closeContextMenu, openContextMenu } from './ContextMenu';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => closeContextMenu());
  act(() => root.unmount());
  host.remove();
});

const menu = () => document.body.querySelector<HTMLElement>('[role=menu]');
const dialog = () => document.body.querySelector<HTMLElement>('[role=dialog]');
const key = (el: Element, k: string) => act(() => { el.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true })); });
const press = (el: Element) => act(() => {
  // jsdom has no PointerEvent: a MouseEvent with the pointer's fields is what React and Radix read.
  const e = new MouseEvent('pointerdown', { bubbles: true, cancelable: true, button: 0 });
  Object.defineProperty(e, 'pointerType', { value: 'mouse' });
  el.dispatchEvent(e);
});

function draw(onOpenChange: (open: boolean) => void) {
  act(() => root.render(<>
    <Dialog.Root open onOpenChange={onOpenChange}>
      <Dialog.Portal>
        <Dialog.Content aria-describedby={undefined}>
          <Dialog.Title>Board</Dialog.Title>
          <div data-testid="card-frame"><button type="button" data-testid="card">Card</button></div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
    <ContextMenuHost />
  </>));
}

async function openMenu(run: () => void) {
  const card = document.querySelector<HTMLElement>('[data-testid=card]')!;
  act(() => card.focus());
  // As a board card opens it: the card (which takes no focus) is the opener, its button has the focus.
  const frame = document.querySelector<HTMLElement>('[data-testid=card-frame]')!;
  act(() => openContextMenu('Card menu', [{ label: 'Copy task id', run }, { label: 'Move up', run: () => {} }], 10, 10, frame));
  // Radix registers a layer and pauses a focus trap a render after it mounts.
  await act(async () => { await new Promise((r) => setTimeout(r, 0)); });
  return card;
}

it('takes the focus inside a modal dialog, and Escape closes the menu, not the dialog', async () => {
  const onOpenChange = vi.fn();
  draw(onOpenChange);
  const card = await openMenu(() => {});
  expect(menu()).not.toBeNull();
  expect(document.activeElement?.textContent).toBe('Copy task id');
  key(document.activeElement!, 'ArrowDown');
  expect(document.activeElement?.textContent).toBe('Move up');
  key(document.activeElement!, 'Escape');
  expect(menu()).toBeNull();
  expect(onOpenChange).not.toHaveBeenCalled();
  expect(dialog()).not.toBeNull();
  expect(document.activeElement).toBe(card);
});

it('runs a choice made with the pointer and leaves the dialog open', async () => {
  const onOpenChange = vi.fn();
  const run = vi.fn();
  draw(onOpenChange);
  await openMenu(run);
  const row = [...menu()!.querySelectorAll<HTMLElement>('[role^=menuitem]')].find((b) => b.textContent === 'Copy task id')!;
  press(row);
  act(() => row.click());
  expect(run).toHaveBeenCalledOnce();
  expect(onOpenChange).not.toHaveBeenCalled();
  expect(menu()).toBeNull();
});

it('closes only the menu on a press inside the dialog outside the menu', async () => {
  const onOpenChange = vi.fn();
  draw(onOpenChange);
  const card = await openMenu(() => {});
  press(card);
  expect(menu()).toBeNull();
  expect(onOpenChange).not.toHaveBeenCalled();
});

it('goes back one level on Escape in a submenu, and closes on the next, outside a dialog as before', async () => {
  act(() => root.render(<><button type="button" data-testid="opener">Open</button><ContextMenuHost /></>));
  const opener = document.querySelector<HTMLElement>('[data-testid=opener]')!;
  act(() => opener.focus());
  act(() => openContextMenu('Row menu', [{ label: 'Move to', items: [{ label: 'To do', run: () => {} }] }], 10, 10, opener));
  await act(async () => { await new Promise((r) => setTimeout(r, 0)); });
  act(() => (document.activeElement as HTMLElement).click());
  expect([...menu()!.querySelectorAll('[role^=menuitem]')].map((b) => b.textContent)).toEqual(['Back', 'To do']);
  key(document.activeElement!, 'Escape');
  expect(menu()).not.toBeNull();
  expect([...menu()!.querySelectorAll('[role^=menuitem]')].map((b) => b.textContent)).toEqual(['Move to']);
  key(document.activeElement ?? document.body, 'Escape');
  expect(menu()).toBeNull();
  expect(document.activeElement).toBe(opener);
});

it('listens for Escape on the window only while a menu is open', async () => {
  const add = vi.spyOn(window, 'addEventListener');
  const remove = vi.spyOn(window, 'removeEventListener');
  const escapes = (spy: typeof add) => spy.mock.calls.filter(([type, , options]) => type === 'keydown' && options === true).length;
  act(() => root.render(<><button type="button" data-testid="opener">Open</button><ContextMenuHost /></>));
  expect(escapes(add)).toBe(0);
  const opener = document.querySelector<HTMLElement>('[data-testid=opener]')!;
  act(() => openContextMenu('Row menu', [{ label: 'Copy', run: () => {} }], 10, 10, opener));
  expect(escapes(add)).toBe(1);
  expect(escapes(remove)).toBe(0);
  act(() => closeContextMenu());
  expect(escapes(remove)).toBe(1);
  add.mockRestore();
  remove.mockRestore();
});
