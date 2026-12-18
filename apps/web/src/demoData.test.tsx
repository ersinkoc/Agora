// @vitest-environment jsdom
// t-10828: the demo data is a chunk of its own. A window with a session never loads it; one without loads it, once, and draws again.
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it } from 'vitest';
import { demoData, demoFirst, loadDemo, loadedDemo, useDemo } from './demoData';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

function Machines({ want }: { want: boolean }) {
  const demo = useDemo(want);
  return <p>{demo ? demo.demoMachines.map((m) => m.name).join(', ') : 'none'}</p>;
}

describe('the demo data', () => {
  it('waits for the first paint only without a session, or in the gallery', () => {
    expect(demoFirst(false, '#/')).toBe(true);
    expect(demoFirst(false, '#/demo')).toBe(true);
    expect(demoFirst(true, '#/')).toBe(false);
    expect(demoFirst(true, '#/demo')).toBe(false);
    expect(demoFirst(true, '#/gallery')).toBe(true);
    expect(demoFirst(true, '#/gallery/settings')).toBe(true);
  });

  it('is not loaded by a window that does not want it, and is loaded once, then drawn, by one that does', async () => {
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    await act(async () => root.render(<Machines want={false} />));
    // Had it started a load, that load would have ended by now: the same module, imported here, has.
    await act(async () => { await import('./fixtures'); await new Promise((r) => setTimeout(r, 0)); });
    expect(demoData()).toBeUndefined();
    expect(() => loadedDemo()).toThrow();
    expect(host.textContent).toBe('none');

    // A session that ended: the window asks for it, and draws again once it came.
    await act(async () => root.render(<Machines want />));
    await act(async () => { await loadDemo(); });
    expect(host.textContent).toContain('Laptop');
    expect(loadedDemo().demoMachines.length).toBeGreaterThan(0);
    expect(loadDemo()).toBe(loadDemo());
    act(() => root.unmount());
    host.remove();
  });
});
