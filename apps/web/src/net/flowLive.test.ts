// t-6005 S5b: what a live window knows of a board's flow (`flowOf`: its changes since the window opened, else the cards' runs), and the
// owner's FlowEnable and FlowStop to the board's writer.
import { readFileSync } from 'node:fs';
import { describe, expect, it, vi } from 'vitest';
import { agora } from '../gen/agora.js';
import { toHex, type Device } from './approval';
import { flowEnableMessage, signSpecialistFlowEnable, signFlowEnable, type FlowEnableRequestFields } from './flowEnable';
import { flowOf, flowRefusal, flowsOf, liveFlowSource, type LiveFlowInputs } from './flowLive';
import { applyFlowChanged, applyFlowUse, type FlowChangedV } from './flowRun';
import { applyEvent, fromSnapshot } from './view';
import { teamKey } from './team';
import { flowKey, flowOfRun, type ProjectFlow } from '../flows/flowSource';
import { LEAD_DEV_REVIEW_TOML } from '../flows/flowTemplate';
import { pausedAt, type TaskFlowRun } from '../flows/flow';

const P = 'p1';
const SHA = new Uint8Array(32).fill(0xab);
const SHA2 = new Uint8Array(32).fill(0xcd);
const HEX = 'ab'.repeat(32);
const TEXT = new TextEncoder().encode(LEAD_DEV_REVIEW_TOML);
const S = agora.v1.FlowState;

const statement = (over: Partial<agora.v1.FlowStatement.$Properties> = {}): agora.v1.FlowStatement.$Properties => ({
  projectId: P, name: 'lead-dev-review', flow: TEXT, bindings: [{ slot: 'developer', role: agora.v1.TeamRole.TEAM_ROLE_DEVELOPER }],
  budget: { tasks: 4, stepsPerTask: 0, checksPerHour: 6 }, includeSkipPermissions: false, teamVersion: 3, issuedAtMs: 1000,
  expiresAtMs: 9000, nonce: '00'.repeat(16), signerDeviceId: 'web-me', ...over,
});
const changed = (state: agora.v1.FlowState, version: number, over: Partial<agora.v1.FlowChanged.$Properties> = {}): agora.v1.FlowChanged.$Properties =>
  ({ projectId: P, name: 'lead-dev-review', flowSha256: SHA, state, teamVersion: version, ...over });
const run = (state: TaskFlowRun['state'], sha = HEX): { flowRun: TaskFlowRun } => ({ flowRun: { name: 'lead-dev-review', sha, stepId: 'build', loopCount: 0, state } });

describe('flowOf (t-6005 S5b)', () => {
  it('reads an enable with its statement in full: limits (a zero as its default), parts, steps, end, and who set it up', () => {
    const flows = new Map<string, FlowChangedV>();
    expect(applyFlowChanged(flows, 'hub', changed(S.FLOW_STATE_ENABLED, 3, { statement: statement() }), 500)).toBe(true);
    const f = flowOf(P, flows, [], { id: 'web-me', name: 'Chrome' });
    expect(f).toMatchObject({ key: P, sha: HEX, state: 'enabled', limits: { tasks: 4, stepsPerTask: 50, checksPerHour: 6 }, expiresAtMs: 9000,
      bindings: [{ slot: 'developer', role: 'developer' }], setBy: { you: true, device: 'Chrome' } });
    expect(f?.known).toBeUndefined();
    expect(f?.flow?.name).toBe('lead-dev-review');
    // F518992: the signed text itself, which Change… starts from.
    expect(f?.text).toEqual(TEXT);
    // Another device set it up: the window does not know its name, so it says nothing of who.
    expect(flowOf(P, flows, [], { id: 'web-other', name: 'Safari' })?.setBy).toBeUndefined();
  });

  it('keeps the statement through a stop of the same flow, and keeps out a late or another version\'s change', () => {
    const flows = new Map<string, FlowChangedV>();
    applyFlowChanged(flows, 'hub', changed(S.FLOW_STATE_ENABLED, 3, { statement: statement() }), 500);
    expect(applyFlowChanged(flows, 'hub', changed(S.FLOW_STATE_STOPPED, 3), 700)).toBe(true);
    expect(flowOf(P, flows, [])).toMatchObject({ state: 'stopped', changedAtMs: 700, limits: { tasks: 4 } });
    expect(applyFlowChanged(flows, 'hub', changed(S.FLOW_STATE_ENABLED, 2), 800)).toBe(false);
    expect(applyFlowChanged(flows, 'hub', changed(S.FLOW_STATE_REPLACED, 4, { flowSha256: SHA2 }), 800)).toBe(false);
    expect(applyFlowChanged(flows, 'hub', changed(S.FLOW_STATE_ENABLED, 3, { flowSha256: new Uint8Array(31) }), 800)).toBe(false);
  });

  it('a change without its statement says only its state', () => {
    const flows = new Map<string, FlowChangedV>();
    applyFlowChanged(flows, 'alpha', changed(S.FLOW_STATE_BUDGET_SPENT, 5), 500);
    expect(flowOf(teamKey(P, 'alpha'), flows, [])).toMatchObject({ state: 'budget_spent', known: 'state', bindings: [] });
    expect(flowOf(P, flows, [])).toBeUndefined();
  });

  it('without a change, a running or waiting card says a flow runs, and nothing more; paused or ended runs say nothing', () => {
    expect(flowOf(P, undefined, [{}, run('paused'), run('waiting')])).toMatchObject({ key: P, name: 'lead-dev-review', sha: HEX, state: 'enabled', known: 'runs', bindings: [] });
    expect(flowOf(P, undefined, [run('paused'), run('ended')])).toBeUndefined();
    expect(flowOf(P, undefined, [])).toBeUndefined();
  });

  it('a change outranks the cards\' runs', () => {
    const flows = new Map<string, FlowChangedV>();
    applyFlowChanged(flows, 'hub', changed(S.FLOW_STATE_STOPPED, 3), 500);
    expect(flowOf(P, flows, [run('running')])).toMatchObject({ state: 'stopped', known: 'state' });
  });

  it('the view keeps a machine board\'s change under its flow key, and the hub\'s under the project', () => {
    const view = fromSnapshot({});
    applyEvent(view, 1, { producerId: 'alpha', atMs: 40, body: 'flowChanged' as const, flowChanged: changed(S.FLOW_STATE_ENABLED, 2, { statement: statement() }) });
    applyEvent(view, 2, { producerId: 'hub', atMs: 41, body: 'flowChanged' as const, flowChanged: changed(S.FLOW_STATE_EXPIRED, 7) });
    expect(view.flows?.get(teamKey(P, 'alpha'))).toMatchObject({ writer: 'alpha', state: 'enabled', atMs: 40 });
    expect(view.flows?.get(P)).toMatchObject({ writer: '', state: 'expired' });
  });
});

async function device(): Promise<Device> {
  const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']) as CryptoKeyPair;
  return { id: 'web-me', keys, publicKeyHex: '' };
}

