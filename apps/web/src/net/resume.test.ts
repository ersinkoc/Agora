import { expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import { directoryMessage, resumeReasonKey, signDirectory, STOP_LEFT_IT } from './directory';
import { thisDevice } from './approval';
import { applyEvent, emptyView, fromSnapshot, tiles } from './view';
import { agora } from '../gen/agora.js';

// ADR-0060.
it('signs a resume for exactly that agent and that choice', async () => {
  const device = await thisDevice({ load: async () => undefined, save: async () => {} });
  const a = await signDirectory(device, 'node', 'resume', 'agent-3', '', '', false);
  const verify = (id: string, fresh: boolean) => crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.publicKey, a.signature as BufferSource,
    directoryMessage('node', 'resume', id, '', '', fresh, false, a.nonce, a.expiresAtMs) as BufferSource);
  expect(await verify('agent-3', false)).toBe(true);
  expect(await verify('agent-4', false)).toBe(false);
  expect(await verify('agent-3', true)).toBe(false);
});

it('keeps an interrupted agent closed under its machine until it starts again, and lists one never seen', () => {
  const v = emptyView();
  applyEvent(v, 1, { producerId: 'n', body: 'nodeOnline', nodeOnline: { nodeId: 'n', hostname: 'Laptop' } });
  applyEvent(v, 2, { producerId: 'n', body: 'agentStarted', agentStarted: { agentId: 'agent-1', nodeId: 'n', projectId: 'p', kind: 'claude-code', worktreeId: '' } });
  applyEvent(v, 3, { producerId: 'n', body: 'nodeOnline', nodeOnline: { nodeId: 'n', hostname: 'Laptop' } });
  applyEvent(v, 4, { producerId: 'n', body: 'agentInterrupted', agentInterrupted: { agentId: 'agent-1', kind: 'claude-code', projectId: 'p', folder: '/work/a', resumable: true, interruptedAtMs: 99 } });
  applyEvent(v, 5, { producerId: 'n', body: 'agentInterrupted', agentInterrupted: { agentId: 'agent-2', kind: 'codex', projectId: 'p', folder: '/work/b', resumable: false, interruptedAtMs: 99 } });
  const [a, b] = tiles(v);
  expect(a).toMatchObject({ id: 'n/agent-1', closed: true, state: 'finished', interrupted: { resumable: true }, endedMs: 99 });
  expect(b).toMatchObject({ id: 'n/agent-2', closed: true, workspace: '/work/b', machine: 'Laptop', interrupted: { resumable: false } });
  applyEvent(v, 6, { producerId: 'n', body: 'agentStarted', agentStarted: { agentId: 'agent-1', nodeId: 'n', projectId: 'p', kind: 'claude-code', worktreeId: '' } });
  expect(tiles(v)[0]).toMatchObject({ closed: false });
  expect(tiles(v)[0]?.interrupted).toBeUndefined();
  const snap = fromSnapshot(agora.v1.Snapshot.create({ pos: 7, nodes: [{ nodeId: 'n', online: true }], agents: [{ agentId: 'n/agent-2', nodeId: 'n', kind: 'codex', running: false, interrupted: true, resumable: false, interruptedAtMs: 99, folder: '/work/b' }] }));
  expect(tiles(snap)[0]).toMatchObject({ closed: true, workspace: '/work/b', interrupted: { resumable: false } });
});

it('marks an interrupted agent whose process outlived the restart until the node says it is stopped', () => {
  const v = emptyView();
  applyEvent(v, 1, { producerId: 'n', body: 'agentInterrupted', agentInterrupted: { agentId: 'agent-1', kind: 'codex', folder: '/w', resumable: true, stillRunning: true } });
  expect(tiles(v)[0]?.interrupted).toEqual({ resumable: true, stillRunning: true });
  applyEvent(v, 2, { producerId: 'n', body: 'agentInterrupted', agentInterrupted: { agentId: 'agent-1', kind: 'codex', folder: '/w', resumable: true } });
  expect(tiles(v)[0]?.interrupted).toEqual({ resumable: true, stillRunning: false });
});

