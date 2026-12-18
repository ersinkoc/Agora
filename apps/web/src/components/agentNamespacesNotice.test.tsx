// @vitest-environment jsdom
// ADR-0151 (t-10724): a machine whose confined agents get no namespace of their own says so on its card, with why and, when the
// machine knows it, the one command to run as administrator (as text, only one of the two kept commands); nothing when they do.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import { applyEvent, fromSnapshot, machines, type MachineModel } from '../net/view';
import { AgentNamespacesNotice } from './AgentNamespaces';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.replaceChildren(); });

const plain = (s: string | null) => (s ?? '').replace(/[⁦-⁩]/g, '');
const FIX = 'sudo /usr/libexec/agora-step/agora confinement enable-namespaces /usr/libexec/agora-step/agora';
const machine = (over: Partial<MachineModel> = {}): MachineModel => ({ id: 'gmktec', name: 'gmktec', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0, ...over });

describe("a machine's confined agents without namespaces of their own (t-10724)", () => {
  it('comes from the snapshot and each start, which replaces it', () => {
    const v = fromSnapshot({ nodes: [
      { nodeId: 'gmktec', hostname: 'gmktec', online: true, agentNamespaces: 'userns_restricted', agentNamespacesFix: FIX },
      { nodeId: 'mac', hostname: 'mac', online: true },
    ] });
    const of = (id: string) => machines(v).find((m) => m.id === id)?.agentNamespaces;
    expect(of('gmktec')).toEqual({ code: 'userns_restricted', fix: FIX });
    expect(of('mac')).toBeUndefined();
    const start = (code: string, fix: string) => ({ producerId: 'gmktec', seq: 1, atMs: 900, body: 'nodeOnline' as const,
      nodeOnline: { nodeId: 'gmktec', hostname: 'gmktec', agentNamespaces: code, agentNamespacesFix: fix } });
    applyEvent(v, 1, start('on', ''));
    expect(of('gmktec')).toEqual({ code: 'on' });
    applyEvent(v, 2, start('profile_moved', `${FIX}; rm -rf ~`));
    expect(of('gmktec')).toEqual({ code: 'profile_moved' });
    applyEvent(v, 3, start('', ''));
    expect(of('gmktec')).toBeUndefined();
  });

  it('says why, and the command to copy as text or where to look', () => {
    for (const m of [machine(), machine({ agentNamespaces: { code: 'on' } })]) {
      act(() => root.render(<AgentNamespacesNotice m={m} />));
      expect(host.textContent).toBe('');
    }
    act(() => root.render(<AgentNamespacesNotice m={machine({ agentNamespaces: { code: 'userns_restricted', fix: FIX } })} />));
    expect(host.querySelector('[data-agent-namespaces=userns_restricted]')).not.toBeNull();
    expect(plain(host.textContent)).toContain(plain(t('agent-namespaces-title', { name: 'gmktec' })));
    expect(host.textContent).toContain(t('agent-namespaces-userns-restricted'));
    expect(host.querySelector('code')?.textContent).toBe(FIX);
    expect(host.textContent).toContain(t('agent-namespaces-restart'));
    act(() => root.render(<AgentNamespacesNotice m={machine({ agentNamespaces: { code: 'profile_moved' } })} />));
    expect(host.textContent).toContain(t('agent-namespaces-profile-moved'));
    expect(host.querySelector('code')).toBeNull();
    expect(host.textContent).toContain(t('agent-namespaces-doctor'));
    act(() => root.render(<AgentNamespacesNotice m={machine({ agentNamespaces: { code: 'a_newer_reason' } })} />));
    expect(host.textContent).toContain(t('agent-namespaces-other'));
  });

  it('has its words in Turkish too', () => {
    setLanguage('tr');
    for (const key of ['agent-namespaces-title', 'agent-namespaces-profile-moved', 'agent-namespaces-userns-restricted', 'agent-namespaces-userns-disabled',
      'agent-namespaces-max-user-namespaces', 'agent-namespaces-mount-refused', 'agent-namespaces-unavailable', 'agent-namespaces-other',
      'agent-namespaces-copy-label', 'agent-namespaces-restart', 'agent-namespaces-doctor']) {
      const tr = t(key, { name: 'x' });
      setLanguage('en');
      expect(tr, key).not.toBe(t(key, { name: 'x' }));
      setLanguage('tr');
    }
  });
});
