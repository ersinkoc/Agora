import { describe, expect, it } from 'vitest';
import { GrantReads, extendable, foldProjectId, grantsChanged, minutesLeft, onGrantsChanged, typingGrantFor } from './typingGrant';

const NOW = 1_000_000;
const MIN = 60_000;

describe('the live typing grant of an agent (t-3728)', () => {
  it('finds a grant for this agent, its project or its machine that covers typing and has not ended', () => {
    expect(typingGrantFor([{ grantId: 'g1', scope: 'agent:a1', commands: ['terminal.input'], expiresAtMs: NOW + 52 * MIN }], 'agent:a1', 'p-9', NOW))
      .toEqual({ id: 'g1', reach: 'agent', expiresAtMs: NOW + 52 * MIN, scope: 'agent:a1', commands: ['terminal.input'] });
    expect(typingGrantFor([{ grantId: 'g2', scope: 'project:p-9', commands: ['terminal.input', 'agent.prompt'], expiresAtMs: NOW + MIN }], 'agent:a1', 'p-9', NOW)?.reach)
      .toBe('project');
    expect(typingGrantFor([{ grantId: 'g3', scope: 'node', commands: ['terminal.*'], expiresAtMs: NOW + MIN }], 'agent:a1', undefined, NOW)?.reach).toBe('machine');
    // A message to a terminal agent types into it (ADR-0041 Amendment A): a grant for messages covers typing there too.
    expect(typingGrantFor([{ grantId: 'g4', scope: 'agent:a1', commands: ['agent.prompt'], expiresAtMs: NOW + MIN }], 'agent:a1', undefined, NOW)?.id).toBe('g4');
  });

  it('leaves out other agents and projects, other commands, ended grants and helper grants', () => {
    const none = [
      { grantId: 'x1', scope: 'agent:a2', commands: ['terminal.input'], expiresAtMs: NOW + MIN },
      { grantId: 'x2', scope: 'project:p-1', commands: ['terminal.input'], expiresAtMs: NOW + MIN },
      { grantId: 'x3', scope: 'agent:a1', commands: ['agent.stop'], expiresAtMs: NOW + MIN },
      { grantId: 'x4', scope: 'agent:a1', commands: ['terminal.input'], expiresAtMs: NOW },
      { grantId: 'x5', scope: 'agent:a1', commands: ['mesh.agent_start'], expiresAtMs: 0 },
      { grantId: '', scope: 'agent:a1', commands: ['terminal.input'], expiresAtMs: NOW + MIN },
    ];
    expect(typingGrantFor(none, 'agent:a1', 'p-9', NOW)).toBeUndefined();
  });

  it('shows the one that lasts longest, the narrowest when two end together', () => {
    const grants = [
      { grantId: 'short', scope: 'agent:a1', commands: ['terminal.input'], expiresAtMs: NOW + 5 * MIN },
      { grantId: 'wide', scope: 'node', commands: ['terminal.input'], expiresAtMs: NOW + 60 * MIN },
      { grantId: 'own', scope: 'agent:a1', commands: ['terminal.input'], expiresAtMs: NOW + 60 * MIN },
    ];
    expect(typingGrantFor(grants, 'agent:a1', undefined, NOW)?.id).toBe('own');
    expect(typingGrantFor(grants.slice(0, 2), 'agent:a1', undefined, NOW)?.id).toBe('wide');
  });

  it('reads a 64-bit end and a project id in another case', () => {
    const long = { toNumber: () => NOW + 10 * MIN };
    expect(typingGrantFor([{ grantId: 'g', scope: 'project:github.com/Acme/Shop#r', commands: ['terminal.input'], expiresAtMs: long }],
      'agent:a1', 'github.com/acme/shop#r', NOW)).toEqual({ id: 'g', reach: 'project', expiresAtMs: NOW + 10 * MIN, scope: 'project:github.com/Acme/Shop#r',
      commands: ['terminal.input'] });
  });

  it('folds case only where the machine does (ADR-0115): a project on another host or a folder is compared exactly', () => {
    const g = (scope: string) => [{ grantId: 'g', scope, commands: ['terminal.input'], expiresAtMs: NOW + MIN }];
    expect(typingGrantFor(g('project:github.com/Acme/Shop.git#r'), 'agent:a1', 'github.com/acme/shop#r', NOW)?.reach).toBe('project');
    expect(typingGrantFor(g('project:git.example.com/Acme/Shop#r'), 'agent:a1', 'git.example.com/acme/shop#r', NOW)).toBeUndefined();
    expect(typingGrantFor(g('project:folder:Shop'), 'agent:a1', 'folder:shop', NOW)).toBeUndefined();
    expect(foldProjectId('id:Abc')).toBe('id:Abc');
    // ASCII only, as the machine's `to_ascii_lowercase` (agora-ac's n1): another capital keeps its case.
    expect(foldProjectId('github.com/Ölçü/Ä#r')).toBe('github.com/Ölçü/Ä#r');
    expect(foldProjectId('github.com/AcmeÖ/X#r')).toBe('github.com/acmeÖ/x#r');
    expect(typingGrantFor(g('project:github.com/acme/Ölçü#r'), 'agent:a1', 'github.com/acme/ölçü#r', NOW)).toBeUndefined();
  });

  it('extends only a grant of typing alone (t-3816): nothing wider than the chip says is signed again', () => {
    expect(extendable({ commands: ['terminal.input'] })).toBe(true);
    expect(extendable({ commands: ['terminal.input', 'agent.prompt'] })).toBe(true);
    expect(extendable({ commands: ['agent.prompt', 'task.dispatch'] })).toBe(true);
    expect(extendable({ commands: ['terminal.*'] })).toBe(false);
    expect(extendable({ commands: ['*'] })).toBe(false);
    expect(extendable({ commands: ['terminal.input', 'agent.stop'] })).toBe(false);
    expect(extendable({ commands: [] })).toBe(false);
  });

  it('counts whole minutes up, never 0 while the grant holds', () => {
    expect(minutesLeft(NOW + 52 * MIN, NOW)).toBe(52);
    expect(minutesLeft(NOW + 1, NOW)).toBe(1);
    expect(minutesLeft(NOW, NOW)).toBe(0);
  });
});

