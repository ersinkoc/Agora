// @vitest-environment jsdom
// The phone's request card says where and how long on one line under its title, "laptop · asked 8 min ago" (t-4419; worded as Needs you
// says it since t-4479), with one separator between
// the two parts and none when either part is missing: no gap after the machine, no stray "·" before the time.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ApprovalModel } from '../net/view';
import { PhoneHome } from './Phone';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

const agent: AgentTileModel = { id: 'n1/a', name: 'claude · teal', accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'login-fix', state: 'needs-you', preview: '' };
const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }];
const ask = (over: Partial<ApprovalModel>): ApprovalModel =>
  ({ id: 'n1/p1', node: 'n1', localId: 'p1', agentId: 'n1/a', agentName: 'claude · teal', machineName: 'laptop', action: 'run_command', detail: 'npm test', expiresAtMs: 0, ...over });

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const draw = (x: ApprovalModel, agents: AgentTileModel[] = [agent]) => act(() => root.render(
  <PhoneHome view="needs" agents={agents} machines={machines} approvals={[x]} onResolve={() => true} link="live" onOpen={() => {}} />));
const where = () => host.querySelector('.phone-req .approval-req__where');

describe("the phone request card's where line", () => {
  it('reads "machine · time" with one separator in its text', () => {
    draw(ask({ requestedAtMs: Date.now() - 8 * 60_000 }));
    expect(where()?.textContent).toBe('laptop · asked 8 min ago');
  });

  it('is the machine alone, with no separator, when no time is known', () => {
    draw(ask({}));
    expect(where()?.textContent).toBe('laptop');
  });

  it('is the time alone, with no separator before it, when no machine is named', () => {
    draw(ask({ node: '', machineName: '', agentId: 'x/none', requestedAtMs: Date.now() - 8 * 60_000 }), []);
    expect(where()?.textContent).toBe('asked 8 min ago');
    // No empty machine part for a separator to follow (the line's parts are spaced by its flex gap).
    expect(where()?.querySelector('bdi')).toBeNull();
  });
});