function inputs(over: Partial<LiveFlowInputs<{ id: string; name: string; machine: string }>> = {}): LiveFlowInputs<{ id: string; name: string; machine: string }> {
  return {
    boards: [{ projectId: P, writer: { id: 'alpha' }, folders: [{ nodeId: 'alpha' }], tasks: [] }, { projectId: 'p2', folders: [{ nodeId: 'alpha' }, { nodeId: 'beta' }], tasks: [] }],
    hubCapabilities: [], agents: [], owner: true, version: 0,
    machines: [{ id: 'alpha', name: 'Laptop', online: true, os: 'macos', capabilities: ['flow.v1', 'flow.give.v1'] }, { id: 'beta', name: 'Server', online: true, capabilities: [] }],
    teams: new Map([[teamKey(P, 'alpha'), { projectId: P, writer: 'alpha', version: '3', members: [] }]]),
    ...over,
  };
}

describe('the live flow source (t-6005 S5b)', () => {
  const alpha = teamKey(P, 'alpha');

  it('marks a team agent that acts without asking, from its launch option or its current mode (t-6990)', () => {
    const run = new Uint8Array(16).fill(7);
    const hex = '07'.repeat(16);
    const member = (agent: string, role: 'developer' | 'reviewer') => ({ identity: { node: 'alpha', agent, firstRun: hex }, role, boundRun: hex });
    const tile = (local: string, over: object) => ({ id: `alpha/${local}`, name: local, machine: 'Laptop', runId: run, firstRunId: hex, ...over });
    const src = liveFlowSource(inputs({
      teams: new Map([[alpha, { projectId: P, writer: 'alpha', version: '3', members: [member('dev', 'developer'), member('rev', 'reviewer')] }]]),
      agents: [tile('dev', { skipsPermissions: true }), tile('rev', {})],
    }));
    const team = src.team!(alpha);
    expect(team.agents.find((a) => a.agent === 'dev')?.actsFreely).toBe(true);
    expect(team.agents.find((a) => a.agent === 'rev')?.actsFreely).toBeUndefined();
    expect(team.roles.find((r) => r.role === 'developer')?.agent?.actsFreely).toBe(true);
    expect(team.roles.find((r) => r.role === 'reviewer')?.agent?.actsFreely).toBeUndefined();
  });

  it('says the plan limit a part waits for, from the live team and the readings (t-15884)', () => {
    const now = 1_800_000_000_000;
    const hex = '07'.repeat(16), other = '08'.repeat(16);
    const member = (agent: string, role: 'developer' | 'reviewer', run: string) => ({ identity: { node: 'alpha', agent, firstRun: hex }, role, boundRun: run });
    const tile = (local: string, kind: string) => ({ id: `alpha/${local}`, name: local, machine: 'Laptop', machineId: 'alpha', kind, runId: new Uint8Array(16).fill(7), firstRunId: hex });
    const quota = [{ machineId: 'alpha', tool: 'codex', window: 'five_hour', usedPercent: 97, resetsAtMs: now + 60_000, observedAtMs: now }];
    const source = (quotas: typeof quota | undefined, developerRun = hex) => liveFlowSource(inputs({ quota: quotas,
      teams: new Map([[alpha, { projectId: P, writer: 'alpha', version: '3', members: [member('dev', 'developer', developerRun), member('rev', 'reviewer', hex)] }]]),
      agents: [tile('dev', 'codex'), tile('rev', 'claude')] }));
    const flow = { key: alpha, bindings: [{ slot: 'developer', role: 'developer' }, { slot: 'one', agent: { node: 'alpha', agent: 'dev', name: 'dev' } }, { slot: 'reviewer', role: 'reviewer' }] } as unknown as ProjectFlow;
    const at = (slot: string, src = source(quota)) => src.planLimit?.(flow, slot, now);
    expect(at('developer')).toEqual({ window: 'five_hour', resetsAtMs: now + 60_000 });
    expect(at('one')).toEqual({ window: 'five_hour', resetsAtMs: now + 60_000 });
    expect(at('reviewer')).toBeUndefined();
    expect(at('gone')).toBeUndefined();
    // Nobody of the part runs: that is what it waits for, not a limit. A window without readings says nothing.
    expect(at('developer', source(quota, other))).toBeUndefined();
    expect(at('developer', source(undefined))).toBeUndefined();
  });

  it('names a machine that says it does not trust the device a flow was signed on, where a part of it runs (t-17060)', () => {
    const hex = '07'.repeat(16);
    const flows = new Map<string, FlowChangedV>();
    applyFlowChanged(flows, 'alpha', changed(S.FLOW_STATE_ENABLED, 3, { statement: statement() }), 500);
    const src = (trusted: ReadonlyMap<string, readonly string[]> | undefined, role: 'developer' | 'reviewer' = 'developer') => liveFlowSource(inputs({ changes: flows, trusted,
      device: { id: 'web-me', name: 'Chrome' },
      teams: new Map([[alpha, { projectId: P, writer: 'alpha', version: '3', members: [{ identity: { node: 'alpha', agent: 'dev', firstRun: hex }, role, boundRun: hex }] }]]),
      agents: [{ id: 'alpha/dev', name: 'dev', machine: 'Laptop', runId: new Uint8Array(16).fill(7), firstRunId: hex }] as never }));
    const names = (s: ReturnType<typeof src>) => s.untrusted!(s.flow(alpha)!);
    expect(names(src(new Map([['alpha', ['web-desk']]])))).toEqual(['Laptop']);
    expect(src(new Map([['alpha', ['web-desk']]])).machines(alpha)[0]).toMatchObject({ untrusted: true });
    expect(names(src(new Map([['alpha', ['web-desk', 'web-me']]])))).toEqual([]);
    expect(src(new Map([['alpha', ['web-me']]])).machines(alpha)[0]).not.toHaveProperty('untrusted');
    // A machine that said nothing about trust is not accused, and one with no part of the flow keeps nothing back.
    expect(names(src(undefined))).toEqual([]);
    expect(names(src(new Map([['beta', ['web-desk']]])))).toEqual([]);
    expect(names(src(new Map([['alpha', ['web-desk']]]), 'reviewer'))).toEqual([]);
  });

  it('uses the same board flow states as the terminal', () => {
    type Row = { alpha: string; beta: string; runs: TaskFlowRun['state'][]; state: string };
    const rows = JSON.parse(readFileSync(new URL('../../../../crates/agora-tui/tests/fixtures/flow-state.json', import.meta.url), 'utf8')) as Row[];
    const hex = '07'.repeat(16);
    const flows = new Map<string, FlowChangedV>();
    applyFlowChanged(flows, 'alpha', changed(S.FLOW_STATE_ENABLED, 3, { statement: statement() }), 500);
    const members = ['alpha', 'beta'].map(node => ({ identity: { node, agent: 'dev', firstRun: hex }, role: 'developer' as const, boundRun: hex }));
    for (const row of rows) {
      const machines = (['alpha', 'beta'] as const).map(id => ({ id, name: id, online: row[id] !== 'offline' }));
      const agents = machines.map(({ id }) => ({ id: id + '/dev', name: 'dev', machine: id, firstRunId: hex,
        runId: new Uint8Array(16).fill(row[id] === 'restarted' ? 8 : 7), closed: row[id] === 'closed' }));
      const trusted = new Map<string, string[]>();
      for (const { id } of machines) if (row[id] !== 'unknown') trusted.set(id, [row[id] === 'refuses' ? 'other' : 'web-me']);
      const source = liveFlowSource(inputs({ changes: flows, machines, agents: agents as never, trusted,
        teams: new Map([[alpha, { projectId: P, writer: 'alpha', version: '3', members }]]) }));
      const flow = source.flow(alpha)!;
      const state = pausedAt(row.runs.map(state => run(state)), flow) ? 'paused' : source.standsStill!(flow) ? 'still' : 'running';
      expect(state, JSON.stringify(row)).toBe(row.state);
    }
  });

  it('names the machines of one part only when every agent the part could go to is on one that refuses (t-17060)', () => {
    const hex = '07'.repeat(16);
    const flows = new Map<string, FlowChangedV>();
    applyFlowChanged(flows, 'alpha', changed(S.FLOW_STATE_ENABLED, 3, { statement: statement() }), 500);
    const member = (node: string) => ({ identity: { node, agent: 'dev', firstRun: hex }, role: 'developer' as const, boundRun: hex });
    const tile = (node: string, machine: string) => ({ id: `${node}/dev`, name: 'dev', machine, runId: new Uint8Array(16).fill(7), firstRunId: hex });
    const src = (trusted: ReadonlyMap<string, readonly string[]>) => liveFlowSource(inputs({ changes: flows, trusted, device: { id: 'web-me', name: 'Chrome' },
      teams: new Map([[alpha, { projectId: P, writer: 'alpha', version: '3', members: [member('alpha'), member('beta')] }]]),
      agents: [tile('alpha', 'Laptop'), tile('beta', 'Server')] as never }));
    const at = (trusted: ReadonlyMap<string, readonly string[]>, slot?: string) => { const s = src(trusted); return s.untrusted!(s.flow(alpha)!, slot); };
    const slot = src(new Map()).flow(alpha)!.bindings.find((b) => 'role' in b && b.role === 'developer')!.slot;
    const one = new Map([['alpha', ['web-desk']]]), both = new Map([['alpha', ['web-desk']], ['beta', ['web-desk']]]);
    // The other machine said nothing, or trusts it: an agent there may take the task.
    expect(at(one)).toEqual(['Laptop']);
    expect(at(one, slot)).toEqual([]);
    expect(at(both, slot)).toEqual(['Laptop', 'Server']);
    expect(at(both, 'no-such-part')).toEqual([]);
    // t-17129: it stands still only when no running agent of it is left to go on.
    const stands = (trusted: ReadonlyMap<string, readonly string[]>) => { const s = src(trusted); return s.standsStill!(s.flow(alpha)!); };
    expect([stands(new Map()), stands(one), stands(both)]).toEqual([false, false, true]);
  });

  it('names the machine of the agent that does a part only while it is not connected (t-17233)', () => {
    const hex = '07'.repeat(16);
    const flow = { key: alpha, bindings: [{ slot: 'developer', role: 'developer' }, { slot: 'one', agent: { node: 'alpha', agent: 'dev', name: 'dev' } }, { slot: 'reviewer', role: 'reviewer' }] } as unknown as ProjectFlow;
    const at = (online: boolean, slot: string, id = 'alpha/dev') => liveFlowSource(inputs({ machines: [{ id: 'alpha', name: 'Laptop', online }],
      teams: new Map([[alpha, { projectId: P, writer: 'alpha', version: '3', members: [{ identity: { node: 'alpha', agent: 'dev', firstRun: hex }, role: 'developer', boundRun: hex }] }]]) })).offlineHolder!(flow, slot, id);
    expect([at(false, 'developer'), at(false, 'one')]).toEqual(['Laptop', 'Laptop']);
    expect([at(true, 'developer'), at(false, 'reviewer'), at(false, 'gone'), at(false, 'developer', 'alpha/other'), at(false, 'one', 'alpha/other')]).toEqual([undefined, undefined, undefined, undefined, undefined]);
  });

  it('offers flows where the board\'s writer offers flow.v1, and says each machine\'s own choice', () => {
    const src = liveFlowSource(inputs());
    expect(src.offered(alpha)).toBe(true);
    expect(src.offered('p2')).toBe(false);
    expect(liveFlowSource(inputs({ hubCapabilities: ['flow.v1'] })).offered('p2')).toBe(true);
    expect(liveFlowSource(inputs({ machines: [{ id: 'alpha', name: 'Laptop', online: true }] })).offered(alpha)).toBe(false);
    const reconnecting = liveFlowSource(inputs({ machines: [{ id: 'alpha', name: 'Laptop', online: true }] }));
    expect(reconnecting.machines('p2')[0]).toMatchObject({ online: true, awaiting: true });
    expect(src.machines(alpha)).toEqual([{ id: 'alpha', name: 'Laptop', online: true, os: 'macos', choice: 'give' }]);
    expect(src.machines('p2')).toEqual([{ id: 'alpha', name: 'Laptop', online: true, os: 'macos', choice: 'give' }, { id: 'beta', name: 'Server', online: true, choice: 'off', unsupported: true }]);
  });

  it('offers the Review switch for a shared board only, where the hub answers it (t-6479)', async () => {
    const setReview = vi.fn(async () => {});
    expect(liveFlowSource(inputs()).reviewSwitch?.('p2')).toBeUndefined();
    const src = liveFlowSource(inputs({ setReview }));
    expect(src.reviewSwitch?.(alpha)).toBeUndefined();
    await src.reviewSwitch?.('p2')?.(true);
    expect(setReview).toHaveBeenCalledWith('p2', true);
  });

  it('says whether each board has Review, from the board (t-6476)', () => {
    const boards = inputs().boards.map((b) => (b.projectId === 'p2' ? { ...b, reviewEnabled: true } : b));
    const src = liveFlowSource(inputs({ boards }));
    expect(src.review?.('p2')).toBe(true);
    expect(src.review?.(alpha)).toBe(false);
  });

  it('sends a signed statement for the next team version to the board\'s writer, which verifies', async () => {
    const d = await device();
    const sent: { node: string; body: agora.v1.CommandRequest.$Properties }[] = [];
    const src = liveFlowSource(inputs({
      send: async (r) => { sent.push(r); return {}; },
      sign: (r: FlowEnableRequestFields) => signFlowEnable(d, r, 1_000_000),
    }));
    await src.enable?.(alpha, { text: TEXT, name: 'lead-dev-review', limits: { tasks: 3, stepsPerTask: 50, checksPerHour: 20 }, hours: 2, includeSkipPermissions: false,
      bindings: [{ slot: 'developer', role: 'developer' }, { slot: 'reviewer', agent: { node: 'alpha', agent: 'agent-2', name: 'claude', firstRun: '0f'.repeat(16) } }] });
    expect(sent).toHaveLength(1);
    expect(sent[0]?.node).toBe('alpha');
    // Through the wire, as the writer reads it.
    const enable = agora.v1.FlowEnable.decode(agora.v1.FlowEnable.encode(sent[0]?.body.flowEnable ?? {}).finish());
    const s = enable.statement as agora.v1.FlowStatement;
    expect(String(s.teamVersion)).toBe('4');
    expect(String(enable.expectedTeamVersion)).toBe('3');
    expect(String(s.expiresAtMs)).toBe(String(1_000_000 + 2 * 3_600_000));
    const sha = new Uint8Array(await crypto.subtle.digest('SHA-256', TEXT as BufferSource));
    const bytes = flowEnableMessage({
      projectId: P, name: 'lead-dev-review', flowSha256: toHex(sha),
      bindings: [{ slot: 'developer', role: 'developer' }, { slot: 'reviewer', agent: { node: 'alpha', agent: 'agent-2', firstRun: '0f'.repeat(16) } }],
      budget: { tasks: 3, stepsPerTask: 50, checksPerHour: 20 }, includeSkipPermissions: false, teamVersion: 4n, issuedAtMs: 1_000_000,
      expiresAtMs: 1_000_000 + 2 * 3_600_000, nonce: s.nonce, signerDeviceId: d.id,
    });
    expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, d.keys.publicKey, s.signature as BufferSource, bytes as BufferSource)).toBe(true);
  });

  it('offers adding beside where the writer, and on the shared board every machine online running the project\'s agents, agreed flow.many.v1 (t-11088 c3)', async () => {
    const many = ['flow.v1', 'flow.many.v1'];
    const m = (id: string, caps: string[], online = true) => ({ id, name: id, online, capabilities: caps });
    // A machine's own board: that machine.
    expect(liveFlowSource(inputs()).manyOffered?.(alpha)).toBe(false);
    expect(liveFlowSource(inputs({ machines: [m('alpha', many)] })).manyOffered?.(alpha)).toBe(true);
    expect(liveFlowSource(inputs({ machines: [m('alpha', many, false)] })).manyOffered?.(alpha)).toBe(false);
    // The shared board p2: the hub, and every machine online that runs one of p2's agents (not one closed, nor another project's), one
    // at least, as the hub's own check (`many_flows_agreed`).
    const a = (id: string, projectId: string, closed = false) => ({ id, name: id, machine: id.split('/')[0]!, projectId, ...(closed ? { closed } : {}) });
    const runs = [a('alpha/x', 'p2'), a('beta/y', 'p2')];
    const shared = (hub: string[], machines: ReturnType<typeof m>[], agents = runs) => liveFlowSource(inputs({ hubCapabilities: hub, machines, agents })).manyOffered?.('p2');
    expect(shared(many, [m('alpha', many), m('beta', many)])).toBe(true);
    expect(shared(['flow.v1'], [m('alpha', many), m('beta', many)])).toBe(false);
    expect(shared(many, [m('alpha', many), m('beta', ['flow.v1'])])).toBe(false);
    expect(shared(many, [m('alpha', many), m('beta', ['flow.v1'], false)])).toBe(true);
    expect(shared(many, [m('alpha', many), m('beta', ['flow.v1'])], [a('alpha/x', 'p2'), a('beta/y', 'p2', true), a('beta/z', P)])).toBe(true);
    expect(shared(many, [m('alpha', many), m('beta', many)], [])).toBe(false);
    expect(shared(many, [m('alpha', many, false), m('beta', many, false)])).toBe(false);
    // A choice where it is not offered is refused before it is signed; where it is, it goes into the signature.
    const signed: FlowEnableRequestFields[] = [];
    const r = { text: TEXT, name: 'lead-dev-review', limits: { tasks: 3, stepsPerTask: 50, checksPerHour: 20 }, hours: 2, includeSkipPermissions: false,
      bindings: [{ slot: 'developer', role: 'developer' as const }], replaces: '' };
    const src = (machines: ReturnType<typeof m>[]) => liveFlowSource(inputs({ machines, send: async () => ({}), sign: async (f: FlowEnableRequestFields) => { signed.push(f); return {}; } }));
    await expect(src([m('alpha', ['flow.v1'])]).enable!(alpha, r)).rejects.toBe('flow-refused-one-flow');
    expect(signed).toHaveLength(0);
    await src([m('alpha', many)]).enable!(alpha, { ...r, replaces: 'cd'.repeat(32) });
    expect(signed[0]?.replaces).toBe('cd'.repeat(32));
    await src([m('alpha', many)]).enable!(alpha, { ...r, replaces: undefined });
    expect(signed[1]).not.toHaveProperty('replaces');
  });

  it('refuses a part given to an agent without its first run, and words the writer\'s refusals', async () => {
    const d = await device();
    const src = liveFlowSource(inputs({ send: async () => { throw { code: 'flow.stale_version' }; }, sign: (r) => signFlowEnable(d, r) }));
    const base = { text: TEXT, name: 'lead-dev-review', limits: { tasks: 3, stepsPerTask: 50, checksPerHour: 20 }, hours: 2, includeSkipPermissions: false };
    await expect(src.enable?.(alpha, { ...base, bindings: [{ slot: 'developer', agent: { node: 'alpha', agent: 'agent-2', name: 'claude' } }] })).rejects.toBe('flow-refused-agent');
    await expect(src.enable?.(alpha, { ...base, bindings: [] })).rejects.toBe('flow-refused-stale');
    expect(flowRefusal({ code: 'protocol.invalid_message', params: { field: 'expected_team_version' } })).toBe('flow-refused-team-changed');
    expect(flowRefusal({ code: 'flow.not_enabled' })).toBe('flow-refused-not-enabled');
    expect(flowRefusal({ code: 'something.else' })).toBe('flow-setup-failed');
    // t-11979: a refusal the window has no words of its own for goes back as itself, so the dialog can say it with its parameters.
    const trust = { code: 'device.trust_file_unreadable', params: { node_id: 'alpha', file: 'device-revocations' } };
    const refused = liveFlowSource(inputs({ send: async () => { throw trust; }, sign: (r) => signFlowEnable(d, r) }));
    await expect(refused.enable?.(alpha, { ...base, bindings: [] })).rejects.toBe(trust);
    await expect(refused.stop?.(alpha, HEX)).rejects.toBe(trust);
    await expect(refused.stop?.(alpha, HEX, 't-9')).rejects.toBe(trust);
  });

  it('stops a flow, or one task\'s run, by its version at the board\'s writer; only the owner may', async () => {
    const sent: { node: string; body: agora.v1.CommandRequest.$Properties }[] = [];
    const src = liveFlowSource(inputs({ send: async (r) => { sent.push(r); return {}; } }));
    await src.stop?.(alpha, HEX, 't-9');
    await src.stop?.('p2', HEX);
    expect(sent.map((r) => r.node)).toEqual(['alpha', '']);
    expect(sent[0]?.body.flowStop).toMatchObject({ projectId: P, taskId: 't-9' });
    expect(Array.from(sent[0]?.body.flowStop?.flowSha256 ?? [])).toEqual(Array.from(SHA));
    const member = liveFlowSource(inputs({ owner: false, send: async () => ({}) }));
    expect(member.stop).toBeUndefined();
    expect(member.enable).toBeUndefined();
  });

  it('hides an ended flow it was asked to, until it changes again', () => {
    const flows = new Map<string, FlowChangedV>();
    applyFlowChanged(flows, 'alpha', changed(S.FLOW_STATE_STOPPED, 3), 500);
    const hidden = new Map<string, string>();
    const src = liveFlowSource(inputs({ changes: flows, dismissed: hidden, dismiss: (k, w) => hidden.set(k, w) }));
    expect(src.flow(alpha)?.state).toBe('stopped');
    src.dismiss?.(alpha);
    expect(src.flow(alpha)).toBeUndefined();
    applyFlowChanged(flows, 'alpha', changed(S.FLOW_STATE_EXPIRED, 3), 900);
    expect(src.flow(alpha)?.state).toBe('expired');
  });

  it('counts open board tasks matching a take step column and optional label (t-6976)', () => {
    const src = liveFlowSource(inputs({
      boards: [{
        projectId: 'p2', folders: [{ nodeId: 'alpha' }],
        tasks: [
          { status: 'open', fields: { labels: ['Flow', 'docs'] } },
          { status: 'open', fields: { labels: ['other'] } },
          { status: 'claimed', fields: { labels: ['flow'] } },
          { status: 'open', fields: { labels: ['flow'], waits: true } },
          { status: 'open', fields: { labels: ['flow'], archived: true } },
          { status: 'open', fields: { labels: ['flow'], releaseReason: 'blocked' } },
        ],
      }],
    }));
    expect(src.matchingTasks?.('p2', 'todo', 'flow')).toBe(1);
    expect(src.matchingTasks?.('p2', 'todo')).toBe(2);
    expect(src.matchingTasks?.('p2', 'blocked', 'flow')).toBe(1);
    expect(src.matchingTasks?.('p2', 'todo', 'missing')).toBe(0);
  });

  it('cannot dismiss a budget-spent flow and ignores an old dismissal for it', () => {
    const flows = new Map<string, FlowChangedV>();
    applyFlowChanged(flows, 'alpha', changed(S.FLOW_STATE_BUDGET_SPENT, 3), 500);
    const hidden = new Map([[alpha, `${HEX}:500`]]);
    const dismiss = vi.fn();
    const src = liveFlowSource(inputs({ changes: flows, dismissed: hidden, dismiss }));
    expect(src.flow(alpha)?.state).toBe('budget_spent');
    src.dismiss?.(alpha);
    expect(dismiss).not.toHaveBeenCalled();
    expect(src.flow(alpha)?.state).toBe('budget_spent');
  });

  it('counts only To do on staged boards and separately counts eligible labelled Backlog cards', () => {
    const src = liveFlowSource(inputs({ hubCapabilities: ['board.stage.v1'], boards: [{ projectId: 'p2', folders: [], tasks: [
      { status: 'open', fields: { stage: 0, labels: [' Flow '] } },
      { status: 'open', fields: { stage: 1, labels: ['other'] } },
      { status: 'open', fields: { stage: 0, labels: ['flow'], archived: true } },
      { status: 'open', fields: { stage: 0, labels: ['flow'], waits: true } },
    ] }] }));
    expect(src.matchingTasks?.('p2', 'todo', 'flow')).toBe(0);
    expect(src.matchingTasks?.('p2', 'todo')).toBe(1);
    expect(src.backlogTasks?.('p2', 'flow')).toBe(1);
    const legacy = liveFlowSource(inputs());
    expect(legacy.backlogTasks?.('p2', 'flow')).toBeUndefined();
  });
});

