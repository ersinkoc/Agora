// @vitest-environment jsdom
// t-18853: a sentence that blamed one cause where there can be several says what is certain and where to look, and the switches for
// Tailscale access and a public name say that they do not know after any lost answer, the machine's own link included.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ReachSettings } from '../components/ReachSettings';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { giveTask } from './give';
import type { Reach } from './hubReach';
import { CommandError } from './live';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const reach: Reach = { passwordSet: true, listen: { addr: '0.0.0.0:7443', beyondLoopback: true, public: false }, tailscale: { state: 'ok', name: 'box.ts.net' },
  foreignServe: false, funnel: false, proxy: { state: 'on', hosts: ['hub.example.com'], header: 'x-real-ip' }, names: [], fromWindow: true, proxyFromWindow: true };
let host: HTMLDivElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });
const settle = () => act(async () => { await new Promise((r) => setTimeout(r, 0)); });
const words = () => [...host.querySelectorAll('[role="alert"], [role="status"]')].map((x) => x.textContent).join(' ');

describe('a change of access', () => {
  const press = async (area: string, label: string, e: unknown) => {
    const change = vi.fn(async () => { throw e; });
    await act(async () => { root.render(<ReachSettings load={async () => reach} toggle={change} sendProxy={change} linkLive />); });
    await settle();
    const button = [...host.querySelectorAll<HTMLButtonElement>(`${area} button`)].find((b) => b.textContent === label)!;
    await act(async () => { button.click(); });
    await settle();
    expect(change).toHaveBeenCalledTimes(1);
  };
  const lost = new CommandError('node.offline', { node_id: 'n1' });
  const unsent = new CommandError('node.offline', { node_id: 'n1', relayed: 'false' });
  it('does not know after the machine\'s link ended', async () => {
    await press('[data-reach-access]', t('reach-access-turn-on'), lost);
    expect(words()).toContain('may have changed');
  });
  it('does not know about the public name either', async () => {
    await press('[data-reach-proxy]', t('reach-proxy-turn-off', { host: 'hub.example.com' }), lost);
    expect(words()).toContain(t('reach-proxy-lost'));
  });
  it('says that the machine could not take it where it was never sent, or is another or older one', async () => {
    await press('[data-reach-access]', t('reach-access-turn-on'), unsent);
    expect(words()).toContain(t('reach-access-err-offline'));
  });
});

it('says that a task given again replaced the request that waited for permission', async () => {
  const agent = { id: 'n1/a', name: 'Ada', machineId: 'n1' } as AgentTileModel;
  const command = async () => { throw new CommandError('approval.grant_required', {}); };
  const first = await giveTask(command, agent, { projectId: 'p', taskId: 't', title: 'T' } as never);
  await giveTask(command, agent, { projectId: 'p', taskId: 't', title: 'T' } as never);
  expect(first.ok).toBe(false);
  if (!first.ok) await expect(first.grant).resolves.toEqual({ ok: false, key: 'give-replaced' });
});

it('blames no single cause in either language', () => {
  for (const lang of ['en', 'tr'] as const) {
    setLanguage(lang);
    expect(t('approval-clock-off'), lang).toMatch(/Try again|Yeniden deneyin/);
    expect(t('install-err-off'), lang).toContain('agents.install');
    expect(t('self-update-err-policy-off'), lang).toContain('agents.self_update');
    expect(t('self-update-err-policy-off'), lang).toContain('agents.install');
  }
});