it('knows from an event and from a snapshot whether an agent is kept through a restart (ADR-0202 decision 3)', () => {
  const { KEPT_THROUGH_RESTART_YES: YES, KEPT_THROUGH_RESTART_NO: NO } = agora.v1.KeptThroughRestart;
  const v = emptyView();
  const start = (pos: number, kept: number) => applyEvent(v, pos, { producerId: 'n', body: 'agentStarted', agentStarted: { agentId: 'agent-1', nodeId: 'n', kind: 'codex', kept } });
  start(1, YES);
  expect(tiles(v)[0]?.kept).toBe(true);
  start(2, NO);
  expect(tiles(v)[0]?.kept).toBe(false);
  // Not said, and a word this window does not know.
  for (const unknown of [0, 9]) {
    start(3 + unknown, unknown);
    expect(tiles(v)[0]).not.toHaveProperty('kept');
  }
  applyEvent(v, 20, { producerId: 'n', body: 'agentInterrupted', agentInterrupted: { agentId: 'agent-1', kind: 'codex', resumable: true, stillRunning: true, kept: YES } });
  expect(tiles(v)[0]).not.toHaveProperty('kept');
  expect(tiles(v)[0]?.interrupted).toMatchObject({ stillRunning: true, kept: true });
  const snap = fromSnapshot(agora.v1.Snapshot.create({ pos: 7, nodes: [{ nodeId: 'n', online: true }], agents: [
    { agentId: 'n/a', nodeId: 'n', kind: 'codex', running: true, kept: NO }, { agentId: 'n/b', nodeId: 'n', kind: 'codex', interrupted: true, stillRunning: true, kept: YES }] }));
  expect(tiles(snap).find((a) => a.id === 'n/a')?.kept).toBe(false);
  expect(tiles(snap).find((a) => a.id === 'n/b')?.interrupted?.kept).toBe(true);
});

it('names why a resume did not happen in words of its own', () => {
  expect(resumeReasonKey('agent.folder_changed')).toBe('resume-failed-folder');
  expect(resumeReasonKey('agent.parent_not_running')).toBe('resume-failed-parent');
  expect(resumeReasonKey('agent.still_running')).toBe('resume-failed-still-running');
  // Its Stop did not end it: "Stop it first" would send the person round in a circle.
  expect(resumeReasonKey(STOP_LEFT_IT)).toBe('resume-failed-not-ended');
  expect(resumeReasonKey('something.new')).toBe('resume-failed');
});

// Real-machine run 2026-12-03 (macOS F10): the pane says what Resume does for the agent's kind, as its machine reported it.
it('marks an interrupted agent of a chat kind, as far as the window knows its kind', () => {
  const v = emptyView();
  applyEvent(v, 1, { producerId: 'n', body: 'agentInterrupted', agentInterrupted: { agentId: 'agent-1', kind: 'rm-acp', folder: '/w', resumable: true } });
  applyEvent(v, 2, { producerId: 'n', body: 'agentInterrupted', agentInterrupted: { agentId: 'agent-2', kind: 'claude-code', folder: '/w', resumable: true } });
  const runs = (_node: string, kind: string) => (kind === 'rm-acp' ? 'chat' as const : kind === 'claude-code' ? 'terminal' as const : undefined);
  const [a, b] = tiles(v, undefined, undefined, runs);
  expect(a?.interrupted).toEqual({ resumable: true, stillRunning: false, chatResume: true });
  expect(b?.interrupted).toEqual({ resumable: true, stillRunning: false, chatResume: false });
  expect(tiles(v)[0]?.interrupted).toEqual({ resumable: true, stillRunning: false });
});

