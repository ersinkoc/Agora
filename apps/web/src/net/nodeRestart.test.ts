// ADR-0019 Amendment D (t-6297 D5): the window signs the same bytes as the node, offers a restart only where the machine takes one, and
// says each refusal in words.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { toHex } from './approval';
import type { AgentTileModel } from '../model';
import { HOLDER_CONFINED_CAPABILITY, HOLDER_CONFINED_TERMINALS_CAPABILITY, KEEPER_OLDER_CAPABILITY, NODE_RESTART_CAPABILITY, RESTART_DECISION_MS, agentsStopping, keeperOlder, nodeRestartMessage, restartAgentsLines, restartErrorKey, restartable, signRestart, updateAgentsLines } from './nodeRestart';
import { applyEvent, emptyView, machines } from './view';

interface Case { name: string; node_id: string; expires_at_ms: number; nonce: string; signed_hex: string }
const vectors = JSON.parse(readFileSync('../../schema/fixtures/signing/node-restart-v1.json', 'utf8')) as { cases: Case[] };

describe('a machine\'s restart from the window', () => {
  it('signs the same bytes as the node (node-restart-v1 vectors)', () => {
    expect(vectors.cases.length).toBeGreaterThan(2);
    for (const c of vectors.cases) expect(toHex(nodeRestartMessage(c.node_id, c.expires_at_ms, c.nonce)), c.name).toBe(c.signed_hex);
  });

  it('signs a decision for that machine that its key verifies, valid for a short while', async () => {
    const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
    const device = { id: 'browser', keys, publicKeyHex: '' };
    const r = await signRestart(device, 'laptop', 1_000);
    expect(r.expiresAtMs).toBe(1_000 + RESTART_DECISION_MS);
    expect(RESTART_DECISION_MS).toBeLessThanOrEqual(5 * 60_000);
    expect(r.nonce).toMatch(/^[0-9a-f]{32}$/);
    expect(r.signerDeviceId).toBe('browser');
    const message = nodeRestartMessage('laptop', r.expiresAtMs as number, r.nonce as string);
    expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, keys.publicKey, r.signature as BufferSource, message as BufferSource)).toBe(true);
    const other = nodeRestartMessage('desktop', r.expiresAtMs as number, r.nonce as string);
    expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, keys.publicKey, r.signature as BufferSource, other as BufferSource)).toBe(false);
    expect((await signRestart(device, 'laptop', 1_000)).nonce).not.toBe(r.nonce);
  });

  it('is offered only on an online machine that takes it', () => {
    const m = { id: 'n', name: 'n', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0 };
    expect(restartable({ ...m, capabilities: [NODE_RESTART_CAPABILITY] })).toBe(true);
    expect(restartable({ ...m, capabilities: ['node.update.v1'] })).toBe(false);
    expect(restartable(m)).toBe(false);
    expect(restartable({ ...m, online: false, capabilities: [NODE_RESTART_CAPABILITY] })).toBe(false);
  });

  it('keeps the machine\'s word past the first sixteen, and the generation of its link', () => {
    const v = emptyView();
    applyEvent(v, 1, { producerId: 'hub', seq: 1, body: 'nodeLink', nodeLink: { nodeId: 'n1', up: true, generation: 3, reason: 1 } } as never);
    const many = Array.from({ length: 20 }, (_, i) => `a.word${String(i).padStart(2, '0')}.v1`);
    applyEvent(v, 2, { producerId: 'hub', seq: 2, body: 'nodeCapabilitiesChanged', nodeCapabilitiesChanged: { nodeId: 'n1', generation: 3, capabilities: { names: [...many, NODE_RESTART_CAPABILITY] } } } as never);
    const m = machines(v).find((x) => x.id === 'n1');
    expect(m?.capabilities).toContain(NODE_RESTART_CAPABILITY);
    expect(m?.linkGen).toBe(3);
  });

  it('keeps the word that a machine keeps its confined agents past the first forty-eight (t-6584 step 8)', () => {
    const v = emptyView();
    applyEvent(v, 1, { producerId: 'hub', seq: 1, body: 'nodeLink', nodeLink: { nodeId: 'n1', up: true, generation: 3, reason: 1 } } as never);
    const many = Array.from({ length: 50 }, (_, i) => `a.word${String(i).padStart(2, '0')}.v1`);
    applyEvent(v, 2, { producerId: 'hub', seq: 2, body: 'nodeCapabilitiesChanged', nodeCapabilitiesChanged: { nodeId: 'n1', generation: 3, capabilities: { names: [...many, HOLDER_CONFINED_CAPABILITY] } } } as never);
    expect(machines(v).find((x) => x.id === 'n1')?.capabilities).toContain(HOLDER_CONFINED_CAPABILITY);
  });

  it('keeps the terminals word past the first forty-eight too (ADR-0160 Amendment B)', () => {
    const v = emptyView();
    applyEvent(v, 1, { producerId: 'hub', seq: 1, body: 'nodeLink', nodeLink: { nodeId: 'n1', up: true, generation: 3, reason: 1 } } as never);
    const many = Array.from({ length: 50 }, (_, i) => `a.word${String(i).padStart(2, '0')}.v1`);
    applyEvent(v, 2, { producerId: 'hub', seq: 2, body: 'nodeCapabilitiesChanged', nodeCapabilitiesChanged: { nodeId: 'n1', generation: 3, capabilities: { names: [...many, HOLDER_CONFINED_TERMINALS_CAPABILITY] } } } as never);
    expect(machines(v).find((x) => x.id === 'n1')?.capabilities).toContain(HOLDER_CONFINED_TERMINALS_CAPABILITY);
  });

  it('says that agents run in an older keeper only while an online machine says so (t-15499)', () => {
    const v = emptyView();
    applyEvent(v, 1, { producerId: 'hub', seq: 1, body: 'nodeLink', nodeLink: { nodeId: 'n1', up: true, generation: 3, reason: 1 } } as never);
    const older = () => keeperOlder(machines(v).find((x) => x.id === 'n1')!);
    const says = (seq: number, names: string[]) =>
      applyEvent(v, seq, { producerId: 'hub', seq, body: 'nodeCapabilitiesChanged', nodeCapabilitiesChanged: { nodeId: 'n1', generation: 3, capabilities: { names } } } as never);
    expect(older()).toBe(false);
    const many = Array.from({ length: 50 }, (_, i) => `a.word${String(i).padStart(2, '0')}.v1`);
    says(2, [...many, KEEPER_OLDER_CAPABILITY]);
    expect(older()).toBe(true);
    says(3, many);
    expect(older()).toBe(false);
    expect(keeperOlder({ online: false, capabilities: [KEEPER_OLDER_CAPABILITY] })).toBe(false);
  });

  it('says each refusal and what happens to the agents in words', () => {
    expect(restartErrorKey('node.restart_too_soon')).toBe('machine-restart-err-too-soon');
    expect(restartErrorKey('node.policy_denied')).toBe('machine-restart-err-policy');
    expect(restartErrorKey('update.busy')).toBe('machine-restart-err-busy');
    expect(restartErrorKey('update.supervisor_too_old')).toBe('machine-restart-err-supervisor');
    expect(restartErrorKey('update.signature')).toBe('machine-restart-err-signature');
    expect(restartErrorKey('auth.forbidden')).toBe('machine-restart-err-limited');
    expect(restartErrorKey('protocol.capability_missing')).toBe('machine-restart-err-capability');
    expect(restartErrorKey('node.timeout')).toBe('machine-restart-err-offline');
    expect(restartErrorKey('something.else')).toBe('machine-restart-err-other');
  });
});

