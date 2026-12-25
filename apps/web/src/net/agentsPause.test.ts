// ADR-0210 in the window: the signed bytes, the pause as a machine says it, and what the machine's page may say of it.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { AFTER_GO_ON, canRestart, pauseMessage, pauseOf, resumeMessage, signPause, withPause } from './agentsPause';
import { toHex } from './approval';
import { applyEvent, emptyView, fromSnapshot, machines, tiles, type View } from './view';

const vectors = <T,>(name: string) => (JSON.parse(readFileSync(`../../schema/fixtures/signing/${name}.json`, 'utf8')) as { cases: T[] }).cases;

interface PauseCase { name: string; node_id: string; pause_id: string; project_id: string; message: string; off_message: string; wait_ms: number; after_restart: number; save_setting: boolean; nonce: string; expires_at_ms: number; signed_hex: string }
interface ResumeCase { name: string; node_id: string; pause_id: string; project_id: string; nonce: string; expires_at_ms: number; signed_hex: string }

const event = (v: View, pos: number, body: string, value: unknown, producerId = 'n1') =>
  applyEvent(v, pos, { producerId, seq: pos, body, [body]: value } as never);
const online = () => {
  const v = emptyView();
  event(v, 1, 'nodeOnline', { nodeId: 'n1', hostname: 'studio', os: 'macos' });
  event(v, 2, 'agentStarted', { agentId: 'agent-1', nodeId: 'n1', kind: 'codex', projectId: 'p' });
  return v;
};
const pauses = (v: View) => machines(v)[0]?.pauses;