describe('the flow in force from the snapshot (t-6005, Snapshot.flows)', () => {
  it('a window that opens later knows each board flow: whole in the owner\'s window, by name and state in a member\'s', () => {
    const owner = fromSnapshot({ pos: 9, flows: [
      { localBoardNodeId: '', change: changed(S.FLOW_STATE_ENABLED, 3, { statement: statement() }) },
      { localBoardNodeId: 'laptop', change: changed(S.FLOW_STATE_BUDGET_SPENT, 4, { flowSha256: SHA2, statement: statement() }) },
    ] });
    const shared = flowOf(P, owner.flows, [], { id: 'web-me', name: 'Chrome' });
    expect(shared).toMatchObject({ key: P, sha: HEX, state: 'enabled', limits: { tasks: 4 }, setBy: { you: true } });
    expect(shared?.known).toBeUndefined();
    const machine = teamKey(P, 'laptop');
    expect(flowOf(machine, owner.flows, [])).toMatchObject({ key: machine, sha: 'cd'.repeat(32), state: 'budget_spent' });
    // A member's snapshot carries the flow without its statement: the name, version and state, and nothing it cannot show.
    const member = fromSnapshot({ pos: 9, flows: [{ localBoardNodeId: '', change: changed(S.FLOW_STATE_ENABLED, 3) }] });
    expect(flowOf(P, member.flows, [])).toMatchObject({ name: 'lead-dev-review', sha: HEX, state: 'enabled', known: 'state' });
  });

  it('a change seen live after the snapshot moves the flow it carried', () => {
    const v = fromSnapshot({ pos: 9, flows: [{ localBoardNodeId: '', change: changed(S.FLOW_STATE_ENABLED, 3, { statement: statement() }) }] });
    applyEvent(v, 10, { producerId: 'hub', atMs: 700, body: 'flowChanged' as const, flowChanged: changed(S.FLOW_STATE_STOPPED, 3) });
    expect(flowOf(P, v.flows, [])).toMatchObject({ state: 'stopped', changedAtMs: 700 });
    // It keeps what the snapshot's enable said.
    expect(flowOf(P, v.flows, [])?.limits.tasks).toBe(4);
  });
});