// F2662 (t-6589, ADR-0160 Amendment A): a confined agent is the node's own and ends with it, unless the machine's holder keeps it.
describe('what a restart or an update does to a machine\'s agents', () => {
  const agent = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel =>
    ({ id, name: `claude · ${id}`, accent: '', machine: 'Laptop', machineId: 'laptop', workspace: 'w', state: 'working', ...over }) as AgentTileModel;
  const agents = [
    agent('a1', { confinement: 'worktree' }),
    agent('a2', { confinement: 'worktree-offline' }),
    agent('a3', { confinement: 'off' }),
    agent('a4'),
    agent('a5', { confinement: 'worktree', closed: true }),
    agent('a6', { confinement: 'worktree', machineId: 'other' }),
  ];
  const m = (over: Partial<{ os: string; agentsRunning: number; capabilities: string[] }> = {}) =>
    ({ id: 'laptop', os: 'linux', agentsRunning: 4, ...over });

  it('counts the running confined agents of that machine only, never more than run there', () => {
    expect(agentsStopping(m(), agents)).toBe(2);
    expect(agentsStopping(m({ agentsRunning: 1 }), agents)).toBe(1);
    expect(agentsStopping(m(), [])).toBe(0);
    expect(agentsStopping(m({ capabilities: [HOLDER_CONFINED_CAPABILITY] }), agents)).toBe(0);
  });

  // ADR-0160 Amendment B: the terminals word keeps the confined agents that have a terminal; the adapters (no terminal) and the ones whose
  // kind the window does not know still stop; the wider word wins if a list holds both.
  it('counts only the confined adapters as stopping on a machine that keeps its confined terminals', () => {
    const mixed = [
      agent('t1', { confinement: 'worktree', terminal: true }),
      agent('t2', { confinement: 'worktree-offline', terminal: true }),
      agent('c1', { confinement: 'worktree', terminal: false }),
      agent('u1', { confinement: 'worktree' }),
      agent('o1', { confinement: 'off', terminal: false }),
      agent('x1', { confinement: 'worktree', terminal: true, closed: true }),
    ];
    const caps = [HOLDER_CONFINED_TERMINALS_CAPABILITY];
    expect(agentsStopping(m({ os: 'macos', agentsRunning: 5 }), mixed)).toBe(4);
    expect(agentsStopping(m({ os: 'macos', agentsRunning: 5, capabilities: caps }), mixed)).toBe(2);
    expect(agentsStopping(m({ os: 'macos', agentsRunning: 1, capabilities: caps }), mixed)).toBe(1);
    expect(agentsStopping(m({ os: 'macos', capabilities: [...caps, HOLDER_CONFINED_CAPABILITY] }), mixed)).toBe(0);
    expect(restartAgentsLines(m({ os: 'macos', agentsRunning: 5, capabilities: caps }), mixed))
      .toEqual([['machine-restart-agents-confined-stop', 2], ['machine-restart-agents-others-kept', 3]]);
    expect(updateAgentsLines(m({ os: 'macos', agentsRunning: 5, capabilities: caps }), mixed))
      .toEqual([['machine-update-agents-confined-stop', 2], ['machine-update-agents-others-keep', 3]]);
    // Only terminals confined: nothing stops.
    expect(restartAgentsLines(m({ os: 'macos', agentsRunning: 2, capabilities: caps }), mixed.slice(0, 2))).toEqual([['machine-restart-agents-kept', 2]]);
  });

  it('does not count a confined agent the window cannot match to the machine (a renamed one, another id)', () => {
    // machineKey is the agent's machine id first, then its workspace's node, then the machine's name as the agent last saw it.
    const renamed = agent('r1', { confinement: 'worktree', machineId: undefined, machine: 'Old laptop name' });
    const byNode = agent('r2', { confinement: 'worktree', machineId: undefined, workspaceRef: { node: 'laptop', id: 'w' } });
    const otherNode = agent('r3', { confinement: 'worktree', machineId: undefined, workspaceRef: { node: 'laptop-2', id: 'w' } });
    expect(agentsStopping(m(), [renamed, otherNode])).toBe(0);
    expect(agentsStopping(m(), [renamed, byNode, otherNode])).toBe(1);
    expect(restartAgentsLines(m(), [renamed, otherNode])).toEqual([['machine-restart-agents-kept', 4]]);
  });

  it('says on Linux and macOS which stop and which keep running; on Windows that all stop', () => {
    expect(restartAgentsLines(m(), agents)).toEqual([['machine-restart-agents-confined-stop', 2], ['machine-restart-agents-others-kept', 2]]);
    expect(restartAgentsLines(m({ os: 'macos', agentsRunning: 2 }), agents)).toEqual([['machine-restart-agents-confined-stop', 2]]);
    expect(restartAgentsLines(m({ os: 'macos' }), [])).toEqual([['machine-restart-agents-kept', 4]]);
    expect(restartAgentsLines(m({ agentsRunning: 0 }), [])).toEqual([['machine-restart-agents-kept', 0]]);
    expect(restartAgentsLines(m({ capabilities: [HOLDER_CONFINED_CAPABILITY] }), agents)).toEqual([['machine-restart-agents-kept', 4]]);
    expect(restartAgentsLines(m({ os: 'windows' }), agents)).toEqual([['machine-restart-agents-windows', 4]]);
  });

  it('says the same for an update, on every system', () => {
    expect(updateAgentsLines(m(), agents)).toEqual([['machine-update-agents-confined-stop', 2], ['machine-update-agents-others-keep', 2]]);
    expect(updateAgentsLines(m({ agentsRunning: 2 }), agents)).toEqual([['machine-update-agents-confined-stop', 2]]);
    expect(updateAgentsLines(m(), [])).toEqual([['machine-update-agents-keep', 4]]);
    expect(updateAgentsLines(m({ capabilities: [HOLDER_CONFINED_CAPABILITY] }), agents)).toEqual([['machine-update-agents-keep', 4]]);
    expect(updateAgentsLines(m({ os: 'windows' }), agents)).toEqual([['machine-update-agents-confined-stop', 2], ['machine-update-agents-others-keep', 2]]);
  });

  // ADR-0202 decision 3.
  it('counts each agent by what its machine says of it, and one it says nothing of as before', () => {
    const said = [agent('k1', { kept: true, confinement: 'worktree' }), agent('k2', { kept: false, confinement: 'off' }), agent('k3', { confinement: 'worktree' }), agent('k4'),
      agent('k5', { kept: false, closed: true }), agent('k6', { kept: false, machineId: 'other' })];
    expect(agentsStopping(m(), said)).toBe(2);
    expect(agentsStopping(m({ capabilities: [HOLDER_CONFINED_CAPABILITY] }), said)).toBe(1);
    expect(restartAgentsLines(m(), said)).toEqual([['machine-agents-stop', 2], ['machine-restart-agents-others-kept', 2]]);
    expect(updateAgentsLines(m(), said)).toEqual([['machine-agents-stop', 2], ['machine-update-agents-others-keep', 2]]);
    expect(restartAgentsLines(m({ os: 'windows' }), said.slice(0, 1))).toEqual([['machine-restart-agents-kept', 4]]);
    expect(restartAgentsLines(m({ os: 'windows' }), said.slice(1, 2))).toEqual([['machine-agents-stop', 1], ['machine-restart-agents-others-kept', 3]]);
  });
});
