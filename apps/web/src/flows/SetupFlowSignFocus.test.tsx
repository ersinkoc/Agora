// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { SetupFlowDialog } from './SetupFlow';
import { fixedFlowSource } from './flowDemo';
import type { FlowTeam } from './flowSource';

// t-10406: closing the signing confirmation (Escape, Cancel) puts the keyboard back on "Start flow", not on the page body.
it.each(['escape', 'cancel'] as const)('returns focus to Start flow when the signing confirmation is closed by %s', async (how) => {
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  const digest = vi.spyOn(crypto.subtle, 'digest').mockResolvedValue(new ArrayBuffer(32));
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  try {
    const team: FlowTeam = { roles: [
      { role: 'developer', agent: { node: 'work', name: 'Dev', machine: 'Server', running: true } },
      { role: 'reviewer', agent: { node: 'review', name: 'Rev', machine: 'Review PC', running: true } },
    ], agents: [] };
    const source = {
      ...fixedFlowSource('p', new Date(2026, 11, 11, 14).getTime()),
      team: () => team,
      machines: () => [{ id: 'work', name: 'Server', choice: 'give_and_check' as const }, { id: 'review', name: 'Review PC', choice: 'give' as const }],
    };
    act(() => root.render(<SetupFlowDialog source={source} flowKey="p" onClose={() => {}} />));
    const start = document.querySelector<HTMLButtonElement>('[data-flow-start]')!;
    act(() => start.focus());
    await act(async () => start.click());
    const confirm = document.querySelector<HTMLElement>('[data-flow-sign-confirm]');
    expect(confirm).not.toBeNull();
    if (how === 'escape') {
      await act(async () => { confirm!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    } else {
      const cancel = [...confirm!.querySelectorAll('button')].find((b) => b.textContent === 'Cancel')!;
      await act(async () => cancel.click());
    }
    await act(async () => { await new Promise((r) => setTimeout(r, 20)); });
    expect(document.querySelector('[data-flow-sign-confirm]')).toBeNull();
    expect(document.activeElement).toBe(document.querySelector('[data-flow-start]'));
  } finally {
    act(() => root.unmount());
    vi.unstubAllGlobals();
    digest.mockRestore();
    host.remove();
  }
});
