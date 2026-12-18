import { beforeEach, describe, expect, it } from 'vitest';
import { MAX_REMEMBERED, STORAGE_KEY, placesOf, plusPlan, readStarts, rememberProjectStart, usualStartOf, type UsualStart } from './projectStart';

class Memory {
  m = new Map<string, string>();
  getItem(k: string) { return this.m.get(k) ?? null; }
  setItem(k: string, v: string) { this.m.set(k, v); }
}

describe('docs/ux/sidebar-projects.md: the project\'s usual agent', () => {
  let kv: Memory;
  beforeEach(() => { kv = new Memory(); });

  it('remembers the last start in a project on this device, the newest replacing the older', () => {
    expect(usualStartOf('p', kv)).toBeUndefined();
    rememberProjectStart('p', { node: 'laptop', kind: 'claude-code', path: '/home/a/web' }, kv, 10);
    rememberProjectStart('p', { node: 'build', kind: 'codex', path: '/srv/web' }, kv, 20);
    expect(usualStartOf('p', kv)).toEqual({ node: 'build', kind: 'codex', path: '/srv/web', at: 20 });
    expect(JSON.parse(kv.getItem(STORAGE_KEY)!)).toEqual({ p: { node: 'build', kind: 'codex', path: '/srv/web', at: 20 } });
  });

  it('finds a usual start under the old project id and writes the next start under the new id', () => {
    const old = 'github.com/ersinkoc/Agora.git#root';
    const current = 'github.com/agorawing/agora#root';
    const kept = { node: 'laptop', kind: 'codex', path: '/repo', at: 10 };
    kv.setItem(STORAGE_KEY, JSON.stringify({ [old]: kept }));
    expect(readStarts(kv.getItem(STORAGE_KEY)).get(current)).toEqual(kept);
    expect(usualStartOf(current, kv)).toEqual(kept);
    expect(usualStartOf(current.replace('#root', '#other'), kv)).toBeUndefined();
    rememberProjectStart(old, { node: 'mac', kind: 'codex', path: '/new' }, kv, 20);
    expect(JSON.parse(kv.getItem(STORAGE_KEY)!)).toEqual({ [current]: { node: 'mac', kind: 'codex', path: '/new', at: 20 } });
  });

  it('keeps at most the newest projects', () => {
    for (let i = 0; i < MAX_REMEMBERED + 5; i++) rememberProjectStart(`p${i}`, { node: 'n', kind: 'codex', path: '/x' }, kv, i + 1);
    const all = readStarts(kv.getItem(STORAGE_KEY));
    expect(all.size).toBe(MAX_REMEMBERED);
    expect(all.has('p0')).toBe(false);
    expect(all.has(`p${MAX_REMEMBERED + 4}`)).toBe(true);
  });

  it('reads back only what it could have written: a kind that is not a plain token, a line break or an empty field is nothing', () => {
    const bad = {
      a: { node: 'n', kind: 'Claude Code', path: '/x' },
      b: { node: 'n\nm', kind: 'codex', path: '/x' },
      c: { node: 'n', kind: 'codex', path: '' },
      d: 'codex',
      'e\n': { node: 'n', kind: 'codex', path: '/x' },
      f: { node: 'n\u2028m', kind: 'codex', path: '/x' },
      g: { node: 'n', kind: 'codex', path: '/x\u2029y' },
      ok: { node: 'n', kind: 'codex', path: '/x', at: 'soon' },
    };
    expect([...readStarts(JSON.stringify(bad))]).toEqual([['ok', { node: 'n', kind: 'codex', path: '/x', at: 0 }]]);
    expect(readStarts('not json').size).toBe(0);
    expect(readStarts('[1]').size).toBe(0);
    rememberProjectStart('p', { node: 'n', kind: 'Not a kind', path: '/x' }, kv, 1);
    expect(kv.getItem(STORAGE_KEY)).toBeNull();
  });
});

