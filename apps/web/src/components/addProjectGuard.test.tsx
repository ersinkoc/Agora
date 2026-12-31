// @vitest-environment jsdom
import { act, useLayoutEffect } from 'react';
import { flushSync } from 'react-dom';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { clearReloadDrafts, setDraftOwner } from '../net/reloadDrafts';
import { t } from '../i18n';
import { resetProjectList } from '../net/projectList';
import { AddProjectDialog, useRemovedForgetsFolder } from './SidebarProjects';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('AddProjectDialog choose guard', () => {
  afterEach(() => {
    document.body.innerHTML = '';
    clearReloadDrafts();
  });

  const laptop = { id: 'm1', name: 'Laptop', online: true, os: 'linux' }, server = { ...laptop, id: 'm2', name: 'Server' };
  /** The dialog of one window: `draw` shows it with that inspect callback and those machines, `close` presses Escape. */
  const dialog = () => {
    const root = createRoot(document.body.appendChild(document.createElement('div')));
    const draw = (inspect: unknown, shown = true, machines: unknown = [laptop]) => act(async () => {
      root.render(shown && <AddProjectDialog onClose={() => {}} adding={{ machines, known: [], inspect } as never} />); });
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

  const chosen = () => document.querySelector('[data-project-add] [role=radio][aria-checked=true]')?.textContent;
  const press = (label: string) => act(async () => { [...document.querySelectorAll<HTMLButtonElement>('[data-project-add] button')].find((b) => b.textContent === label)!.click(); });

  it('takes the machine from a list that comes after the dialog, and keeps what is typed then', async () => {
    const d = dialog(), inspect = vi.fn(() => new Promise(() => {}));
    await d.draw(inspect, true, []);
    await d.draw(inspect);
    await d.type('/work/unsent');
    await press(t('start-select-directory'));
    expect(inspect).toHaveBeenCalledExactlyOnceWith('m1', '/work/unsent', false);
    await d.draw(inspect, false);
    await d.draw(inspect);
    expect(d.input().value).toBe('/work/unsent');
    d.end();
  });

  it('shows a typed folder while its machine is away, never under another machine', async () => {
    const d = dialog(), inspect = vi.fn();
    await d.draw(inspect, true, [server, laptop]);
    await press('Laptop');
    await d.type('/work/unsent');
    const gone = [server, { ...laptop, online: false }];
    for (const machines of [gone, [server], []]) {
      // While it stands open, and when it is opened again.
      for (const reopened of [false, true]) {
        if (reopened) await d.draw(inspect, false);
        await d.draw(inspect, true, machines);
        expect(d.input().value).toBe('/work/unsent');
        expect(chosen()).toBe(t('map-machine-offline', { name: machines === gone ? 'Laptop' : 'm1' }));
        await press(t('start-select-directory'));
      }
    }
    expect(inspect).not.toHaveBeenCalled();
    await d.draw(inspect, true, [server, laptop]);
    expect(chosen()).toBe('Laptop');
    await press(t('start-select-directory'));
    expect(inspect).toHaveBeenCalledExactlyOnceWith('m1', '/work/unsent', false);
    d.end();
  });

  it('lets the person take the words to another machine when theirs is gone for good', async () => {
    const d = dialog(), inspect = vi.fn(() => new Promise(() => {}));
    await d.draw(inspect, true, [server, laptop]);
    await press('Laptop');
    await d.type('/work/unsent');
    await d.draw(inspect, true, [server]);
    await press('Server');
    expect(chosen()).toBe('Server');
    expect(document.querySelectorAll('[data-project-add] [role=radio]')).toHaveLength(1);
    expect(d.input().value).toBe('/work/unsent');
    await press(t('start-select-directory'));
    expect(inspect).toHaveBeenCalledExactlyOnceWith('m2', '/work/unsent', false);
    d.end();
  });

  it('forgets the folder once it is added, also when the dialog is drawn once more before it goes', async () => {
    const d = dialog(), inspect = vi.fn(async (_node: string, path: string) => ({ path, projectId: 'id:added', gitRoot: path, branch: 'main', portable: false }));
    await d.draw(inspect);
    await d.type('/work/added');
    await press(t('start-select-directory'));
    await act(async () => { document.querySelector<HTMLButtonElement>('[data-project-add-confirm]')!.click(); });
    await d.draw(vi.fn());
    await d.draw(inspect, false);
    await d.draw(inspect);
    expect(d.input().value).toBe('');
    d.end();
    localStorage.clear();
    resetProjectList();
  });

  it('keeps a typed folder when the page takes the dialog away, and forgets it once cleared', async () => {
    const d = dialog(), inspect = vi.fn();
    await d.draw(inspect);
    await d.type('/work/unsent');
    await d.draw(inspect, false);
    await d.draw(inspect);
    expect(d.input().value).toBe('/work/unsent');
    await d.type('');
    await d.draw(inspect, false);
    await d.draw(inspect);
    expect(d.input().value).toBe('');
    d.end();
  });

  it('keeps words the dialog had no time to draw before it closed', async () => {
    const d = dialog(), inspect = vi.fn();
    await d.draw(inspect);
    // Typed while React commits something else: it cannot draw the words at once.
    let left: string | undefined;
    const Busy = () => {
      useLayoutEffect(() => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(d.input(), '/work/unsent');
        d.input().dispatchEvent(new Event('input', { bubbles: true }));
        left = d.input().value;
        document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      }, []);
      return null;
    };
    const other = createRoot(document.body.appendChild(document.createElement('div')));
    await act(async () => { other.render(<Busy />); });
    expect(left).toBe('/work/unsent');
    await d.draw(inspect, false);
    await d.draw(inspect);
    expect(d.input().value).toBe('/work/unsent');
    act(() => other.unmount());
    d.end();
  });

  it('keeps words typed just before a drawing that comes ahead of React\'s own listener (t-18239)', async () => {
    const root = createRoot(document.body.appendChild(document.createElement('div')));
    const draw = () => root.render(<AddProjectDialog onClose={() => {}} adding={{ machines: [laptop], known: [], inspect: vi.fn() } as never} />);
    const field = () => document.querySelector<HTMLInputElement>('[data-project-add] input:not([type])')!;
    await act(async () => draw());
    // A browser may run waiting work between two listeners of one event; a page's script cannot, so the drawing is forced here.
    const between = vi.fn(() => flushSync(draw));
    addEventListener('input', between, { capture: true, once: true });
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(field(), '/work/unsent');
      field().dispatchEvent(new Event('input', { bubbles: true }));
    });
    expect(between).toHaveBeenCalledOnce();
    expect(field().value).toBe('/work/unsent');
    await act(async () => root.render(null));
    await act(async () => draw());
    expect(field().value).toBe('/work/unsent');
    act(() => root.unmount());
  });

  it('shows the folder that was pressed or looked through, and leaves typed words after a refusal', async () => {
    const root = createRoot(document.body.appendChild(document.createElement('div')));
    const inspect = vi.fn(async (_node: string, path: string) => { if (path !== '/work/good') throw { code: 'directory.not_found' }; return { path: '/work/good/real', projectId: 'id:good', gitRoot: '', branch: '', portable: false }; });
    const list = vi.fn(async () => ({ path: '/srv/seen', parent: '/srv', entries: [], truncated: false }));
    await act(async () => { root.render(<AddProjectDialog onClose={() => {}}
      adding={{ machines: [laptop], known: [{ node: 'm1', path: '/work/known', label: 'Known' }], inspect, list } as never} />); });
    const field = () => document.querySelector<HTMLInputElement>('[data-project-add] input:not([type])')!;
    const type = (words: string) => act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(field(), words);
      field().dispatchEvent(new Event('input', { bubbles: true }));
    });
    const refused = () => document.querySelector('[data-project-add] [role=alert]');
    await type('/work/typed');
    await press(t('start-select-directory'));
    expect(refused()).not.toBeNull();
    expect(field().value).toBe('/work/typed');
    await act(async () => { document.querySelector<HTMLButtonElement>('[data-project-add] li .kit-row')!.click(); });
    expect(inspect).toHaveBeenLastCalledWith('m1', '/work/known', false);
    expect(refused()).not.toBeNull();
    expect(field().value).toBe('/work/known');
    await press(t('start-browse'));
    await act(async () => { [...document.querySelectorAll<HTMLButtonElement>('[data-project-add] [aria-busy] button')].find((b) => b.textContent === t('start-select-directory'))!.click(); });
    expect(inspect).toHaveBeenLastCalledWith('m1', '/srv/seen', false);
    expect(field().value).toBe('/srv/seen');
    // A folder that was read is shown by its own path; Change gives the field back with it.
    await type('/work/good');
    await press(t('start-select-directory'));
    await press(t('ide-folder-change'));
    expect(field().value).toBe('/work/good/real');
    act(() => root.unmount());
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

  it('opens device settings without granting trust and restores the folder until it is cleared or added', async () => {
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
    expect(input().value).toBe('/work/repo');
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
