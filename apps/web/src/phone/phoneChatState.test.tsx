// @vitest-environment jsdom
// t-5434 (UI round 9): a live chat agent's state is shown once, in its session row above the log (main-window.md: that row "is the
// only place a live chat agent's state and tokens are shown"); the phone's title bar leaves it out. A terminal agent, and a closed chat
// agent (its row has no state), keep the state under the name.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { PhoneAgent } from './Phone';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const agent: AgentTileModel = { id: 'n1/a1', name: 'fake · amber', accent: '', machine: 'laptop', machineId: 'n1', workspace: 'w', state: 'idle', preview: '' };
const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }];
const titleState = (a: AgentTileModel) => {
  act(() => root.render(<PhoneAgent agent={a} agents={[a]} machines={machines} approvals={[]} onOpen={() => undefined} onBack={() => undefined} />));
  return host.querySelector('.phone-title')?.parentElement?.querySelector('.kit-pill')?.textContent ?? null;
};

describe('the phone title bar and an agent\'s state (t-5434)', () => {
  it('leaves a live chat agent\'s state to its session row', () => {
    expect(titleState({ ...agent, terminal: false })).toBeNull();
  });
  it('keeps the state under the name for a terminal agent and a closed chat agent', () => {
    expect(titleState(agent)).toContain('Idle');
    expect(titleState({ ...agent, terminal: false, closed: true })).not.toBeNull();
  });
});
