// t-606: the window builds exactly the bytes the node checks (the shared vectors), signs a word a device's key verifies, and folds the
// pending sign-ins as the hub keeps them.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { toHex } from './approval';
import { canSignIn, opensSignInCard, methodBytes, outcomeOf, pendingOf, signInErrorKey, signInMessage, signSignIn, type SignInMethodV } from './signIn';
import { applyEvent, emptyView, fromSnapshot } from './view';
import { startRefusalKey } from './startRefusal';
import { t, setLanguage } from '../i18n';

type Vector = {
  name: string; node_id: string; agent_id: string; nonce: string; expires_at_ms: number;
  method: { id: string; name: string; description: string; kind: number; args: string[]; env_names: string[] };
  method_bytes_hex: string; method_hash: string; signed_hex: string;
};
const doc = JSON.parse(readFileSync('../../schema/fixtures/signing/agent-sign-in-v1.json', 'utf8')) as { cases: Vector[] };
const unhex = (s: string) => new Uint8Array(s.match(/../g)!.map((b) => parseInt(b, 16)));
const methodOf = (m: Vector['method']): SignInMethodV => ({ id: m.id, name: m.name, description: m.description, kind: m.kind, args: m.args, envNames: m.env_names });

describe('signing an agent in', () => {
  it('builds the vectors byte for byte', () => {
    expect(doc.cases.length).toBeGreaterThanOrEqual(3);
    for (const c of doc.cases) {
      expect(toHex(methodBytes(methodOf(c.method))), c.name).toBe(c.method_bytes_hex);
      expect(toHex(signInMessage(c.node_id, c.agent_id, c.method.id, unhex(c.method_hash), c.nonce, c.expires_at_ms)), c.name).toBe(c.signed_hex);
    }
  });

  it('signs the hash of the method as announced, which the device key verifies', async () => {
    const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']);
    const p = pendingOf('laptop', { agentId: 'agent-7', kind: 'k', projectId: 'p', methods: [{ id: 'oauth', name: 'Browser', kind: 1 }], expiresAtMs: 5 })!;
    const s = await signSignIn({ id: 'dev', keys, publicKeyHex: '' }, p, p.methods[0]!);
    const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', methodBytes(p.methods[0]!) as BufferSource));
    expect(toHex(s.methodHash)).toBe(toHex(hash));
    expect(s.authorization.expiresAtMs - Date.now()).toBeLessThanOrEqual(120_000);
    const message = signInMessage('laptop', 'agent-7', 'oauth', hash, s.authorization.nonce, s.authorization.expiresAtMs);
    expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, keys.publicKey, s.authorization.signature as BufferSource, message as BufferSource)).toBe(true);
  });

  it('keeps an announcement only with a usable id and methods, and a method over its bound whole or not at all', () => {
    expect(pendingOf('n', { agentId: 'n2/agent-1', methods: [{ id: 'a', name: 'A' }] })).toBeUndefined();
    expect(pendingOf('n', { agentId: 'agent-1', methods: [] })).toBeUndefined();
    const p = pendingOf('n', { agentId: 'agent-1', methods: [{ id: 'a', name: 'A', description: 'x'.repeat(201) }, { id: 'b', name: 'B' }, { id: '', name: 'C' }] })!;
    expect(p.methods.map((m) => m.id)).toEqual(['b']);
  });

  it('follows the machine: announced, ended with its outcome, gone with its next start, and owner snapshots carry them', () => {
    const v = emptyView();
    const at = { producerId: 'laptop', atMs: 1 };
    applyEvent(v, 1, { ...at, body: 'agentSignInRequired', agentSignInRequired: { agentId: 'agent-3', kind: 'k', methods: [{ id: 'a', name: 'A', kind: 1 }] } } as never);
    applyEvent(v, 2, { ...at, body: 'agentSignInRequired', agentSignInRequired: { agentId: 'agent-4', kind: 'k', methods: [{ id: 'a', name: 'A', kind: 1 }] } } as never);
    expect([...v.signIns!.keys()]).toEqual(['laptop/agent-3', 'laptop/agent-4']);
    applyEvent(v, 3, { ...at, body: 'agentSignInEnded', agentSignInEnded: { agentId: 'agent-3', outcome: 2 } } as never);
    expect([...v.signIns!.keys()]).toEqual(['laptop/agent-4']);
    expect(v.signInsEnded).toEqual([{ key: 'laptop/agent-3', outcome: 'failed' }]);
    applyEvent(v, 4, { ...at, body: 'nodeOnline', nodeOnline: { nodeId: 'laptop' } } as never);
    expect(v.signIns!.size).toBe(0);
    const s = fromSnapshot({ pos: 9, signIns: [{ nodeId: 'laptop', required: { agentId: 'agent-5', methods: [{ id: 'a', name: 'A', kind: 1 }] } }] });
    expect([...s.signIns!.keys()]).toEqual(['laptop/agent-5']);
  });

  it('reads outcomes, refusals and the capability', () => {
    expect([1, 2, 3, 4, 0].map(outcomeOf)).toEqual(['started', 'failed', 'expired', 'still-required', 'unknown']);
    expect(signInErrorKey('agent.sign_in.approval_mismatch')).toBe('sign-in-err-mismatch');
    expect(signInErrorKey('weird')).toBe('sign-in-err-other');
    expect(canSignIn({ online: true, capabilities: ['agent.sign_in.v1'] })).toBe(true);
    expect(canSignIn({ online: false, capabilities: ['agent.sign_in.v1'] })).toBe(false);
    expect(canSignIn({ online: true, capabilities: [] })).toBe(false);
  });

  // t-621 F4: a start the machine keeps for its sign-in closes the start window for the card; one it cannot sign in says so itself.
  it('sends a start that needs signing in to the card only where the machine signs agents in', () => {
    const able = { online: true, capabilities: ['agent.sign_in.v1'] };
    expect(opensSignInCard('agent.sign_in_required', able, true)).toBe(true);
    expect(opensSignInCard('agent.sign_in_required', { online: true, capabilities: [] }, true)).toBe(false);
    expect(opensSignInCard('agent.sign_in_required', undefined, true)).toBe(false);
    expect(opensSignInCard('agent.kind_unknown', able, true)).toBe(false);
    // A member's window shows no card (only the owner's does): its start window keeps the refusal, never closes onto nothing.
    expect(opensSignInCard('agent.sign_in_required', able, false)).toBe(false);
    setLanguage('en');
    expect(t(startRefusalKey('agent.sign_in_required'))).toBe("This agent needs signing in on that machine before it can start. Its owner can sign it in from their window, or sign in there with the agent's own login; then start it again.");
  });
});
