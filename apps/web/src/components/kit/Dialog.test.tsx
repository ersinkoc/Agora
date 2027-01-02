// @vitest-environment jsdom
import { act, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import * as Dialog from './Dialog';
import { readStyles } from '../../design/readStyles';
import { Menu } from '../../layout/Menu';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLElement;
let root: Root;
beforeEach(() => {
  host = document.createElement('main');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); });

it('lets a long repository name wrap in a dialog title', () => {
  expect(readStyles()).toMatch(/\.kit-dialog__title\s*\{[^}]*overflow-wrap:\s*anywhere/);
});

function Example({ remove, onCloseAutoFocus }: { remove?: boolean; onCloseAutoFocus?: (event: Event) => void }) {
  const [shown, show] = useState(false);
  return <>
    {!(remove && shown) && <Menu label="More" items={[{ label: 'Save as', run: () => show(true) }]}>More</Menu>}
    <button id="next">Next</button>
    {shown && <Dialog.Root open onOpenChange={show}><Dialog.Portal>
      <Dialog.Content aria-describedby={undefined} onCloseAutoFocus={onCloseAutoFocus}>
        <Dialog.Title>Save as</Dialog.Title><input autoFocus />
        <Dialog.Close>Cancel</Dialog.Close>
      </Dialog.Content>
    </Dialog.Portal></Dialog.Root>}
  </>;
}

function open(options: Parameters<typeof Example>[0] = {}) {
  act(() => root.render(<Example {...options} />));
  const opener = host.querySelector('button')!;
  act(() => { opener.focus(); opener.click(); });
  act(() => document.querySelector<HTMLElement>('[role=menuitem]')!.click());
  expect(document.activeElement?.tagName).toBe('INPUT');
  return opener;
}

function dismiss() {
  act(() => { document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })); });
  expect(document.querySelector('[role=dialog]')).toBeNull();
}

it('returns from a menu choice to the menu button even after a field took focus on mount', async () => {
  const opener = open();
  dismiss();
  await vi.waitFor(() => expect(document.activeElement === opener).toBe(true));
});

it('uses the surviving region if the opener was replaced', async () => {
  const opener = open({ remove: true });
  expect(opener.isConnected).toBe(false);
  dismiss();
  await vi.waitFor(() => expect(document.activeElement === host).toBe(true));
});

it('leaves a more specific close action in charge', async () => {
  const take = vi.fn((event: Event) => { event.preventDefault(); document.getElementById('next')?.focus(); });
  open({ onCloseAutoFocus: take });
  dismiss();
  await vi.waitFor(() => expect(take).toHaveBeenCalled());
  expect(document.activeElement?.id).toBe('next');
});

it('keeps focus when another action already moved it', async () => {
  open();
  dismiss();
  document.getElementById('next')?.focus();
  await new Promise(resolve => setTimeout(resolve, 30));
  expect(document.activeElement?.id).toBe('next');
});

it('leaves no extra Tab stop when the opener is disabled', async () => {
  const button = open();
  button.disabled = true;
  dismiss();
  await vi.waitFor(() => expect(document.activeElement === host).toBe(true));
  document.getElementById('next')?.focus();
  expect(host.hasAttribute('tabindex')).toBe(false);
});

it('preserves the built-in trigger path when there is no focused button at open', async () => {
  act(() => root.render(<Dialog.Root>
    <Dialog.Trigger>Open</Dialog.Trigger>
    <Dialog.Portal>
      <Dialog.Content aria-describedby={undefined}>
        <Dialog.Title>Options</Dialog.Title><Dialog.Close>Close</Dialog.Close>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>));
  const opener = host.querySelector('button')!;
  act(() => opener.click());
  dismiss();
  await vi.waitFor(() => expect(document.activeElement === opener).toBe(true));
});
