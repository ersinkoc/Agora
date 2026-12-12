// @vitest-environment jsdom
// t-6496: the phone's agent screen shows how mail reaches the agent ("Can't receive mail", "Wakes on mail", with the reason in words)
// and its helper permissions with Revoke, as the full-size view does, below the request cards.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { HelperGrant } from '../components/HelperGrants';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));
const { PhoneAgent } = await import('./Phone');

const base: AgentTileModel = { id: 'n1/a', name: 'claude · teal', accent: '', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'p', state: 'idle', preview: '' };
const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }];

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const mail = () => host.querySelector<HTMLElement>('[data-phone-mail]');

it('says a running agent nothing can reach cannot receive mail, and why', () => {
  const agent: AgentTileModel = { ...base, meshReach: { reach: 'none', reason: 'no-hook' } };
  act(() => root.render(<PhoneAgent agent={agent} agents={[agent]} machines={machines} approvals={[]} onBack={() => undefined} onOpen={() => undefined} />));
  expect(mail()?.dataset.phoneMail).toBe('none');
  expect(mail()?.textContent).toContain(t('agent-no-mail'));
  expect(mail()?.textContent).toContain(t('agent-no-mail-explain', { reason: 'no-hook' }));
});

it('says a closed agent mail starts again wakes on mail, and shows nothing for another reach', () => {
  const closed: AgentTileModel = { ...base, closed: true, state: 'finished', meshReach: { reach: 'resume', reason: '' } };
  act(() => root.render(<PhoneAgent agent={closed} agents={[closed]} machines={machines} approvals={[]} onBack={() => undefined} onOpen={() => undefined} />));
  expect(mail()?.dataset.phoneMail).toBe('resume');
  expect(mail()?.textContent).toContain(t('agent-wakes-on-mail-explain'));
  const reachable: AgentTileModel = { ...base, meshReach: { reach: 'wake', reason: '' } };
  act(() => root.render(<PhoneAgent agent={reachable} agents={[reachable]} machines={machines} approvals={[]} onBack={() => undefined} onOpen={() => undefined} />));
  expect(mail()).toBeNull();
});

it('lists what the agent may start without asking, with Revoke, below its requests', async () => {
  const grants: HelperGrant[] = [{ id: 'g1', kind: 'codex', folder: '/w', remaining: 2 }];
  const revoked: string[] = [];
  const list = vi.fn(async () => grants.filter((g) => !revoked.includes(g.id)));
  await act(async () => root.render(<PhoneAgent agent={base} agents={[base]} machines={machines} approvals={[]} onBack={() => undefined} onOpen={() => undefined}
    helperGrants={list} revokeGrant={async (_a, g) => { revoked.push(g.id); }} />));
  const line = host.querySelector(`[aria-label="${t('helper-grants')}"]`);
  expect(line?.textContent).toContain(t('helper-grant-line', { count: 2, kind: 'codex' }));
  const revoke = [...(line?.querySelectorAll('button') ?? [])].find((b) => b.textContent === t('helper-grant-revoke'));
  await act(async () => { revoke?.click(); });
  expect(revoked).toEqual(['g1']);
  expect(host.querySelector(`[aria-label="${t('helper-grants')}"]`)).toBeNull();
  // A viewer (no revoke) and a window without a hub (no list) show no line.
  act(() => root.render(<PhoneAgent agent={base} agents={[base]} machines={machines} approvals={[]} onBack={() => undefined} onOpen={() => undefined} helperGrants={list} />));
  expect(host.querySelector(`[aria-label="${t('helper-grants')}"]`)).toBeNull();
});
