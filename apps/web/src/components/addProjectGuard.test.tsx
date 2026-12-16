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
