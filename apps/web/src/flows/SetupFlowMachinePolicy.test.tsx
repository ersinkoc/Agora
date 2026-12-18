// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { SetupFlowDialog } from './SetupFlow';
import { fixedFlowSource } from './flowDemo';
import type { FlowTeam, MachineFlowChoice } from './flowSource';

it.each([
  { scenario: 'distinct names', firstName: 'Other server', actual: 'off', other: 'give_and_check', node: 'work', warning: true },
  { scenario: 'name-only holder', firstName: 'Other server', actual: 'off', other: 'give_and_check', node: undefined, warning: true },
  { scenario: 'same name, actual host off', firstName: 'Server', actual: 'off', other: 'give_and_check', node: 'work', warning: true },
  { scenario: 'same name, actual host enabled', firstName: 'Server', actual: 'give_and_check', other: 'off', node: 'work', warning: false },
  { scenario: 'same name, actual host offline', firstName: 'Server', actual: 'off', other: 'give_and_check', node: 'work', online: false, warning: false },
] satisfies { scenario: string; firstName: string; actual: MachineFlowChoice; other: MachineFlowChoice; node?: string; online?: boolean; warning: boolean }[])(
  'shows the bound machine’s policy in setup and confirmation: $scenario', async ({ firstName, actual, other, node, online, warning }) => {
    const team: FlowTeam = { roles: [
      { role: 'developer', agent: { node, name: 'Dev', machine: 'Server', running: true } },
      { role: 'reviewer', agent: { node: 'review', name: 'Rev', machine: 'Review PC', running: true } },
    ], agents: [] };
    const source = {
      ...fixedFlowSource('p', new Date(2026, 11, 11, 14).getTime()),
      team: () => team,
      machines: () => [
        { id: 'other', name: firstName, choice: other },
        { id: 'work', name: 'Server', choice: actual, online },
        { id: 'review', name: 'Review PC', choice: 'give' as const },
        { id: 'offline', name: 'Offline PC', choice: 'off' as const, online: false },
      ],
    };
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    // The digest only enables the final Sign button; no flow is signed or started here.
    const digest = vi.spyOn(crypto.subtle, 'digest').mockResolvedValue(new ArrayBuffer(32));
    const warningText = 'Developer runs on Server, where flow work is off.';
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
    try {
      act(() => root.render(<SetupFlowDialog source={source} flowKey="p" onClose={() => {}} />));
      expect(document.querySelector('[data-flow-machine="give"]')?.textContent).toContain('Receive tasks');
      const setup = document.querySelector('[data-flow-machine-warn]');
      await act(async () => document.querySelector<HTMLButtonElement>('[data-flow-start]')?.click());
      expect(document.querySelector('[data-flow-sign-confirm]')).not.toBeNull();
      const permissions = document.querySelector('[data-flow-sign-machines]')?.textContent;
      expect(permissions).toContain('Review PC (Receive tasks)');
      expect(permissions).toContain('Offline PC (Status unavailable)');
      if (online === false) expect(permissions).toContain('Server (Status unavailable)');
      const confirmation = document.querySelector('[data-flow-sign-warn]');
      expect([setup?.getAttribute('data-flow-machine-warn') ?? null, confirmation?.getAttribute('data-flow-sign-warn') ?? null],
        'both dialogs must use the policy of the Developer’s host, not another machine with the same name').toEqual(warning ? ['off', 'off'] : [null, null]);
      if (warning) {
        expect(setup?.textContent).toContain(warningText);
        expect(confirmation?.textContent).toContain(warningText);
      }
    } finally {
      act(() => root.unmount());
      vi.unstubAllGlobals();
      digest.mockRestore();
      host.remove();
    }
  },
);
