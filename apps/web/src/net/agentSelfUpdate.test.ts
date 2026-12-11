import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { agora } from '../gen/agora';
import {
  actionBytes, addLine, canSelfUpdate, MAX_LOG_LINES, npmAllowCommand, npmUpdateCommand, planHolds, planOf, selfUpdateErrorKey, signSelfUpdate, updateMessage,
  type SelfUpdateAction, type SelfUpdateLine,
} from './agentSelfUpdate';
import { thisDevice } from './approval';
import { t } from '../i18n';

const hex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');
const unhex = (s: string) => new Uint8Array((s.match(/../g) ?? []).map((x) => parseInt(x, 16)));

interface Case { name: string; action: Record<string, unknown>; action_bytes_hex: string; action_hash: string; nonce: string; expires_at_ms: number; signed_hex: string }
const vectors = JSON.parse(readFileSync('../../schema/fixtures/signing/agent-self-update-v1.json', 'utf8')) as { cases: Case[] };

const actionOf = (a: Record<string, unknown>): SelfUpdateAction => ({
  nodeId: a.node_id as string, kind: a.kind as string, check: a.check as boolean, executable: a.executable as string,
  argv: a.argv as string[], fromVersion: a.from_version as string, allowWhileRunning: a.allow_while_running as boolean,
});

it('builds the same plan and signed bytes as the node (agent-self-update-v1 vectors)', async () => {
  expect(vectors.cases.length).toBeGreaterThan(0);
  for (const c of vectors.cases) {
    const a = actionOf(c.action);
    expect(hex(actionBytes(a)), c.name).toBe(c.action_bytes_hex);
    const hash = unhex(c.action_hash);
    expect(hex(updateMessage(a.nodeId, a.kind, a.check, hash, c.nonce, c.expires_at_ms)), c.name).toBe(c.signed_hex);
    const plan = { action: a, running: [], hash };
    // The window signs only a hash it computed itself from the fields it shows, for that machine.
    expect(await planHolds(a.nodeId, plan), c.name).toBe(true);
    expect(await planHolds('another-machine', plan), c.name).toBe(false);
    for (const changed of [
      { ...a, executable: `${a.executable}x` }, { ...a, argv: [...a.argv, 'more'] }, { ...a, check: !a.check },
      { ...a, allowWhileRunning: !a.allowWhileRunning }, { ...a, fromVersion: `${a.fromVersion}1` }, { ...a, kind: `${a.kind}x` },
    ]) {
      expect(await planHolds(a.nodeId, { ...plan, action: changed }), c.name).toBe(false);
    }
  }
});

it('reads the machine plan as the node encodes it (golden fixture), and the running agents are shown, not signed', async () => {
  const bytes = readFileSync('../../schema/fixtures/agent-self-update/agora.v1.CommandOk.plan_result.bin');
  const ok = agora.v1.CommandOk.decode(new Uint8Array(bytes));
  const plan = planOf(ok.agentSelfUpdatePlan)!;
  expect(plan.action).toEqual({
    nodeId: 'laptop', kind: 'claude-code', check: false, executable: '/home/a/.local/bin/claude', argv: ['claude', 'update'],
    fromVersion: '2.1.341', allowWhileRunning: false,
  });
  expect(plan.running).toEqual(['agent-4']);
  expect(await planHolds('laptop', plan)).toBe(true);
  expect(planOf(undefined)).toBeUndefined();
});

it('signs the plan for this machine with a fresh nonce, valid for two minutes', async () => {
  const c = vectors.cases[0]!;
  const plan = { action: actionOf(c.action), running: [], hash: unhex(c.action_hash) };
  const device = await thisDevice({ load: async () => undefined, save: async () => {} });
  const before = Date.now();
  const a = await signSelfUpdate(device, plan.action.nodeId, plan);
  expect(a.nonce).toMatch(/^[0-9a-f]{32}$/);
  expect(a.expiresAtMs).toBeGreaterThanOrEqual(before + 120_000);
  expect(a.expiresAtMs).toBeLessThanOrEqual(Date.now() + 120_000);
  const ok = await crypto.subtle.verify(
    { name: 'ECDSA', hash: 'SHA-256' }, device.keys.publicKey, a.signature as BufferSource,
    updateMessage(plan.action.nodeId, plan.action.kind, plan.action.check, plan.hash, a.nonce, a.expiresAtMs) as BufferSource,
  );
  expect(ok).toBe(true);
});