// ADR-0176 (t-6467 step 4): a board's flow's use as its writer counts it, in the snapshot and live; applied only under the flow the
// window holds in force there (agent-224), so the line says "2 of 4 tasks taken · 1 of 6 checks this hour".
describe('a flow\'s use from its writer (ADR-0176)', () => {
  const use = (tasksTaken: number, checksThisHour: number) => ({ tasksTaken, checksThisHour });
  const useEvent = (producerId: string, over: Partial<agora.v1.FlowUseChanged.$Properties> = {}) =>
    ({ producerId, atMs: 800, body: 'flowUseChanged' as const, flowUseChanged: { projectId: P, flowSha256: SHA, use: use(2, 1), ...over } });

  it('reads it from the snapshot and live, and says it as the writer counted it', () => {
    const v = fromSnapshot({ pos: 9, flows: [{ localBoardNodeId: '', change: changed(S.FLOW_STATE_ENABLED, 3, { statement: statement() }), use: use(1, 0) }] });
    expect(flowOf(P, v.flows, [])?.used).toEqual({ tasks: 1, checksThisHour: 0 });
    applyEvent(v, 10, useEvent('hub'));
    expect(flowOf(P, v.flows, [])?.used).toEqual({ tasks: 2, checksThisHour: 1 });
    // Paused with its budget spent: still in force, the count kept.
    applyEvent(v, 11, { producerId: 'hub', atMs: 900, body: 'flowChanged' as const, flowChanged: changed(S.FLOW_STATE_BUDGET_SPENT, 3) });
    expect(flowOf(P, v.flows, [])?.used).toEqual({ tasks: 2, checksThisHour: 1 });
    // Enabled again: a fresh budget, no count until the writer says one.
    applyEvent(v, 12, { producerId: 'hub', atMs: 950, body: 'flowChanged' as const, flowChanged: changed(S.FLOW_STATE_ENABLED, 4, { statement: statement() }) });
    expect(flowOf(P, v.flows, [])?.used).toBeUndefined();
  });

  it('keeps even a reported zero through a budget pause and stop on the shared board', () => {
    const v = fromSnapshot({ pos: 9, flows: [{ change: changed(S.FLOW_STATE_ENABLED, 3, { statement: statement() }), use: use(0, 1) }] });
    let pos = 9;
    for (const state of [S.FLOW_STATE_BUDGET_SPENT, S.FLOW_STATE_STOPPED]) {
      applyEvent(v, ++pos, { producerId: 'hub', atMs: 900, body: 'flowChanged' as const, flowChanged: changed(state, 3) });
    }
    expect(flowOf(P, v.flows, [])?.used).toEqual({ tasks: 0 });
  });

  it('drops a count for no flow, another version, another writer\'s board, an ended flow, or a malformed one', () => {
    const v = fromSnapshot({ pos: 9 });
    applyEvent(v, 10, useEvent('hub'));
    expect(v.flows?.get(P)).toBeUndefined();
    applyEvent(v, 11, { producerId: 'alpha', atMs: 700, body: 'flowChanged' as const, flowChanged: changed(S.FLOW_STATE_ENABLED, 3) });
    const key = teamKey(P, 'alpha');
    applyEvent(v, 12, useEvent('alpha', { flowSha256: SHA2 }));
    applyEvent(v, 13, useEvent('alpha', { flowSha256: new Uint8Array(31) }));
    applyEvent(v, 14, useEvent('alpha', { use: null }));
    applyEvent(v, 15, useEvent('beta'));
    applyEvent(v, 16, useEvent('hub'));
    expect(flowOf(key, v.flows, [])?.used).toBeUndefined();
    applyEvent(v, 17, useEvent('alpha'));
    expect(flowOf(key, v.flows, [])?.used).toEqual({ tasks: 2, checksThisHour: 1 });
    applyEvent(v, 18, { producerId: 'alpha', atMs: 900, body: 'flowChanged' as const, flowChanged: changed(S.FLOW_STATE_STOPPED, 3) });
    expect(flowOf(key, v.flows, [])?.used).toEqual({ tasks: 2 });
    applyEvent(v, 19, useEvent('alpha', { use: use(3, 3) }));
    expect(v.flows?.get(key)?.use).toBeUndefined();
    expect(flowOf(key, v.flows, [])?.used).toEqual({ tasks: 2 });
    applyEvent(v, 20, { producerId: 'alpha', atMs: 950, body: 'flowChanged' as const, flowChanged: changed(S.FLOW_STATE_ENABLED, 4) });
    expect(flowOf(key, v.flows, [])?.used).toBeUndefined();
  });
});