it('reads the same restart reason from the first interruption and from a later snapshot', () => {
  for (const [notBroughtBack, reasonKey] of [
    ['not_covered', 'interrupted-not-covered'], ['cooldown', 'interrupted-cooldown'],
    ['over_limit', 'interrupted-over-limit'], ['no_session', 'interrupted-no-session'],
    ['refused', 'resume-failed-folder'], ['unknown', undefined], ['', undefined],
  ] as const) {
    const fields = { kind: 'codex', interruptedAtMs: 42, notBroughtBack, notBroughtBackCode: 'agent.folder_changed' };
    const v = emptyView();
    applyEvent(v, 1, { producerId: 'n', body: 'agentInterrupted', agentInterrupted: { agentId: 'a', ...fields } });
    const snap = fromSnapshot(agora.v1.Snapshot.create({ agents: [{ agentId: 'n/a', nodeId: 'n', interrupted: true, ...fields }] }));
    for (const view of [v, snap]) expect(tiles(view)[0]?.interrupted?.reasonKey).toBe(reasonKey);
  }
});

it('a refusal updates only the same interruption, never a later start or a forgotten agent', () => {
  const v = emptyView();
  const stopped = { agentId: 'a', interruptedAtMs: 42, kind: 'codex', resumable: true, folder: '/work' };
  const refusal = { producerId: 'n', body: 'agentInterrupted' as const,
    agentInterrupted: { ...stopped, notBroughtBack: 'refused', notBroughtBackCode: 'agent.parent_not_running' } };
  applyEvent(v, 1, { producerId: 'n', body: 'agentInterrupted', agentInterrupted: stopped });
  const first = tiles(v)[0]!;
  applyEvent(v, 2, refusal);
  expect(tiles(v)[0]).toEqual({ ...first, interrupted: { ...first.interrupted, reasonKey: 'resume-failed-parent' } });
  applyEvent(v, 3, { producerId: 'n', body: 'agentStarted', agentStarted: { agentId: 'a', nodeId: 'n', kind: 'codex' } });
  applyEvent(v, 4, refusal);
  expect(tiles(v)[0]?.closed).toBe(false);
  expect(tiles(v)[0]?.interrupted).toBeUndefined();
  applyEvent(v, 5, { producerId: 'n', body: 'agentInterrupted', agentInterrupted: { ...stopped, interruptedAtMs: 55 } });
  applyEvent(v, 6, refusal);
  expect(tiles(v)[0]?.interrupted?.reasonKey).toBeUndefined();
  applyEvent(v, 7, { body: 'agentForgotten', agentForgotten: { agentId: 'n/a' } });
  applyEvent(v, 8, refusal);
  expect(tiles(v)).toHaveLength(0);
});

it('does not blame the viewer for an automatic attempt or guess which resource ran out', () => {
  // A full disk travels as node.resource_limit without the resource parameter.
  for (const code of ['auth.forbidden', 'role', 'approval.signature_invalid', 'approval.expired', 'node.resource_limit', 'unknown', '']) {
    const v = emptyView();
    applyEvent(v, 1, { producerId: 'n', body: 'agentInterrupted',
      agentInterrupted: { agentId: 'a', notBroughtBack: 'refused', notBroughtBackCode: code } });
    expect(tiles(v)[0]?.interrupted?.reasonKey, code).toBe('interrupted-refused');
  }
});

it('explains the saved name after a manual refusal and leaves the automatic reason alone', () => {
  expect(resumeReasonKey('agent.not_interrupted')).toBe('resume-record-unavailable');
  setLanguage('en');
  expect(t('resume-record-unavailable')).toContain('That machine no longer offers it.');
  expect(t('resume-record-unavailable')).toContain('If this machine no longer has');
  const v = emptyView();
  applyEvent(v, 1, { producerId: 'n', body: 'agentInterrupted',
    agentInterrupted: { agentId: 'a', notBroughtBack: 'refused', notBroughtBackCode: 'agent.not_interrupted' } });
  expect(tiles(v)[0]?.interrupted?.reasonKey).toBe('resume-failed-gone');
});