it('is offered on an online machine that publishes the capability', () => {
  expect(canSelfUpdate({ online: true, capabilities: ['agent.self_update.v1'] })).toBe(true);
  expect(canSelfUpdate({ online: false, capabilities: ['agent.self_update.v1'] })).toBe(false);
  expect(canSelfUpdate({ online: true, capabilities: ['agents.install'] })).toBe(false);
  expect(canSelfUpdate({ online: true })).toBe(false);
});

it('keeps a run lines in order, once each, and at most its bound', () => {
  let log = new Map<string, SelfUpdateLine[]>();
  log = addLine(log, { updateId: 'su-1-0', seq: 2, line: 'two' });
  log = addLine(log, { updateId: 'su-1-0', seq: 1, line: 'one', stderr: true });
  log = addLine(log, { updateId: 'su-1-0', seq: 2, line: 'again' });
  log = addLine(log, { updateId: '', seq: 3, line: 'no id' });
  expect(log.get('su-1-0')!.map((l) => [l.seq, l.text, l.stderr])).toEqual([[1, 'one', true], [2, 'two', false]]);
  for (let seq = 3; seq <= MAX_LOG_LINES + 50; seq++) log = addLine(log, { updateId: 'su-1-0', seq, line: 'x' });
  expect(log.get('su-1-0')!.length).toBe(MAX_LOG_LINES);
});

it('names every refusal and failure in words', () => {
  for (const code of ['no_updater', 'policy_off', 'not_approved', 'approval_mismatch', 'running', 'in_progress', 'failed', 'timeout', 'probe_failed']) {
    const key = selfUpdateErrorKey(`agent.update.${code}`);
    expect(key).toBe(`self-update-err-${code.replaceAll('_', '-')}`);
  }
  expect(selfUpdateErrorKey('agent.update.failed', 'interrupted')).toBe('self-update-err-interrupted');
  for (const code of ['failed', 'probe_failed', 'timeout']) {
    expect(selfUpdateErrorKey(`agent.update.${code}`, 'no_longer_starts')).toBe('self-update-err-no-longer-starts');
  }
  expect(selfUpdateErrorKey('agent.update.no_updater', 'npm_scripts')).toBe('self-update-err-npm-scripts');
  expect(selfUpdateErrorKey('agent.update.failed', 'exit_status')).toBe('self-update-err-failed');
  expect(selfUpdateErrorKey('auth.forbidden')).toBe('self-update-err-limited');
  expect(selfUpdateErrorKey('protocol.capability_missing')).toBe('self-update-err-capability');
  expect(selfUpdateErrorKey('something.else')).toBe('self-update-err-other');
  for (const key of ['no-updater', 'policy-off', 'not-approved', 'approval-mismatch', 'running', 'in-progress', 'failed', 'timeout',
    'probe-failed', 'interrupted', 'no-longer-starts', 'npm-scripts', 'limited', 'capability', 'other']) {
    expect(t(`self-update-err-${key}`, { agent: 'A', package: 'p' })).not.toBe(`self-update-err-${key}`);
  }
});

it('builds the npm update command only for a name npm could make, since it is copied into a shell', () => {
  expect(npmUpdateCommand('@anthropic-ai/claude-code')).toBe('npm install -g --allow-scripts=@anthropic-ai/claude-code @anthropic-ai/claude-code@latest');
  expect(npmUpdateCommand('tool')).toBe('npm install -g --allow-scripts=tool tool@latest');
  for (const bad of ['', '.x', '@scope', 'a b', 'a;rm -rf ~', '$(x)', '@a/b/c', 'a/b', '@/b', 'x`y`']) expect(npmUpdateCommand(bad)).toBe('');
});

it('allows a package for good while keeping what npm allows already, and only with names a shell gets as they are', () => {
  const pkg = '@anthropic-ai/claude-code';
  expect(npmAllowCommand(pkg, '')).toBe(`npm config set allow-scripts=${pkg} --location=user`);
  // npm's list as the machine read it, kept; an entry pinned to the old version stays and the name is added.
  expect(npmAllowCommand(pkg, `canvas, sharp@0.33.5,${pkg}@2.1.340`))
    .toBe(`npm config set allow-scripts=canvas,sharp@0.33.5,${pkg}@2.1.340,${pkg} --location=user`);
  // No list from the machine, or a name a shell would not get as it is: no command.
  expect(npmAllowCommand(pkg, undefined)).toBe('');
  for (const bad of ['canvas;rm -rf ~', 'a@1 || 2', 'a@>1', '$(x)', 'a b']) expect(npmAllowCommand(pkg, bad)).toBe('');
  expect(npmAllowCommand('x; y', '')).toBe('');
});