describe('a refused flow action says what is true (t-15889)', () => {
  const alpha = teamKey(P, 'alpha');
  const base = { text: TEXT, name: 'f', limits: { tasks: 3, stepsPerTask: 50, checksPerHour: 20 }, hours: 2, includeSkipPermissions: false, bindings: [] };
  const refusing = (code: string, params: Record<string, string> = {}) => liveFlowSource(inputs({ send: async () => { throw { code, params }; } }));

  it('tells a card whose run is over from a flow that is over', async () => {
    const src = refusing('flow.not_enabled');
    await expect(src.stop!(alpha, 'ab'.repeat(32), 't1')).rejects.toBe('flow-refused-task-ended');
    await expect(src.stop!(alpha, 'ab'.repeat(32))).rejects.toBe('flow-refused-not-enabled');
    await expect(refusing('auth.forbidden').stop!(alpha, 'ab'.repeat(32), 't1')).rejects.toBe('flow-refused-forbidden');
  });

  it('names a missing capability and a request the board does not know', () => {
    const missing = (capability: string) => flowRefusal({ code: 'protocol.capability_missing', params: { capability } });
    expect(missing('flow.specialists.v1')).toBe('flow-refused-specialists');
    expect(missing('flow.many.v1')).toBe('flow-refused-one-flow');
    expect(missing('flow.v1')).toBe('flow-refused-not-offered');
    for (const field of ['pins', 'statement', 'project_id', 'flow_sha256']) {
      expect(flowRefusal({ code: 'protocol.invalid_message', params: { field } })).toBe('flow-refused-refresh');
    }
    expect(flowRefusal({ code: 'protocol.invalid_message', params: { field: 'flow' } })).toBe('flow-refused-flow');
  });

  it.each([
    ['answers nothing', async () => undefined],
    ['throws', async () => { throw new DOMException('no key', 'InvalidAccessError'); }],
  ])('says that nothing was signed when this device’s key %s, and sends nothing', async (_, sign) => {
    const send = vi.fn(async () => {});
    const src = liveFlowSource(inputs({ send, sign }));
    await expect(src.enable!(alpha, base)).rejects.toBe('flow-sign-enable-failed');
    expect(send).not.toHaveBeenCalled();
  });
});

