// @vitest-environment jsdom
// F518534: on a phone, Back closes what is open over the page, one at a time, and the page under it stays.
import * as Dialog from '@radix-ui/react-dialog';
import { act, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { AskDialog } from '../components/AskDialog';
import { useBackCloses } from './backCloses';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const settled = () => act(() => new Promise<void>((done) => setTimeout(done, 30)));
const back = async () => { history.back(); await settled(); await settled(); };
const open = () => [...document.querySelectorAll('[role=dialog]')].map((d) => d.getAttribute('aria-label'));

function One({ name, busy, onClose }: { name: string; busy?: boolean; onClose: () => void }) {
  return (
    <Dialog.Root open onOpenChange={(o) => { if (!o) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Content aria-label={name} aria-describedby={undefined} onEscapeKeyDown={(e) => { if (busy) e.preventDefault(); }}>
          <Dialog.Title>{name}</Dialog.Title>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
let show: (names: string[], busy?: boolean) => void;
function Window({ phone = true }: { phone?: boolean }) {
  useBackCloses(phone);
  const [[names, busy], set] = useState<[string[], boolean]>([[], false]);
  show = (n, b = false) => set([n, b]);
  return <>{names.map((n) => <One key={n} name={n} busy={busy} onClose={() => set([names.filter((x) => x !== n), busy])} />)}</>;
}

let host: HTMLElement;
let root: Root;
beforeEach(async () => {
  host = document.createElement('div');
  host.id = 'root';
  document.body.append(host);
  root = createRoot(host);
  location.hash = '#/before';
  await settled();
  location.hash = '#/here';
  await settled();
});
afterEach(async () => { act(() => root.unmount()); host.remove(); await settled(); });

it('closes the top one first, then the one under it, and only then leaves the page', async () => {
  act(() => root.render(<Window />));
  act(() => show(['start']));
  await settled();
  act(() => show(['start', 'folder']));
  await settled();
  await back();
  expect([open(), location.hash]).toEqual([['start'], '#/here']);
  await back();
  expect([open(), location.hash]).toEqual([[], '#/here']);
  await back();
  expect(location.hash).toBe('#/before');
});

it('leaves a dialog that is busy open, on the same page, however often Back is pressed', async () => {
  act(() => root.render(<Window />));
  act(() => show(['updating'], true));
  await settled();
  await back();
  await back();
  expect([open(), location.hash]).toEqual([['updating'], '#/here']);
  act(() => show([]));
  await settled();
  await back();
  expect(location.hash).toBe('#/before');
});

it('keeps one entry when a dialog is replaced by another', async () => {
  act(() => root.render(<Window />));
  act(() => show(['ask']));
  await settled();
  act(() => show(['grant']));
  await settled();
  await back();
  expect([open(), location.hash]).toEqual([[], '#/here']);
  await back();
  expect(location.hash).toBe('#/before');
});

it('answers a yes or no question with no', async () => {
  const [yes, close] = [vi.fn(), vi.fn()];
  function Asks() { useBackCloses(true); const [on, set] = useState(true); return on ? <AskDialog question="Delete it?" action="Delete" onYes={yes} onClose={() => { close(); set(false); }} /> : null; }
  act(() => root.render(<Asks />));
  await settled();
  // The focus may stand on Yes: Back is still a no.
  document.querySelector<HTMLElement>('[data-ask-yes]')?.focus();
  await back();
  expect([yes.mock.calls.length, close.mock.calls.length, location.hash]).toEqual([0, 1, '#/here']);
});

it('leaves Back alone in a window that is not a phone', async () => {
  act(() => root.render(<Window phone={false} />));
  act(() => show(['start']));
  await settled();
  await back();
  expect([open(), location.hash]).toEqual([['start'], '#/before']);
});

it.each([-2, -1])('keeps a second tap while a sheet is closing (history.go(%i))', async distance => {
  act(() => root.render(<Window />));
  act(() => show(['start']));
  await settled();
  // Hold the traversal while the second tap creates an entry. The step can land on the underlying page or the sheet.
  const step = vi.spyOn(history, 'back').mockImplementationOnce(() => {});
  try {
    act(() => show([]));
    await settled();
    expect(step).toHaveBeenCalledTimes(1);
    location.hash = '#/agents';
    await settled();
    history.go(distance);
    await settled();
    await settled();
    expect(location.hash).toBe('#/agents');
    await back();
    expect(location.hash).toBe('#/here');
    await back();
    expect(location.hash).toBe('#/before');
  } finally { step.mockRestore(); }
});

it('keeps another sheet opened before the step arrives, then Back closes it', async () => {
  act(() => root.render(<Window />));
  act(() => show(['first']));
  await settled();
  const step = vi.spyOn(history, 'back').mockImplementationOnce(() => {});
  try {
    act(() => show([]));
    await settled();
    expect(step).toHaveBeenCalledTimes(1);
    act(() => show(['second']));
    await settled();
    await back();
    expect([open(), location.hash]).toEqual([['second'], '#/here']);
    await back();
    expect([open(), location.hash]).toEqual([[], '#/here']);
    await back();
    expect(location.hash).toBe('#/before');
  } finally { step.mockRestore(); }
});

it('can close the next sheet when the browser dropped a previous step', async () => {
  act(() => root.render(<Window />));
  act(() => show(['first']));
  await settled();
  const step = vi.spyOn(history, 'back').mockImplementationOnce(() => {});
  try {
    act(() => show([]));
    await settled();
    expect(step).toHaveBeenCalledTimes(1);
    act(() => show(['second']));
    await settled();
    act(() => show([]));
    await settled();
    await settled();
    expect(step).toHaveBeenCalledTimes(2);
    expect(location.hash).toBe('#/here');
    await back();
    expect(location.hash).toBe('#/before');
  } finally { step.mockRestore(); }
});
