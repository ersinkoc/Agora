// @vitest-environment jsdom
// t-19513: a late part whose file does not come leaves the window standing, whoever forgot a boundary around it; a dialog says so in a
// small dialog, and the real one comes in its place without a reload.
import { act, Component, Suspense, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import * as Dialog from './kit/Dialog';
import { dialogPart } from './DialogPart';
import { latePart, lazyPart } from './UpdatedNotice';

const hub = vi.hoisted(() => ({ says: 'same' as 'same' | 'updated' }));
vi.mock('../net/partFiles', async (original) => ({ ...await original<typeof import('../net/partFiles')>(), verifyPartFiles: () => Promise.resolve(hub.says) }));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement, root: Root;
beforeEach(() => {
  setLanguage('en'); hub.says = 'same';
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
  vi.spyOn(console, 'error').mockImplementation(() => {});
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.restoreAllMocks(); });
const settle = async () => { for (let i = 0; i < 4; i++) await act(async () => { await new Promise((r) => setTimeout(r, 0)); }); };
const refused = () => Promise.reject(new TypeError('Failed to fetch dynamically imported module'));

it('a lazyPart with no boundary around it does not take its neighbours away', async () => {
  for (const says of ['same', 'updated'] as const) {
    hub.says = says;
    const Part = lazyPart<() => null>(refused);
    act(() => root.render(<><p data-beside="">beside</p><Suspense fallback={null}><Part key={says} /></Suspense></>));
    await settle();
    expect(host.querySelector('[data-beside]')).not.toBeNull();
    expect(host.querySelector(says === 'same' ? '[data-part-unavailable]' : '[data-part-updated]')).not.toBeNull();
  }
});

class Outer extends Component<{ children: ReactNode }, { error?: Error }> {
  state: { error?: Error } = {};
  static getDerivedStateFromError(error: Error) { return { error }; }
  render() { return this.state.error ? this.state.error.message : this.props.children; }
}

it('another error inside a part still goes on to the one further out', async () => {
  const Part = latePart(() => Promise.resolve({ default: (): null => { throw new Error('a mistake of its own'); } }));
  act(() => root.render(<Outer><Part /></Outer>));
  await settle();
  expect(host.textContent).toBe('a mistake of its own');
});

it('a small thing says it in one line of its own size', async () => {
  const Part = latePart<() => null>(refused, { small: 'w-36' });
  act(() => root.render(<Part />));
  await settle();
  const line = host.querySelector('[data-part-unavailable]');
  expect(line?.className).toContain('w-36');
  expect(line?.querySelector('.kit-callout')).toBeNull();
  expect(line?.querySelector('button')?.textContent).toContain('Retry now');
});

function Real({ close }: { close: () => void }) {
  return <Dialog.Root open onOpenChange={(open) => { if (!open) close(); }}><Dialog.Portal>
    <Dialog.Content aria-describedby={undefined} data-real=""><Dialog.Title>Real</Dialog.Title><Dialog.Close>Done</Dialog.Close></Dialog.Content>
  </Dialog.Portal></Dialog.Root>;
}
async function opened(load: () => Promise<{ default: typeof Real }>) {
  const Part = dialogPart(load, ({ close }) => ({ title: 'Choose a colour', close }));
  const draw = (open: boolean) => root.render(<><button data-opener="">Open</button>{open && <Part close={() => draw(false)} />}</>);
  act(() => draw(false));
  const opener = host.querySelector<HTMLButtonElement>('[data-opener]')!;
  opener.focus();
  act(() => draw(true));
  await settle();
  return opener;
}
const small = () => document.querySelector<HTMLElement>('[data-part-dialog]');
const again = () => small()!.querySelector<HTMLButtonElement>('[data-part-again]')!;

it('a dialog refused once comes by itself', async () => {
  let times = 0;
  await opened(() => (times++ ? Promise.resolve({ default: Real }) : refused()));
  expect(times).toBe(2);
  expect(small()).toBeNull();
  expect(document.querySelector('[data-real]')).not.toBeNull();
});

it('a dialog that does not come says so, has the keyboard, and gives it back on Escape', async () => {
  const opener = await opened(refused);
  expect(small()?.textContent).toContain('Choose a colour');
  expect(small()?.textContent).toContain('Nothing was changed.');
  expect(small()?.textContent).toContain('This part could not be loaded');
  expect(document.activeElement).toBe(again());
  act(() => { document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
  await settle();
  expect(small()).toBeNull();
  expect(document.activeElement).toBe(opener);
});

it('Retry brings the real dialog, and closing that one gives the keyboard to what opened the first', async () => {
  let there = false;
  const opener = await opened(() => (there ? Promise.resolve({ default: Real }) : refused()));
  there = true;
  act(() => again().click());
  await settle();
  expect(small()).toBeNull();
  const real = document.querySelector<HTMLElement>('[data-real]')!;
  expect(real.contains(document.activeElement)).toBe(true);
  act(() => real.querySelector('button')!.click());
  await settle();
  expect(document.activeElement).toBe(opener);
});

it('one that stays away after the button offers a reload and says so; the button keeps the keyboard', async () => {
  await opened(refused);
  act(() => again().click());
  await settle();
  expect(document.activeElement).toBe(again());
  expect(again().textContent).toContain('Reload');
  expect(small()?.textContent).toContain('Try reloading the window.');
});