it('routes specialist enables only to a capable writer for the confirmed team and run, without an ordinary fallback', async () => {
  const d = await device();
  const key = teamKey(P, 'alpha');
  const sent: { node: string; body: agora.v1.CommandRequest.$Properties }[] = [];
  const firstRun = '01'.repeat(16);
  const identity = { node: 'alpha', agent: 'dev', firstRun };
  const run = '02'.repeat(16);
  const member = { identity, role: 'developer' as const, boundRun: run };
  const tile = { id: 'alpha/dev', name: 'dev', machine: 'Laptop', firstRunId: firstRun, runId: new Uint8Array(16).fill(2) };
  const request = { text: TEXT, name: 'f', limits: { tasks: 3, stepsPerTask: 50, checksPerHour: 20 }, hours: 2,
    includeSkipPermissions: false, bindings: [{ slot: 'design', agent: { ...identity, name: 'dev' } }],
    specialists: { teamVersion: '3', pins: [{ slot: 'design', id: '1', revision: '2', run }] } };
  const source = (caps: string[], version = '3', boundRun = run) => liveFlowSource(inputs({
    machines: [{ id: 'alpha', name: 'Laptop', online: true, capabilities: caps }],
    hubCapabilities: ['flow.v1', 'flow.specialists.v1'],
    agents: [tile], teams: new Map([[key, { projectId: P, writer: 'alpha', version, members: [{ ...member, boundRun }] }]]),
    sign: async () => { throw Error('ordinary signing attempted'); },
    signSpecialist: r => signSpecialistFlowEnable(d, r),
    send: async r => { sent.push(r); },
  }));
  const caps = ['flow.v1', 'flow.specialists.v1'];
  await expect(source(['flow.v1']).enable!(key, request)).rejects.toBe('flow-refused-specialists');
  await expect(source(caps, '4').enable!(key, request)).rejects.toBe('flow-refused-team-changed');
  await expect(source(caps, '3', firstRun).enable!(key, request)).rejects.toBe('flow-refused-agent');
  expect(sent).toHaveLength(0);
  await source(caps).enable!(key, request);
  expect(sent).toHaveLength(1);
  expect(sent[0]!.node).toBe('alpha');
  expect(sent[0]!.body.specialistFlowEnable?.pins).toHaveLength(1);
  expect(sent[0]!.body.flowEnable).toBeUndefined();

  const shared = (machineCaps: string[]) => liveFlowSource(inputs({
    hubCapabilities: caps, machines: [{ id: 'alpha', name: 'Laptop', online: true, capabilities: machineCaps }],
    agents: [tile], teams: new Map([[teamKey('p2', ''), { projectId: 'p2', writer: '', version: '3', members: [member] }]]),
    sign: async () => { throw Error('ordinary signing attempted'); },
    signSpecialist: r => signSpecialistFlowEnable(d, r),
    send: async r => { sent.push(r); throw { code: 'protocol.capability_missing' }; },
  }));
  await expect(shared([]).enable!('p2', request)).rejects.toBe('flow-refused-specialists');
  expect(sent).toHaveLength(1);
  await expect(shared(caps).enable!('p2', request)).rejects.toBe('flow-refused-not-offered');
  expect(sent).toHaveLength(2);
  expect(sent[1]!.node).toBe('');
  expect(sent[1]!.body.specialistFlowEnable?.pins).toHaveLength(1);
});

