import { readFileSync, readdirSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import type { AgentTileModel } from '../model';
import { setLanguage, t } from '../i18n';
import { runHex, TEAM_ROLES, type TeamV } from './team';
import { candidateOf, ineligibleReason, teamCandidates, teamIneligible, teamRefusal, teamRequest, uint64 } from './teamActions';

const run = (byte: number) => new Uint8Array(16).fill(byte);
const hex = (byte: number) => runHex(run(byte))!;
const golden = (name: string) => readFileSync(`../../schema/fixtures/project-team/agora.v1.CommandRequest.${name}.bin`);
const encode = (body: object, id: string) => agora.v1.CommandRequest.encode({ requestId: id, idempotencyKey: id, ...body }).finish();
const team = (version: string): TeamV => ({ projectId: 'project-fixture', writer: '', version, members: [] });
const identity = { node: 'node-new', agent: 'agent-1', firstRun: hex(2) };
const agent = (extra: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: 'm1/agent-1', name: 'a', accent: '', machine: 'm1', machineId: 'm1', workspace: '', state: 'idle', preview: '',
  kind: 'claude', projectId: 'p', runId: run(5), firstRunId: hex(1), ...extra });

describe('ADR-0155 team commands from the window', () => {
  it('chooses a leader with the exact bytes of the golden request, the version above 2^53 included', () => {
    const { node, body } = teamRequest({ projectId: 'project-fixture' }, team('9007199254740992'), { kind: 'role', role: 'leader', identity, run: hex(3) });
    expect(node).toBe('');
    expect(Buffer.from(encode(body, 'fixture-elect'))).toEqual(golden('leader'));
  });

  it('unbinds with the exact bytes of the golden request', () => {
    const { body } = teamRequest({ projectId: 'project-fixture' }, team('9007199254740993'), { kind: 'unbind', identity, boundRun: hex(3) });
    expect(Buffer.from(encode(body, 'fixture-unbind'))).toEqual(golden('unbind'));
  });

  it('clears a role, starts from version zero, and sends a local board to its machine', () => {
    const { node, body } = teamRequest({ projectId: 'p', writer: { id: 'alpha' } }, undefined, { kind: 'clear', identity });
    expect(node).toBe('alpha');
    const back = agora.v1.CommandRequest.decode(encode(body, 'x')).teamRoleSet!;
    expect([back.clear, back.change, String(back.expectedTeamVersion), back.expectedRunId?.length]).toEqual([true, 'clear', '0', 0]);
  });

  it('writes a version exactly, up to the largest uint64', () => {
    for (const v of ['1', '4294967295', '4294967296', '9007199254740993', '18446744073709551615']) {
      const bytes = agora.v1.TeamUnbind.encode({ expectedTeamVersion: uint64(v) }).finish();
      expect(String(agora.v1.TeamUnbind.decode(bytes).expectedTeamVersion)).toBe(v);
    }
  });

  it('offers only running agents of the project on a connected machine whose first run is known', () => {
    const online = new Set(['m1']);
    const board = { projectId: 'p' };
    expect(teamCandidates([agent()], board, online).map(c => c.identity)).toEqual([{ node: 'm1', agent: 'agent-1', firstRun: hex(1) }]);
    for (const a of [agent({ firstRunId: undefined }), agent({ closed: true }), agent({ runId: undefined }), agent({ projectId: 'q' }), agent({ kind: 'shell' }), agent({ machineId: 'm2', id: 'm2/agent-1' })]) {
      expect(teamCandidates([a], board, online)).toEqual([]);
    }
    // A local board's team holds only that machine's agents.
    expect(teamCandidates([agent()], { projectId: 'p', writer: { id: 'm2' } }, new Set(['m1', 'm2']))).toEqual([]);
    // The id's machine must be the agent's machine.
    expect(candidateOf(agent({ id: 'm9/agent-1' }))).toBeUndefined();
  });

  it('gives a one-line reason for every ineligible agent', () => {
    const online = new Set(['m1']);
    const board = { projectId: 'p' };
    const names = new Map([['other-proj', 'Other Project']]);
    expect(ineligibleReason(agent(), board, online)).toBeUndefined();
    expect(ineligibleReason(agent({ closed: true }), board, online)).toEqual({ key: 'team-reason-ended' });
    expect(ineligibleReason(agent({ kind: 'shell' }), board, online)).toEqual({ key: 'team-reason-terminal' });
    expect(ineligibleReason(agent({ machineId: 'm2', id: 'm2/agent-1' }), board, online)).toEqual({ key: 'team-reason-offline' });
    expect(ineligibleReason(agent({ projectId: 'other-proj' }), board, online, names)).toEqual({ key: 'team-reason-other-project', project: 'Other Project' });
    expect(ineligibleReason(agent({ firstRunId: undefined }), board, online)).toEqual({ key: 'team-reason-no-first-run' });
    expect(ineligibleReason(agent(), { projectId: 'p', writer: { id: 'm2' } }, new Set(['m1', 'm2']))).toEqual({ key: 'team-reason-other-machine', machine: 'm1' });
    expect(teamIneligible([agent(), agent({ closed: true })], board, online)).toHaveLength(1);
  });

  it('says each refusal of the writer in words, and falls back to its own sentence', () => {
    expect(teamRefusal({ code: 'protocol.invalid_message', params: { field: 'team_version' } })).toBe('team-refused-changed');
    expect(teamRefusal({ code: 'team.joining' })).toBe('team-refused-joining');
    expect(teamRefusal({ code: 'protocol.invalid_message', params: { field: 'project_id' } })).toBe('team-refused-project');
    expect(teamRefusal({ code: 'protocol.invalid_message', params: { field: 'expected_bound_run_id' } })).toBe('team-refused-run');
    expect(teamRefusal({ code: 'protocol.invalid_message', params: { field: 'agent' } })).toBe('team-refused-agent-not-in-project');
    expect(teamRefusal({ code: 'protocol.invalid_message', params: { field: 'first_run_id' } })).toBe('team-refused-agent');
    expect(teamRefusal({ code: 'protocol.invalid_message', params: { field: 'change' } })).toBe('team-refused-unchanged');
    expect(teamRefusal({ code: 'node.offline' })).toBe('team-refused-offline');
    expect(teamRefusal({ code: 'board.full' })).toBe('board-task-board-full');
    // ADR-0177 (c): the limit it names picks the sentence; an older sender or an unknown limit reads as the general one.
    expect(teamRefusal({ code: 'board.full', params: { limit: 'team_storage' } })).toBe('board-task-board-full-team-storage');
    expect(teamRefusal({ code: 'board.full', params: { limit: 'from_the_future' } })).toBe('board-task-board-full');
    expect(teamRefusal({ code: 'board.full', params: { limit: '__proto__' } })).toBe('board-task-board-full');
    expect(teamRefusal({ code: 'board.unavailable' })).toBe('refusal-board-unavailable');
    expect(teamRefusal({ code: 'auth.forbidden' })).toBe('team-refused-forbidden');
    expect(teamRefusal({ code: 'protocol.capability_missing' })).toBe('refusal-unsupported');
    expect(teamRefusal({ code: 'something.new' })).toBe('team-refused');
    expect(teamRefusal(undefined)).toBe('team-refused');
  });

  it('has a decided answer for every field of the two team commands that a refusal can name (team.proto)', () => {
    // Read from the schema, so a field added to TeamRoleSet, TeamUnbind or TeamAgentIdentity fails here until it is decided.
    const proto = readFileSync('../../schema/agora/v1/team.proto', 'utf8');
    const fieldsOf = (message: string) => {
      const body = proto.slice(proto.indexOf(`message ${message} {`));
      return [...body.slice(0, body.indexOf('\n}')).matchAll(/^\s+(?:oneof (\w+) \{|[\w.]+ (\w+) = \d+;)/gm)].map((m) => m[1] ?? m[2]);
    };
    const fields = new Set(['TeamRoleSet', 'TeamUnbind', 'TeamAgentIdentity'].flatMap(fieldsOf));
    const decided: Record<string, string> = {
      project_id: 'team-refused-project', expected_team_version: 'team-refused-changed', agent: 'team-refused-agent-not-in-project', node_id: 'team-refused-agent',
      agent_id: 'team-refused-agent', first_run_id: 'team-refused-agent', expected_run_id: 'team-refused-run', expected_bound_run_id: 'team-refused-run',
      change: 'team-refused-unchanged', role: 'team-refused', clear: 'team-refused',
    };
    expect([...fields].sort()).toEqual(Object.keys(decided).sort());
    for (const [field, key] of Object.entries(decided)) expect(teamRefusal({ code: 'protocol.invalid_message', params: { field } }), field).toBe(key);
    // The spec's own word for the version field (docs/specs/protocol.md, "Project teams").
    expect(teamRefusal({ code: 'protocol.invalid_message', params: { field: 'team_version' } })).toBe('team-refused-changed');
  });
});

describe('what each role does', () => {
  it('says in English exactly what the role tells its agent (crates/agora-mesh/roles/<role>.md), for every role there is', () => {
    setLanguage('en');
    const dir = '../../crates/agora-mesh/roles';
    expect(readdirSync(dir).filter((f) => f.endsWith('.md')).map((f) => f.slice(0, -3)).sort()).toEqual([...TEAM_ROLES].sort());
    for (const role of TEAM_ROLES) expect(t(`team-role-${role}-about`), role).toBe(readFileSync(`${dir}/${role}.md`, 'utf8').trim().replace(/\s+/g, ' '));
  });

  it('folds projectId in ineligibleReason and teamCandidates (F517041)', () => {
    const match = agent({ id: 'm1/agent-1', projectId: 'github.com/Acme/Repo.git#main' });
    const other = agent({ id: 'm1/agent-2', projectId: 'github.com/other/repo#main' });
    const board = { projectId: 'github.com/acme/repo#main' };
    const online = new Set(['m1']);
    expect(ineligibleReason(match, board, online)).toBeUndefined();
    expect(ineligibleReason(other, board, online)?.key).toBe('team-reason-other-project');
    expect(teamCandidates([match, other], board, online).map((c) => c.agent.id)).toEqual(['m1/agent-1']);
  });

  it('resolves projectNames across folded remote case in ineligibleReason (F517097)', () => {
    const other = agent({ id: 'm1/agent-2', projectId: 'github.com/Acme/Other#main' });
    const board = { projectId: 'github.com/acme/repo#main' };
    const names = new Map([['github.com/acme/other#main', 'Other Repo']]);
    expect(ineligibleReason(other, board, new Set(['m1']), names)).toEqual({
      key: 'team-reason-other-project',
      project: 'Other Repo',
    });
  });
});
