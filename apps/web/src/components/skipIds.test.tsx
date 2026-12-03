// @vitest-environment jsdom
// Real-machine run 2026-12-03 (RM-44): the mode-switch card read "Setting Approvals approvals" and "Switch to Turbo turbo". The id the
// answer is signed over is shown beside the agent's name only where it says something the name does not.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { ApprovalModel } from '../net/view';
import { SkipApproval, SkipSummary } from './SkipApproval';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const ask = (skip: Partial<NonNullable<ApprovalModel['skip']>>): ApprovalModel => ({
  id: 'n1/s1', node: 'n1', localId: 's1', agentId: 'n1/a', agentName: 'claude · amber', machineName: 'white', action: 'agent.skip_permissions', detail: '{}', expiresAtMs: Date.now() + 60_000,
  skip: { node: 'n1', agent: 'n1/a', agentKind: 'rm-acp', folder: '/w', optionType: 'config', option: 'approvals', optionName: 'Approvals', value: 'turbo', valueName: 'Turbo', ...skip },
});

let root: Root;
let host: HTMLDivElement;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });
const codes = () => [...host.querySelectorAll('code')].map((c) => c.textContent);

describe('a switch names each setting and choice once', () => {
  it('does not repeat an id that is its name', async () => {
    await act(async () => { root.render(<SkipApproval approval={ask({})} density="full" />); });
    expect(host.textContent).toContain('Approvals');
    expect(host.textContent).toContain('Turbo');
    expect(codes()).toEqual([]);
    await act(async () => { root.render(<SkipSummary approval={ask({})} />); });
    expect(host.textContent).toContain('Approvals · Switch to Turbo');
    expect(codes()).toEqual([]);
  });

  it('shows the id beside a name that differs from it', async () => {
    await act(async () => { root.render(<SkipApproval approval={ask({ optionName: 'Permissions', valueName: 'Bypass', value: 'yolo' })} density="full" />); });
    expect(codes()).toEqual(['approvals', 'yolo']);
    // No name at all: the id alone.
    await act(async () => { root.render(<SkipSummary approval={ask({ valueName: '', value: 'yolo' })} />); });
    expect(codes()).toEqual(['yolo']);
  });
});