it('retains the owner’s specialist choices only for the same installed flow and never on a new ordinary enable', () => {
  const flows = new Map<string, FlowChangedV>();
  const agent = { nodeId: 'n', agentId: 'dev', firstRunId: new Uint8Array(16).fill(1) };
  const full = statement({ bindings: [{ slot: 'developer', agent }] });
  const specialistPins = [{ slot: 'developer', role: { id: 1, revision: 2 }, runId: new Uint8Array(16).fill(2) }];
  const add = changed(S.FLOW_STATE_ENABLED, 3, { statement: full, specialistPins });
  const read = () => flowOf(P, flows, [])?.specialists;
  applyFlowChanged(flows, 'hub', add, 1000);
  expect(read()?.pins).toEqual([{ slot: 'developer', id: '1', revision: '2', run: '02'.repeat(16) }]);
  expect(read()?.text).toEqual(TEXT);
  applyFlowChanged(flows, 'hub', changed(S.FLOW_STATE_BUDGET_SPENT, 3), 1100);
  expect(read()?.pins).toHaveLength(1);
  applyFlowChanged(flows, 'hub', changed(S.FLOW_STATE_BUDGET_SPENT, 4), 1200);
  expect(read()).toBeUndefined();
  applyFlowChanged(flows, 'hub', { ...add, teamVersion: 5 }, 1300);
  applyFlowChanged(flows, 'hub', changed(S.FLOW_STATE_ENABLED, 6, { statement: full }), 1400);
  expect(read()).toBeUndefined();
  applyFlowChanged(flows, 'hub', changed(S.FLOW_STATE_ENABLED, 7, { specialistPins }), 1500);
  expect(read()).toBeUndefined();
});

it('folds shared-board projectId in flowKey and applyFlowChanged (F517102)', () => {
  const flows = new Map<string, FlowChangedV>();
  applyFlowChanged(flows, 'hub', {
    projectId: 'github.com/acme/repo#root',
    state: S.FLOW_STATE_ENABLED,
    teamVersion: 1,
    flowSha256: SHA,
  }, 100);
  const key = flowKey({ projectId: 'github.com/Acme/Repo#root' })!;
  expect(flowOf(key, flows, [])).toBeDefined();
});