describe('a pause of a machine\'s agents', () => {
  it('names who asked only as the hub says it', () => {
    const v = online();
    event(v, 3, 'agentsPauseChanged', { pauseId: 'p-1', phase: 1, personId: 'eda', personName: 'Eda' });
    expect(pauses(v)?.[0]?.askedBy).toBe('Eda');
    event(v, 4, 'agentsPauseChanged', { pauseId: 'p-1', phase: 1, personId: 'eda' });
    expect(pauses(v)?.[0]?.askedBy).toBe('');
  });

  it('signs the same bytes as the machine', async () => {
    const cases = vectors<PauseCase>('agents-pause-v1');
    expect(cases.length).toBeGreaterThan(1);
    for (const c of cases) {
      const ask = { pauseId: c.pause_id, projectId: c.project_id, message: c.message, offMessage: c.off_message, waitMs: c.wait_ms, afterRestart: c.after_restart, saveSetting: c.save_setting };
      expect(toHex(await pauseMessage(c.node_id, ask, c.nonce, c.expires_at_ms)), c.name).toBe(c.signed_hex);
    }
    const resumes = vectors<ResumeCase>('agents-resume-v1');
    expect(resumes.length).toBeGreaterThan(0);
    for (const c of resumes) expect(toHex(resumeMessage(c.node_id, c.pause_id, c.project_id, c.nonce, c.expires_at_ms)), c.name).toBe(c.signed_hex);
  });

  it('signs for one machine, for at most the 5 minutes it takes', async () => {
    const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
    const ask = { pauseId: 'p-1', projectId: '', message: 'Save.', offMessage: 'Go on.', waitMs: 60_000, afterRestart: AFTER_GO_ON, saveSetting: false };
    const a = (await signPause({ id: 'd', keys, publicKeyHex: '' }, 'n1', ask, 1_000)).authorization;
    expect(Number(a?.expiresAtMs)).toBeLessThanOrEqual(1_000 + 5 * 60_000);
    const holds = async (node: string) => crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, keys.publicKey, a?.signature as BufferSource,
      await pauseMessage(node, ask, a?.nonce ?? '', Number(a?.expiresAtMs)) as BufferSource);
    expect(await holds('n1')).toBe(true);
    expect(await holds('n2')).toBe(false);
  });

  it('follows the machine step by step, and forgets a pause that ended', () => {
    const v = online();
    const say = (pos: number, phase: number, state: number, code = '') =>
      event(v, pos, 'agentsPauseChanged', { pauseId: 'p-1', phase, endsAtMs: 5_000, afterRestart: 2, rows: [{ agentId: 'agent-1', state, code }] });
    say(3, 1, 1);
    expect(pauses(v)).toMatchObject([{ id: 'p-1', phase: 'waiting', goOn: true, rows: [{ agentId: 'n1/agent-1', state: 'wrapping-up' }] }]);
    say(4, 2, 3);
    expect(pauses(v)).toMatchObject([{ phase: 'asking', rows: [{ state: 'needs-you' }] }]);
    event(v, 5, 'agentExited', { agentId: 'agent-1', paused: true, pauseId: 'p-1', restartable: true, resumable: true });
    say(6, 4, 4, 'project.not_found');
    expect(v.agents.get('n1/agent-1')?.paused).toMatchObject({ pauseId: 'p-1', code: 'project.not_found' });
    expect(tiles(v).find((x) => x.id === 'n1/agent-1')).toMatchObject({ closed: true, paused: true });
    event(v, 7, 'agentStarted', { agentId: 'agent-1', nodeId: 'n1', kind: 'codex', projectId: 'p' });
    expect(v.agents.get('n1/agent-1')?.paused).toBeUndefined();
    say(8, 7, 6);
    expect(pauses(v)).toBeUndefined();
    expect(machines(v)[0]?.pauseEnded).toEqual({ id: 'p-1', end: 'done' });
  });

  it('forgets what a machine that started again does not say again', () => {
    const v = online();
    event(v, 3, 'agentsPauseChanged', { pauseId: 'p-1', phase: 1, rows: [] });
    event(v, 4, 'nodeOnline', { nodeId: 'n1', hostname: 'studio', os: 'macos' });
    expect(pauses(v)).toBeUndefined();
  });

  it('shows a window that opens later the same pause and the paused agent', () => {
    const v = fromSnapshot({
      nodes: [{ nodeId: 'n1', online: true, agentsPause: [{ pauseId: 'p-1', phase: 4, rows: [{ agentId: 'n1/agent-1', state: 4 }] }] }],
      agents: [{ agentId: 'n1/agent-1', nodeId: 'n1', running: false, restartable: true, resumable: true, pausedAtMs: 7, pauseId: 'p-1', pauseCode: 'agent.kind_unknown' }],
    } as never);
    expect(pauses(v)).toMatchObject([{ phase: 'paused', rows: [{ agentId: 'n1/agent-1', state: 'paused' }] }]);
    expect(v.agents.get('n1/agent-1')?.paused).toEqual({ pauseId: 'p-1', atMs: 7, code: 'agent.kind_unknown' });
  });

  it('never says that a machine can be restarted when it cannot tell', () => {
    const of = (phase: number, state: number, projectId = '') => pauseOf({ pauseId: 'p', projectId, phase, rows: [{ agentId: 'a', state }] }, (id) => id).pause;
    expect(canRestart(of(4, 4))).toBe(true);
    expect(canRestart(of(4, 5))).toBe(false);
    // A word of a newer machine: still working, still waiting.
    expect(canRestart(of(4, 99))).toBe(false);
    expect(canRestart(of(99, 4))).toBe(false);
    // One project's agents are paused; others may run.
    expect(canRestart(of(4, 4, 'p1'))).toBe(false);
  });

  it('keeps two projects\' pauses apart', () => {
    const one = { pause: pauseOf({ pauseId: 'a', projectId: 'p1', phase: 1 }, (id) => id).pause };
    const two = { pause: pauseOf({ pauseId: 'b', projectId: 'p2', phase: 4 }, (id) => id).pause };
    const both = withPause(withPause(undefined, one), two);
    expect(both?.map((p) => p.id)).toEqual(['a', 'b']);
    expect(withPause(both, { ...one, end: 'cancelled' })?.map((p) => p.id)).toEqual(['b']);
  });
});