describe('docs/ux/sidebar-projects.md: what + does', () => {
  const usual = (node: string, kind = 'claude-code', path = `/home/${node}/web`): UsualStart => ({ node, kind, path, at: 1 });
  const known = [
    { node: 'laptop', projectId: 'p', path: '/home/a/web' },
    { node: 'build', projectId: 'p', path: '/srv/web' },
    { node: 'laptop', projectId: 'q', path: '/home/a/other' },
  ];
  const up = (...nodes: string[]) => (n: string) => nodes.includes(n);

  it('lists the project\'s machines once each, the machines\' own folders first', () => {
    expect(placesOf('p', known, [{ node: 'laptop', path: '/elsewhere' }, { node: 'mac', path: '/Users/a/web' }], usual('pi', 'codex', '/opt/web'))).toEqual([
      { node: 'laptop', path: '/home/a/web' },
      { node: 'build', path: '/srv/web' },
      { node: 'mac', path: '/Users/a/web' },
      { node: 'pi', path: '/opt/web' },
    ]);
    expect(placesOf('r', known, [])).toEqual([]);
  });

  it('starts the usual agent at once on its machine, in the folder that machine reports', () => {
    const places = placesOf('p', known, []);
    expect(plusPlan(places, usual('laptop'), up('laptop', 'build'))).toEqual({ act: 'start', node: 'laptop', kind: 'claude-code', path: '/home/a/web' });
    // A machine that reports no folder for it now: the folder the usual agent started in.
    expect(plusPlan([], usual('laptop', 'codex', '/home/a/web2'), up('laptop'))).toEqual({ act: 'start', node: 'laptop', kind: 'codex', path: '/home/a/web2' });
  });

  it('opens the start window the first time in a project, filled in with an online machine of it', () => {
    const places = placesOf('p', known, []);
    expect(plusPlan(places, undefined, up('build'))).toEqual({ act: 'window', node: 'build', path: '/srv/web' });
    expect(plusPlan([], undefined, up('laptop'))).toEqual({ act: 'window' });
  });

  it('uses another online machine of the project when the usual one is offline, and names the usual one', () => {
    const places = placesOf('p', known, []);
    expect(plusPlan(places, usual('build', 'codex'), up('laptop'))).toEqual({ act: 'start', node: 'laptop', kind: 'codex', path: '/home/a/web', instead: 'build' });
  });

  it('is off when every machine of the project is offline, naming the usual one (or the first)', () => {
    const places = placesOf('p', known, []);
    expect(plusPlan(places, usual('build'), up())).toEqual({ act: 'off', offline: 'build' });
    expect(plusPlan(places, undefined, up('mac'))).toEqual({ act: 'off', offline: 'laptop' });
  });

  it('includes known places whose projectId differs by case or .git suffix', () => {
    expect(placesOf(
      'github.com/org/repo#1',
      [{ node: 'n1', projectId: 'github.com/Org/Repo.git#1', path: '/repo' }],
      [],
    )).toEqual([{ node: 'n1', path: '/repo' }]);
  });

  it('reads and replaces usualStartOf across folded remote case', () => {
    const kv = new Memory();
    rememberProjectStart('github.com/Acme/Repo#root', { node: 'n1', kind: 'codex', path: '/work/repo' }, kv, 10);
    expect(usualStartOf('github.com/acme/repo#root', kv)).toEqual({
      node: 'n1',
      kind: 'codex',
      path: '/work/repo',
      at: 10,
    });
    expect(usualStartOf('github.com/acme/other#root', kv)).toBeUndefined();
    rememberProjectStart('github.com/acme/repo#root', { node: 'n2', kind: 'claude-code', path: '/srv/repo' }, kv, 20);
    expect(readStarts(kv.getItem(STORAGE_KEY)).size).toBe(1);
    expect(usualStartOf('github.com/Acme/Repo#root', kv)?.node).toBe('n2');
  });
});
