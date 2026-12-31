// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { clearReloadDrafts, setDraftOwner } from '../net/reloadDrafts';
import { AddProjectDialog, useRemovedForgetsFolder } from './SidebarProjects';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('AddProjectDialog choose guard', () => {
  afterEach(() => {
    document.body.innerHTML = '';
    clearReloadDrafts();
  });

  /** The dialog of one window: `open` draws it with that inspect callback, `close` presses Escape. */
  const dialog = () => {
    const root = createRoot(document.body.appendChild(document.createElement('div')));
    const draw = (inspect: unknown, shown = true) => act(async () => { root.render(shown && <AddProjectDialog onClose={() => {}} adding={{
      machines: [{ id: 'm1', name: 'Laptop', online: true, os: 'linux' }], known: [], inspect } as never} />); });
    const input = () => document.querySelector<HTMLInputElement>('[data-project-add] input:not([type])')!;
    return { draw, input,
      type: (words: string) => act(async () => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input(), words);
        input().dispatchEvent(new Event('input', { bubbles: true }));
      }),
      close: async (inspect: unknown) => {
        await act(async () => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
        await draw(inspect, false);
      },
      end: () => act(() => root.unmount()) };
  };

  it('keeps the typed words, never the folder looked at, when this browser\'s device is read late or is another one (t-18239)', async () => {
    const d = dialog(), before = vi.fn(), after = vi.fn();
    await d.draw(before);
    await d.type('/work/unsent');
    await d.close(before);
    await d.draw(after);
    expect(d.input().value).toBe('/work/unsent');
    // Only the words are kept: the folder is looked at again before it can be added.
    expect(document.querySelector<HTMLButtonElement>('[data-project-add-confirm]')!.disabled).toBe(true);
    expect(after).not.toHaveBeenCalled();
    d.end();
  });

  it('forgets a typed folder when this browser\'s device is removed, and what was typed until a new key takes its place', async () => {
    const root = createRoot(document.body.appendChild(document.createElement('div')));
    const Window = ({ removed }: { removed: boolean }) => { useRemovedForgetsFolder(removed); return null; };
    const window = (removed: boolean) => act(async () => { root.render(<Window removed={removed} />); });
    const d = dialog(), inspect = vi.fn();
    const typeAndClose = async () => { await d.draw(inspect); await d.type('/work/unsent'); await d.close(inspect); };
    const left = async () => { await d.draw(inspect); const { value } = d.input(); await d.draw(inspect, false); return value; };
    await window(false);
    await typeAndClose();
    await window(true);
    expect(await left()).toBe('');
    await typeAndClose();
    await window(false);
    expect(await left()).toBe('');
    d.end();
    act(() => root.unmount());
  });

  it.each([
    ['a sign-out or Lock', () => clearReloadDrafts()],
    ['another person', () => setDraftOwner('https://hub', 'p2')],
    ['another hub', () => setDraftOwner('https://other', 'p1')],
  ])('forgets a typed folder at %s, closed or still open', async (_name, leave) => {
    const inspect = vi.fn();
    for (const open of [false, true]) {
      setDraftOwner('https://hub', 'p1');
      const d = dialog();
      await d.draw(inspect);
      await d.type('/work/unsent');
      if (!open) await d.close(inspect);
      act(leave);
      if (open) await d.close(inspect);
      await d.draw(inspect);
      expect(d.input().value).toBe('');
      d.end();
      clearReloadDrafts();
    }
  });

  it('opens device settings without granting trust and restores the folder once', async () => {
    const inspect = vi.fn().mockRejectedValue({ code: 'approval.signature_invalid' });
    const onClose = vi.fn();
    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    const open = async (check = inspect) => {
      const adding = {
        machines: [{ id: 'm1', name: 'Laptop', online: true, os: 'linux' }],
        known: [{ node: 'm1', path: '/work/repo', label: 'Example' }], inspect: check,
      } as never;
      await act(async () => { root.render(<AddProjectDialog adding={adding} onClose={onClose} />); });
    };
    const close = () => act(() => root.render(null));
    const input = () => document.querySelector<HTMLInputElement>('[data-project-add] input:not([type])')!;
    await open();
    await act(async () => { document.querySelector<HTMLButtonElement>('[data-project-add] li .kit-row')!.click(); });
    const link = document.querySelector<HTMLAnchorElement>('[data-project-add] [role=alert] a')!;
    expect(link.getAttribute('href')).toBe('#/device/devices');
    link.addEventListener('click', (e) => e.preventDefault());
    act(() => link.click());
    expect(onClose).toHaveBeenCalledOnce();
    close();
    await open();
    expect(input().value).toBe('/work/repo');
    expect(document.querySelector<HTMLButtonElement>('[data-project-add-confirm]')!.disabled).toBe(true);
    expect(inspect).toHaveBeenCalledOnce();
    close();
    await open();
    expect(input().value).toBe('');
    act(() => root.unmount());
  });

  it('ignores duplicate choose click while adding.inspect is in flight', async () => {
    let resolveInspect!: (v: never) => void;
    const inspect = vi.fn(() => new Promise<never>((r) => { resolveInspect = r; }));
    const adding = {
      machines: [{ id: 'm1', name: 'Node 1', online: true, os: 'linux' }],
      known: [],
      inspect,
    } as never;

    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    await act(async () => { root.render(<AddProjectDialog adding={adding} onClose={() => {}} />); });

    const input = document.body.querySelector<HTMLInputElement>('[data-project-add] input:not([type="checkbox"])')!;
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!;
    await act(async () => {
      setter.call(input, '/work/repo');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    const selectBtn = [...document.body.querySelectorAll<HTMLButtonElement>('[data-project-add] button')]
      .find((b) => b.className.includes('primary') && !b.hasAttribute('data-project-add-confirm'))!;

    await act(async () => {
      selectBtn.click();
      selectBtn.click();
    });
    expect(inspect).toHaveBeenCalledTimes(1);

    resolveInspect({ path: '/work/repo', projectId: 'p1', gitRoot: '/work/repo', branch: 'main', portable: false } as never);
    await act(async () => { await Promise.resolve(); });
    act(() => root.unmount());
    host.remove();
  });
});