describe('reading a machine\'s grants once for all its panes (t-3728)', () => {
  it('shares a fresh read, reads again after a change or once stale, and does not keep a failed read', async () => {
    let t = 0;
    const calls: string[] = [];
    let fail = false;
    const reads = new GrantReads(async (m) => { calls.push(m); if (fail) throw new Error('offline'); return []; }, () => t);
    await reads.list('n1');
    await reads.list('n1');
    await reads.list('n2');
    expect(calls).toEqual(['n1', 'n2']);
    grantsChanged('n1');
    await reads.list('n1');
    expect(calls).toEqual(['n1', 'n2', 'n1']);
    t = 20_000;
    await reads.list('n2');
    expect(calls).toEqual(['n1', 'n2', 'n1', 'n2']);
    fail = true;
    t = 40_000;
    await expect(reads.list('n1')).rejects.toThrow('offline');
    fail = false;
    await reads.list('n1');
    expect(calls.filter((c) => c === 'n1')).toHaveLength(4);
    reads.close();
  });

  it('tells only the listeners of the machine that changed', () => {
    let heard = 0;
    const off = onGrantsChanged('n1', () => heard++);
    grantsChanged('n2');
    grantsChanged('n1');
    off();
    grantsChanged('n1');
    expect(heard).toBe(1);
  });

  it('a change of every machine\'s grants (the link came back, t-3816) tells every listener and drops every read', async () => {
    let heard = 0;
    const off = onGrantsChanged('n1', () => heard++);
    const calls: string[] = [];
    const reads = new GrantReads(async (m) => { calls.push(m); return []; }, () => 0);
    await reads.list('n1');
    await reads.list('n2');
    grantsChanged();
    expect(heard).toBe(1);
    await reads.list('n1');
    await reads.list('n2');
    expect(calls).toEqual(['n1', 'n2', 'n1', 'n2']);
    off();
    reads.close();
  });
});
