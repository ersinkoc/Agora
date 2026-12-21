import { readFileSync } from 'node:fs';
import { describe, expect, it, vi } from 'vitest';
import { GrantReads, extendable, foldProjectId, grantsChanged, lostOnReturn, machineReturned, minutesLeft, onGrantsChanged, ownLost, sameProject, shownCommands, stillLost, typingGrantFor, type ListedGrant } from './typingGrant';

const NOW = 1_000_000;
const MIN = 60_000;

describe('the live typing grant of an agent (t-3728)', () => {
  it('finds a grant for this agent, its project or its machine that covers typing and has not ended', () => {
    expect(typingGrantFor([{ grantId: 'g1', scope: 'agent:a1', commands: ['terminal.input'], expiresAtMs: NOW + 52 * MIN }], 'agent:a1', 'p-9', NOW))
      .toEqual({ id: 'g1', reach: 'agent', expiresAtMs: NOW + 52 * MIN, scope: 'agent:a1', commands: ['terminal.input'], signer: '' });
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

  it('prefers a grant this person\'s own devices signed over a longer one a member signed (t-3777)', () => {
    const grants = [
      { grantId: 'member', scope: 'project:p-9', commands: ['terminal.input'], expiresAtMs: NOW + 60 * MIN, signerDeviceId: 'eda-laptop' },
      { grantId: 'mine', scope: 'agent:a1', commands: ['terminal.input'], expiresAtMs: NOW + 5 * MIN, signerDeviceId: 'phone' },
    ];
    expect(typingGrantFor(grants, 'agent:a1', 'p-9', NOW, new Set(['phone']))).toMatchObject({ id: 'mine', signer: 'phone' });
    // Only a member's grant: it is shown (End is the owner's to use), named by its signer.
    expect(typingGrantFor(grants.slice(0, 1), 'agent:a1', 'p-9', NOW, new Set(['phone']))).toMatchObject({ id: 'member', signer: 'eda-laptop' });
    // With no devices known, the longest as before.
    expect(typingGrantFor(grants, 'agent:a1', 'p-9', NOW)?.id).toBe('member');
  });

  it('reads a 64-bit end and a project id in another case', () => {
    const long = { toNumber: () => NOW + 10 * MIN };
    expect(typingGrantFor([{ grantId: 'g', scope: 'project:github.com/Acme/Shop#r', commands: ['terminal.input'], expiresAtMs: long }],
      'agent:a1', 'github.com/acme/shop#r', NOW)).toEqual({ id: 'g', reach: 'project', expiresAtMs: NOW + 10 * MIN, scope: 'project:github.com/Acme/Shop#r',
      commands: ['terminal.input'], signer: '' });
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

  it('reads a repository that moved as one project (ADR-0189): a grant signed under the old name covers the new one, and the other way', () => {
    const g = (scope: string) => [{ grantId: 'g', scope, commands: ['terminal.input'], expiresAtMs: NOW + MIN }];
    expect(typingGrantFor(g('project:github.com/ersinkoc/agora#r'), 'agent:a1', 'github.com/agorawing/agora#r', NOW)?.reach).toBe('project');
    expect(typingGrantFor(g('project:github.com/agorawing/agora#r'), 'agent:a1', 'github.com/ErsinKoc/Agora.git#r', NOW)?.reach).toBe('project');
    // Another root commit is another repository, even at the old name.
    expect(typingGrantFor(g('project:github.com/ersinkoc/agora#other'), 'agent:a1', 'github.com/agorawing/agora#r', NOW)).toBeUndefined();
    expect(sameProject('github.com/ersinkoc/agora#r', 'github.com/agorawing/agora#r')).toBe(true);
    expect(sameProject('github.com/ersinkoc/agora#r', 'github.com/agorawing/other#r')).toBe(false);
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

describe('the typing grants a machine lost while it was away (t-3818, ADR-0041 Amendment B, C)', () => {
  const g = (id: string, scope: string, commands: string[], minutes: number, signer = 'web-me'): ListedGrant =>
    ({ grantId: id, scope, commands, expiresAtMs: NOW + minutes * MIN, signerDeviceId: signer });

  it('offers the typing grants back only when every grant still running is gone (a restart ends them all)', () => {
    const before = [g('g1', 'agent:a1', ['terminal.input'], 30), g('g2', 'project:p-9', ['terminal.input', 'agent.prompt'], 90),
      g('g3', 'node', ['agent.stop'], 20), g('g4', 'node', ['terminal.*'], 20), g('old', 'agent:a2', ['terminal.input'], -1),
      { grantId: 'helper', scope: 'agent:a1', commands: ['mesh.agent_start'], expiresAtMs: 0 }];
    expect(lostOnReturn(before, [], NOW)).toEqual([
      { scope: 'agent:a1', commands: ['terminal.input'], expiresAtMs: NOW + 30 * MIN, reach: 'agent', signer: 'web-me' },
      { scope: 'project:p-9', commands: ['terminal.input', 'agent.prompt'], expiresAtMs: NOW + 90 * MIN, reach: 'project', signer: 'web-me' },
    ]);
    // One still there: the others were ended by someone (End, another window), not by a restart.
    expect(lostOnReturn(before, [g('g3', 'node', ['agent.stop'], 20)], NOW)).toEqual([]);
    // A helper grant left over says nothing of a restart.
    expect(lostOnReturn(before, [before[5]!], NOW)).toHaveLength(2);
    // Less than a minute left is not worth asking about; nothing running before, nothing to offer.
    expect(lostOnReturn([g('g1', 'agent:a1', ['terminal.input'], 0.5)], [], NOW)).toEqual([]);
    expect(lostOnReturn([], [], NOW)).toEqual([]);
  });

  it('is still lost until a grant of the same scope and commands lasts about as long; only the person\'s own devices\' are offered', () => {
    const lost = lostOnReturn([g('g1', 'project:p-9', ['terminal.input', 'agent.prompt'], 60)], [], NOW)[0]!;
    expect(stillLost(lost, [])).toBe(true);
    expect(stillLost(lost, [g('n1', 'project:p-9', ['agent.prompt', 'terminal.input'], 59.5)])).toBe(false);
    expect(stillLost(lost, [g('n1', 'project:p-9', ['terminal.input'], 60)])).toBe(true);
    expect(stillLost(lost, [g('n1', 'project:p-9', ['terminal.input', 'agent.prompt'], 30)])).toBe(true);
    const mine = { ...lost, signer: 'web-me' };
    const theirs = { ...lost, signer: 'web-member' };
    const nobody = { ...lost, signer: '' };
    const any = (_m: string, g: { commands: readonly string[] }) => g.commands;
    expect(ownLost([{ machine: 'n1', lost: [theirs, nobody] }, { machine: 'n2', lost: [theirs, mine] }], new Set(['web-me', '']), any)).toEqual({ machine: 'n2', lost: [mine] });
    expect(ownLost([{ machine: 'n1', lost: [theirs] }], new Set(['web-me']), any)).toBeUndefined();
    // t-5452: of the person's own devices' grants, only one this device signed itself, exactly so, is offered: a grant the hub lists under
    // one of the person's device ids that this device never signed is not, and the next machine's is then the card's.
    const here = (machine: string, g: { scope: string; commands: readonly string[] }) => (machine === 'n2' && g.scope === 'project:p-9' ? g.commands : undefined);
    expect(ownLost([{ machine: 'n1', lost: [mine] }, { machine: 'n2', lost: [mine] }], new Set(['web-me']), here)).toEqual({ machine: 'n2', lost: [mine] });
    expect(ownLost([{ machine: 'n1', lost: [mine] }], new Set(['web-me']), () => undefined)).toBeUndefined();
    // agent-205's F1: the card signs again the commands this device signed, not the ones the machine lists (the typing class spelled
    // out, `agent.prompt` among it, which signed by name would also reach chat agents).
    const listedWide = { ...mine, commands: ['terminal.input', 'agent.prompt', 'task.dispatch', 'agent.attach'] };
    expect(ownLost([{ machine: 'n1', lost: [listedWide] }], new Set(['web-me']), () => ['terminal.input'])).toEqual({ machine: 'n1', lost: [{ ...listedWide, commands: ['terminal.input'] }] });
    // Once given again, the machine lists it spelled out: not still lost, so not signed twice.
    const narrow = { ...listedWide, commands: ['terminal.input'] };
    expect(stillLost(narrow, [g('n9', 'project:p-9', ['terminal.input', 'agent.prompt', 'task.dispatch', 'agent.attach'], 60)])).toBe(false);
    expect(stillLost(narrow, [g('n9', 'project:p-9', ['terminal.input', 'agent.prompt'], 60)])).toBe(true);
  });

  it('compares the list before the return with the first read after it, once, and reads a machine no pane shows', async () => {
    let listed: ListedGrant[] = [g('g1', 'agent:a1', ['terminal.input'], 30)];
    const calls: string[] = [];
    const reads = new GrantReads(async (m) => { calls.push(m); return listed; }, () => NOW);
    const heard: [string, number][] = [];
    reads.onLost((m, lost) => heard.push([m, lost.length]));
    await reads.list('n1');
    // A machine never read is not compared: nothing was known of it.
    listed = [];
    machineReturned('n2');
    machineReturned('n1');
    await Promise.resolve();
    await new Promise((r) => setTimeout(r, 0));
    expect(calls).toEqual(['n1', 'n1']);
    expect(heard).toEqual([['n1', 1]]);
    // Once: the list after it is the new start; another return finds nothing more lost.
    machineReturned('n1');
    await new Promise((r) => setTimeout(r, 0));
    expect(heard).toEqual([['n1', 1]]);
    reads.close();
  });

  it('a read started before the return does not count, and a failed one leaves the comparison for the next', async () => {
    let answer: (l: ListedGrant[]) => void = () => {};
    let fail = false;
    let next: ListedGrant[] | undefined;
    const reads = new GrantReads((): Promise<readonly ListedGrant[]> => {
      if (fail) return Promise.reject(new Error('offline'));
      if (next) return Promise.resolve(next);
      return new Promise((r) => { answer = r; });
    }, () => NOW);
    const heard: number[] = [];
    reads.onLost((_m, lost) => heard.push(lost.length));
    next = [g('g1', 'agent:a1', ['terminal.input'], 30)];
    await reads.list('n1');
    // A read in flight from before the return (it may say what the machine held before)...
    next = undefined;
    grantsChanged('n1');
    const early = reads.list('n1');
    fail = true;
    machineReturned('n1');
    await new Promise((r) => setTimeout(r, 0));
    answer([g('g1', 'agent:a1', ['terminal.input'], 30)]);
    await early;
    expect(heard).toEqual([]);
    // ...then the machine's own answer, after a failed read.
    fail = false;
    next = [];
    grantsChanged('n1');
    await reads.list('n1');
    expect(heard).toEqual([1]);
    reads.close();
  });

  it('a read that answers after a newer one does not take its place (agora-ac\'s n1): a grant ended in between is not offered again', async () => {
    const answers: ((l: ListedGrant[]) => void)[] = [];
    let next: ListedGrant[] | undefined;
    const reads = new GrantReads((): Promise<readonly ListedGrant[]> => (next ? Promise.resolve(next) : new Promise((r) => { answers.push(r); })), () => NOW);
    const heard: number[] = [];
    reads.onLost((_m, lost) => heard.push(lost.length));
    const older = reads.list('n1');
    grantsChanged('n1');
    const newer = reads.list('n1');
    // The newer read (after End) answers first, the older one (from before it) last.
    answers[1]!([]);
    await newer;
    answers[0]!([g('g1', 'agent:a1', ['terminal.input'], 30)]);
    await older;
    next = [];
    machineReturned('n1');
    await new Promise((r) => setTimeout(r, 0));
    expect(heard).toEqual([]);
    reads.close();
  });
});

describe('the commands a machine lists a grant with (t-5452)', () => {
  it('spells out the typing class as the node does (SignedCommands::shown), and nothing for a grant without typing', () => {
    expect(shownCommands(['terminal.input'])).toEqual(['terminal.input', 'agent.prompt', 'task.dispatch', 'agent.attach']);
    expect(shownCommands(['agent.prompt', 'terminal.input'])).toEqual(['agent.prompt', 'terminal.input', 'task.dispatch', 'agent.attach']);
    expect(shownCommands(['terminal.*'])).toEqual(['terminal.*', 'agent.prompt', 'task.dispatch', 'agent.attach']);
    expect(shownCommands(['files.write'])).toEqual(['files.write']);
    expect(shownCommands([])).toEqual([]);
  });

  it('mirrors the node\'s rule as it is: a change to it in grants.rs breaks here, not silently in Extend and the restore card', () => {
    // signedHere (t-5452) matches a listed grant against what this device signed through this expansion; if the node's ever differs,
    // the offer disappears (safe, but silent). These are the node's lines the web's copy follows: change both together.
    const rust = readFileSync(new URL('../../../../crates/agora-node/src/grants.rs', import.meta.url), 'utf8').replace(/\r\n/g, '\n');
    const fn = (head: string) => {
      const at = rust.indexOf(head);
      expect(at, head).toBeGreaterThanOrEqual(0);
      return rust.slice(at, rust.indexOf('\n}\n', rust.indexOf('{', at)) + 2).replace(/\s+/g, ' ');
    };
    // ADR-0199 (t-11700): `agent.attach` joined the class.
    expect(rust).toContain('pub const TERMINAL_INPUT: [&str; 4] = [\n    "terminal.input",\n    "agent.prompt",\n    "task.dispatch",\n    "agent.attach",\n];');
    expect(fn('pub(crate) fn matches(pattern: &str, name: &str) -> bool {')).toBe(
      'pub(crate) fn matches(pattern: &str, name: &str) -> bool { match pattern.strip_suffix(\'*\') { Some(prefix) => name.starts_with(prefix), None => pattern == name, } }');
    expect(fn('fn covers(pattern: &str, name: &str, typing: bool) -> bool {')).toBe(
      'fn covers(pattern: &str, name: &str, typing: bool) -> bool { matches(pattern, name) || if typing { TERMINAL_INPUT.iter().any(|m| matches(pattern, m)) } else { name == BOUND_PROMPT && matches(pattern, "agent.prompt") } }');
    const shown = rust.slice(rust.indexOf('    pub fn shown(&self) -> Vec<String> {'), rust.indexOf('\n    }\n', rust.indexOf('    pub fn shown(&self)')) + 6).replace(/\s+/g, ' ').trim();
    expect(shown).toBe('pub fn shown(&self) -> Vec<String> { let mut out = self.0.clone(); if TERMINAL_INPUT.iter().any(|m| self.requires_as(m, true)) { for m in TERMINAL_INPUT { if !self.0.iter().any(|p| matches(p, m)) { out.push(m.to_string()); } } } out }');
    expect(rust).toContain('commands: SignedCommands(x.info.commands.clone()).shown(),');
  });
});

describe('the project-id modules', () => {
  it('form no import cycle: projectIds folds spelling through projectSpelling, never through typingGrant (t-11601)', () => {
    const ids = readFileSync('src/net/projectIds.ts', 'utf8');
    const spelling = readFileSync('src/net/projectSpelling.ts', 'utf8');
    expect(ids).not.toMatch(/from '\.\.\/terminal\/typingGrant'/);
    expect(spelling).not.toMatch(/^import /m);
  });

  it('reads the move table whichever of them loads first', async () => {
    vi.resetModules();
    const ids = await import('../net/projectIds');
    const grant = await import('./typingGrant');
    expect(ids.foldProjectId('github.com/ersinkoc/agora#r')).toBe('github.com/agorawing/agora#r');
    expect(grant.sameProject('github.com/ersinkoc/agora#r', 'github.com/agorawing/agora#r')).toBe(true);
  });
});
