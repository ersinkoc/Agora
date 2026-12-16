// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { useProjectStarter } from './ProjectStart';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('useProjectStarter startOn guard', () => {
  afterEach(() => {
    document.body.innerHTML = '';
  });

  it('ignores a second synchronous startOn for the same project while in flight', async () => {
    let resolveInspect!: (v: never) => void;
    const inspect = vi.fn(() => new Promise<never>((r) => { resolveInspect = r; }));
    const starting = {
      machines: [{ id: 'm1', name: 'Node 1', online: true }],
      known: [],
      inspect,
      loadKinds: vi.fn(async () => []),
      launch: vi.fn(async () => ({ agentId: 'a1' })),
      openStart: vi.fn(),
    } as never;

    let starter!: ReturnType<typeof useProjectStarter>;
    function Harness() {
      starter = useProjectStarter(starting, []);
      return null;
    }

    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    await act(async () => { root.render(<Harness />); });

    const row = { key: 'proj1', name: 'Proj', folders: [{ node: 'm1', path: '/work/proj1' }] } as never;
    await act(async () => {
      void starter.startOn(row, 'm1', 'codex', '/work/proj1');
      void starter.startOn(row, 'm1', 'codex', '/work/proj1');
    });
    expect(inspect).toHaveBeenCalledTimes(1);

    resolveInspect({ projectId: 'other' } as never);
    await act(async () => { await Promise.resolve(); });
    act(() => root.unmount());
    host.remove();
  });
});
