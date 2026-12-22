// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { AddProjectDialog } from './SidebarProjects';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('AddProjectDialog choose guard', () => {
  afterEach(() => {
    document.body.innerHTML = '';
  });

  it('opens device settings without granting trust and restores the folder once on the same connection', async () => {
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
    await open(vi.fn());
    expect(input().value).toBe('');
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
