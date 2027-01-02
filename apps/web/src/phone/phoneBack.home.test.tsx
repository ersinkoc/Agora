// @vitest-environment jsdom
// t-19180: who comes back after a weekend reads on the phone's Home, under the requests, how many agents failed and how many messages wait.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { PhoneHome } from './Phone';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }];
const agent = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id: `n1/${id}`, name: `claude · ${id}`, accent: '', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', state: 'idle', preview: '', ...over });
const draw = (agents: AgentTileModel[]) => act(() => root.render(<PhoneHome agents={agents} machines={machines} approvals={[]} link="live" onOpen={() => {}} />));
const line = () => host.querySelector('[data-phone-fleet]')?.textContent;
const unread = () => host.querySelector<HTMLAnchorElement>('[data-phone-home-unread]');

it('says the failed agents in its line and the unread messages in a row that opens Team chat', () => {
  draw([agent('a', { unreadMessages: 14 }), agent('b', { state: 'finished', closed: true, exitCode: 1, unreadMessages: 3 }), agent('c', { state: 'finished', closed: true, exitCode: 0 })]);
  expect(line()).toBe('1 failed, 1 idle');
  expect(unread()?.textContent).toBe('14 unread messages');
  expect(unread()?.getAttribute('href')).toBe('#/messages');
});

it('says neither at zero', () => {
  draw([agent('a')]);
  expect(line()).toBe('1 idle');
  expect(unread()).toBeNull();
});
