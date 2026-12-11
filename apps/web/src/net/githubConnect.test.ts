import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { toHex } from './approval';
import { connectMachines, GH_READ_CAPABILITY, projectGitHubConnectMessage, quietRefusal, signGitHubConnect } from './githubConnect';
import type { MachineModel } from './view';

// ADR-0172 (t-6009): the window signs the same bytes as the node checks (vectors shared with crates/agora-protocol and the node).
interface Case { name: string; node_id: string; project_id: string; repository: string; nonce: string; expires_at_ms: number; signed_hex: string }
const vectors = JSON.parse(readFileSync('../../schema/fixtures/signing/project-github-connect-v1.json', 'utf8')) as { cases: Case[] };

const m = (id: string, over: Partial<MachineModel> = {}): MachineModel => ({
  id, name: id, os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0, capabilities: [GH_READ_CAPABILITY], ...over,
});

describe("connecting a project's GitHub through a machine's gh login (ADR-0172)", () => {
  it('signs the same bytes as the node (project-github-connect-v1 vectors)', () => {
    expect(vectors.cases.length).toBeGreaterThan(0);
    for (const c of vectors.cases) {
      expect(toHex(projectGitHubConnectMessage(c.node_id, c.project_id, c.repository, c.nonce, c.expires_at_ms)), c.name).toBe(c.signed_hex);
    }
  });

  it('signs a fresh nonce and a two-minute expiry with the device, verifiable over exactly those bytes', async () => {
    const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']);
    const before = Date.now();
    const a = await signGitHubConnect({ id: 'web-me', keys, publicKeyHex: '' }, 'laptop', 'id:p', 'o/r');
    const b = await signGitHubConnect({ id: 'web-me', keys, publicKeyHex: '' }, 'laptop', 'id:p', 'o/r');
    expect(a.deviceId).toBe('web-me');
    expect(a.nonce).toMatch(/^[0-9a-f]{32}$/);
    expect(a.nonce).not.toBe(b.nonce);
    expect(a.expiresAtMs).toBeGreaterThanOrEqual(before + 120_000);
    expect(a.expiresAtMs).toBeLessThanOrEqual(Date.now() + 120_000);
    const signed = projectGitHubConnectMessage('laptop', 'id:p', 'o/r', a.nonce, a.expiresAtMs);
    expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, keys.publicKey, a.signature as BufferSource, signed as BufferSource)).toBe(true);
    const other = projectGitHubConnectMessage('laptop', 'id:p', 'o/other', a.nonce, a.expiresAtMs);
    expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, keys.publicKey, a.signature as BufferSource, other as BufferSource)).toBe(false);
  });

  it("asks only the project's online machines that offer it, once each, by name", () => {
    const machines = [m('b'), m('a'), m('off', { online: false }), m('old', { capabilities: [] }), m('elsewhere')];
    expect(connectMachines(['b', 'a', 'a', 'off', 'old'], machines).map((x) => x.id)).toEqual(['a', 'b']);
    expect(connectMachines([], machines)).toEqual([]);
  });

  it('leaves out only a machine whose folder has no origin at all', () => {
    expect(quietRefusal({ node: 'a', state: 'refused', code: 'github.remote_not_github', params: { reason: 'none', host: '' } })).toBe(true);
    expect(quietRefusal({ node: 'a', state: 'refused', code: 'github.remote_not_github', params: { reason: 'host', host: 'gitlab.com' } })).toBe(false);
    expect(quietRefusal({ node: 'a', state: 'refused', code: 'github.gh_logged_out', params: {} })).toBe(false);
    expect(quietRefusal({ node: 'a', state: 'ready', repository: 'o/r', private: false })).toBe(false);
  });
});