describe('several flows on a board (ADR-0169 Amendment D, t-11088 c1)', () => {
  const sha = (n: number) => new Uint8Array(32).fill(n);
  const hexOf = (n: number) => n.toString(16).padStart(2, '0').repeat(32);
  const flow = (n: number, state: agora.v1.FlowState, version: number, withStatement = true) =>
    changed(state, version, { name: `flow-${n}`, flowSha256: sha(n), ...(withStatement && state === S.FLOW_STATE_ENABLED ? { statement: statement({ name: `flow-${n}`, teamVersion: version }) } : {}) });
  const list = (flows: Map<string, FlowChangedV>) => flowsOf(P, flows).map((f) => `${f.name}:${f.state}`);

  it('keeps a flow added beside the last, lists them in the order enabled, and flow() stays the one enabled last', () => {
    const flows = new Map<string, FlowChangedV>();
    applyFlowChanged(flows, 'hub', flow(1, S.FLOW_STATE_ENABLED, 3), 10);
    applyFlowChanged(flows, 'hub', flow(2, S.FLOW_STATE_ENABLED, 4), 20);
    expect(list(flows)).toEqual(['flow-1:enabled', 'flow-2:enabled']);
    expect(flowOf(P, flows, [])?.name).toBe('flow-2');
    // Each keeps its own statement and limits.
    expect(flowsOf(P, flows).map((f) => f.flow?.name)).toEqual(['lead-dev-review', 'lead-dev-review']);
    expect(flowsOf(P, flows).every((f) => f.limits.tasks === 4)).toBe(true);
  });

  it('pauses a flow beside at its own, older version, and keeps its statement; the last one is not moved', () => {
    const flows = new Map<string, FlowChangedV>();
    applyFlowChanged(flows, 'hub', flow(1, S.FLOW_STATE_ENABLED, 3), 10);
    applyFlowChanged(flows, 'hub', flow(2, S.FLOW_STATE_ENABLED, 4), 20);
    expect(applyFlowChanged(flows, 'hub', flow(1, S.FLOW_STATE_BUDGET_SPENT, 3), 30)).toBe(true);
    expect(list(flows)).toEqual(['flow-1:budget_spent', 'flow-2:enabled']);
    expect(flowsOf(P, flows)[0]?.flow?.name).toBe('lead-dev-review');
    // A change of a flow beside older than the version it holds is late.
    applyFlowChanged(flows, 'hub', flow(1, S.FLOW_STATE_ENABLED, 5), 40);
    expect(applyFlowChanged(flows, 'hub', flow(1, S.FLOW_STATE_STOPPED, 3), 50)).toBe(false);
  });

  it('a flow beside stopped leaves the list alone; the last one ended brings the newest beside in its place', () => {
    const flows = new Map<string, FlowChangedV>();
    for (const [n, v] of [[1, 3], [2, 4], [3, 5]] as const) applyFlowChanged(flows, 'hub', flow(n, S.FLOW_STATE_ENABLED, v), v);
    applyFlowChanged(flows, 'hub', flow(1, S.FLOW_STATE_STOPPED, 3), 10);
    expect(list(flows)).toEqual(['flow-2:enabled', 'flow-3:enabled']);
    applyFlowChanged(flows, 'hub', flow(3, S.FLOW_STATE_EXPIRED, 5), 11);
    expect(list(flows)).toEqual(['flow-2:enabled']);
    expect(flowOf(P, flows, [])?.name).toBe('flow-2');
    // The last one, alone, ends as today: the window keeps it, ended, to say so.
    applyFlowChanged(flows, 'hub', flow(2, S.FLOW_STATE_STOPPED, 4), 12);
    expect(list(flows)).toEqual(['flow-2:stopped']);
  });

  it('a replacement ends the flow it replaced, told before the new one or after it', () => {
    const before = new Map<string, FlowChangedV>();
    applyFlowChanged(before, 'hub', flow(1, S.FLOW_STATE_ENABLED, 3), 1);
    applyFlowChanged(before, 'hub', flow(2, S.FLOW_STATE_ENABLED, 4), 2);
    applyFlowChanged(before, 'hub', flow(2, S.FLOW_STATE_REPLACED, 5), 3);
    applyFlowChanged(before, 'hub', flow(3, S.FLOW_STATE_ENABLED, 5), 4);
    expect(list(before)).toEqual(['flow-1:enabled', 'flow-3:enabled']);
    const after = new Map<string, FlowChangedV>();
    applyFlowChanged(after, 'hub', flow(1, S.FLOW_STATE_ENABLED, 3), 1);
    applyFlowChanged(after, 'hub', flow(3, S.FLOW_STATE_ENABLED, 5), 2);
    applyFlowChanged(after, 'hub', flow(1, S.FLOW_STATE_REPLACED, 5), 3);
    expect(list(after)).toEqual(['flow-3:enabled']);
  });

  it('enabling a flow beside again makes it the last; the one that was last goes beside', () => {
    const flows = new Map<string, FlowChangedV>();
    applyFlowChanged(flows, 'hub', flow(1, S.FLOW_STATE_ENABLED, 3), 1);
    applyFlowChanged(flows, 'hub', flow(2, S.FLOW_STATE_ENABLED, 4), 2);
    applyFlowChanged(flows, 'hub', flow(1, S.FLOW_STATE_ENABLED, 5), 3);
    expect(list(flows)).toEqual(['flow-2:enabled', 'flow-1:enabled']);
    expect(flowOf(P, flows, [])?.name).toBe('flow-1');
  });

  it('keeps each flow\'s own count, and at most eight flows', () => {
    const flows = new Map<string, FlowChangedV>();
    applyFlowChanged(flows, 'hub', flow(1, S.FLOW_STATE_ENABLED, 3), 1);
    applyFlowChanged(flows, 'hub', flow(2, S.FLOW_STATE_ENABLED, 4), 2);
    expect(applyFlowUse(flows, 'hub', { projectId: P, flowSha256: sha(1), use: { tasksTaken: 2, checksThisHour: 1 } })).toBe(true);
    expect(applyFlowUse(flows, 'hub', { projectId: P, flowSha256: sha(2), use: { tasksTaken: 1, checksThisHour: 0 } })).toBe(true);
    expect(applyFlowUse(flows, 'hub', { projectId: P, flowSha256: sha(9), use: { tasksTaken: 1, checksThisHour: 0 } })).toBe(false);
    expect(flowsOf(P, flows).map((f) => f.used)).toEqual([{ tasks: 2, checksThisHour: 1 }, { tasks: 1, checksThisHour: 0 }]);
    for (let n = 3; n <= 10; n++) applyFlowChanged(flows, 'hub', flow(n, S.FLOW_STATE_ENABLED, n + 2), n);
    expect(flowsOf(P, flows).map((f) => f.name)).toEqual([3, 4, 5, 6, 7, 8, 9, 10].map((n) => `flow-${n}`));
  });

  it('keeps the newest flow when the older one stops after a two-flow snapshot', () => {
    const view = fromSnapshot({ pos: 9, flows: [
      { change: flow(1, S.FLOW_STATE_ENABLED, 1) },
      { change: flow(2, S.FLOW_STATE_ENABLED, 2) },
    ] });
    applyEvent(view, 10, { producerId: 'hub', atMs: 700, body: 'flowChanged', flowChanged: flow(1, S.FLOW_STATE_STOPPED, 1) });
    expect(list(view.flows!)).toEqual(['flow-2:enabled']);
    expect(flowOf(P, view.flows, [])?.name).toBe('flow-2');
  });

  it('reads every flow of a board from a snapshot, in the order enabled, one paused among them with its count', () => {
    const v = fromSnapshot({ pos: 1, flows: [
      { change: flow(1, S.FLOW_STATE_ENABLED, 3) },
      { change: flow(2, S.FLOW_STATE_BUDGET_SPENT, 4), use: { tasksTaken: 4, checksThisHour: 0 } },
      { change: flow(3, S.FLOW_STATE_ENABLED, 5), use: { tasksTaken: 1, checksThisHour: 2 } },
    ] });
    expect(list(v.flows!)).toEqual(['flow-1:enabled', 'flow-2:budget_spent', 'flow-3:enabled']);
    expect(flowsOf(P, v.flows).map((f) => f.used?.tasks)).toEqual([undefined, 4, 1]);
    // A change seen live moves the one it names.
    applyEvent(v, 2, { producerId: 'hub', atMs: 50, body: 'flowChanged' as const, flowChanged: flow(1, S.FLOW_STATE_STOPPED, 3) });
    expect(list(v.flows!)).toEqual(['flow-2:budget_spent', 'flow-3:enabled']);
  });

  it('asks the hub for every flow of a board', async () => {
    const { readFileSync } = await import('node:fs');
    const live = readFileSync('src/net/live.ts', 'utf8');
    const sub = live.slice(live.indexOf('agora.v1.Subscribe.encode('), live.indexOf('.finish()', live.indexOf('agora.v1.Subscribe.encode(')));
    expect(sub).toContain('manyFlows: true');
  });

  it('finds a card\'s flow by its run\'s hash, among every flow of the board', () => {
    const flows = new Map<string, FlowChangedV>();
    applyFlowChanged(flows, 'hub', flow(1, S.FLOW_STATE_ENABLED, 3), 1);
    applyFlowChanged(flows, 'hub', flow(2, S.FLOW_STATE_ENABLED, 4), 2);
    const all = flowsOf(P, flows);
    expect(flowOfRun(all, flowOf(P, flows, []), { sha: hexOf(1) })?.name).toBe('flow-1');
    expect(flowOfRun(all, flowOf(P, flows, []), { sha: hexOf(2) })?.name).toBe('flow-2');
    expect(flowOfRun(all, flowOf(P, flows, []), { sha: hexOf(7) })).toBeUndefined();
  });
});

it('keeps the promoted flow through a repeated stop or delayed enable, without losing a later re-enable', () => {
  const flows = new Map<string, FlowChangedV>();
  const send = (state: agora.v1.FlowState, version: number, flowSha256 = SHA) =>
    applyFlowChanged(flows, 'hub', changed(state, version, { flowSha256 }), 500);
  send(S.FLOW_STATE_ENABLED, 1);
  send(S.FLOW_STATE_ENABLED, 2, SHA2);
  send(S.FLOW_STATE_STOPPED, 2, SHA2);
  const promoted = flows.get(P);
  expect(send(S.FLOW_STATE_STOPPED, 2, SHA2)).toBe(false);
  expect(send(S.FLOW_STATE_ENABLED, 2, SHA2)).toBe(false);
  expect(flows.get(P)).toBe(promoted);
  expect(send(S.FLOW_STATE_BUDGET_SPENT, 1)).toBe(true);
  expect(send(S.FLOW_STATE_ENABLED, 1)).toBe(false);
  expect(send(S.FLOW_STATE_ENABLED, 2, SHA2)).toBe(false);
  expect(send(S.FLOW_STATE_ENABLED, 3, SHA2)).toBe(true);
  expect(send(S.FLOW_STATE_ENABLED, 1)).toBe(false);
  expect(flowsOf(P, flows).map(f => f.state)).toEqual(['budget_spent', 'enabled']);
  expect(send(S.FLOW_STATE_STOPPED, 1)).toBe(true);
  expect(send(S.FLOW_STATE_STOPPED, 3, SHA2)).toBe(true);
  expect(send(S.FLOW_STATE_ENABLED, 3, SHA2)).toBe(false);
});

it('counts agent returns but leaves cards blocked by a flow to the person', () => {
  const tasks = ['flow', 'agent-3'].map(releasedBy => ({
    status: 'open' as const, fields: { releasedBy, releaseReason: 'blocked', labels: ['docs'] },
  }));
  const src = liveFlowSource(inputs({ boards: [{ projectId: P, folders: [], tasks }] }));
  expect(src.matchingTasks?.(P, 'blocked', 'docs')).toBe(1);
});
