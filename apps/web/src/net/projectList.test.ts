import { beforeEach, describe, expect, it } from 'vitest';
import type { AgentTileModel } from '../model';
import {
  MAX_FOLDERS, MAX_PROJECTS, STORAGE_KEY, addProject, isProjectRemoved, isQuietProject, mergeProjectLists, pinProject, projectIdOk, projectListSnapshot, projectListValue, readProjectList,
  putBackProject, removeProject, resetProjectList, restoreProject, runningInProject, type ProjectEntry, type ProjectList,
} from './projectList';
import { sidebarProjects } from './sidebarProjects';

class Memory {
  m = new Map<string, string>();
  getItem(k: string) { return this.m.get(k) ?? null; }
  setItem(k: string, v: string) { this.m.set(k, v); }
  removeItem(k: string) { this.m.delete(k); }
}
const entry = (at: number, extra: Partial<ProjectEntry> = {}): ProjectEntry => ({ name: 'p', folders: [], pinned: false, at, ...extra });

describe('ADR-0157 the person\'s project list', () => {
  let kv: Memory;
  beforeEach(() => { kv = new Memory(); resetProjectList(); });

  it('adds, pins and removes a project, and keeps it in this browser in the ADR\'s format', () => {
    addProject('p-1', 'auth-service', { node: 'laptop', path: '/home/a/auth' }, true, kv, 10);
    addProject('p-1', '', { node: 'build', path: '/srv/auth' }, undefined, kv, 20);
    let list = projectListSnapshot(kv);
    expect(list.get('p-1')).toEqual({ name: 'auth-service', pinned: true, at: 20, folders: [{ node: 'build', path: '/srv/auth' }, { node: 'laptop', path: '/home/a/auth' }] });
    expect(JSON.parse(kv.getItem(STORAGE_KEY)!)).toEqual({ 'agora-projects': 1, projects: { 'p-1': list.get('p-1') } });
    pinProject('p-1', false, '', kv, 30);
    removeProject('p-1', kv, 40);
    list = projectListSnapshot(kv);
    expect(list.get('p-1')).toEqual({ name: '', folders: [], pinned: false, at: 40, removed: true });
    expect(JSON.parse(kv.getItem(STORAGE_KEY)!).projects['p-1']).toEqual({ removed: true, at: 40 });
    // Adding it again takes the mark away; its old folders and pin do not come back.
    addProject('p-1', 'auth', { node: 'laptop', path: '/home/a/auth' }, undefined, kv, 50);
    expect(projectListSnapshot(kv).get('p-1')).toEqual({ name: 'auth', folders: [{ node: 'laptop', path: '/home/a/auth' }], pinned: false, at: 50 });
  });

  it('keeps a pinned list and its Undo under the new id of a moved repository', () => {
    const old = 'github.com/ersinkoc/Agora.git#root';
    const current = 'github.com/agorawing/agora#root';
    const anotherRoot = 'github.com/ersinkoc/agora#another';
    const saved = entry(10, { name: 'Kept name', pinned: true, folders: [{ node: 'n', path: '/old' }] });
    const text = JSON.stringify(projectListValue(new Map([[old, saved], [anotherRoot, entry(5)]])));
    kv.setItem(STORAGE_KEY, text);

    const before = projectListSnapshot(kv).get(current);
    expect(before).toEqual(saved);
    expect(kv.getItem(STORAGE_KEY)).toBe(text);
    expect(projectListSnapshot(kv).get('github.com/agorawing/agora#another')).toEqual(entry(5));
    removeProject(old, kv, 20);
    expect(isProjectRemoved(projectListSnapshot(kv), current)).toBe(true);
    restoreProject(current, before, kv, 30);
    expect(projectListSnapshot(kv).get(current)).toEqual({ ...saved, at: 30 });
    addProject(old, '', { node: 'n', path: '/new' }, undefined, kv, 40);
    pinProject(old, false, '', kv, 50);
    expect(projectListSnapshot(kv).get(current)).toMatchObject({
      name: 'Kept name', folders: [{ node: 'n', path: '/new' }, { node: 'n', path: '/old' }], pinned: false, at: 50,
    });
    expect(Object.keys(JSON.parse(kv.getItem(STORAGE_KEY)!).projects)).not.toContain(old);
  });

  it('prefers the canonical row in one saved list and merges newer changes between devices', () => {
    const old = 'github.com/ersinkoc/agora#root';
    const current = 'github.com/agorawing/agora#root';
    const kept = entry(10, { pinned: true });
    const removed = entry(20, { removed: true });
    const read = readProjectList(JSON.stringify(projectListValue(new Map([[current, kept], [old, removed]]))));
    if (!read.ok) throw new Error('read');
    expect([...read.list.projects]).toEqual([[current, kept]]);
    expect([...mergeProjectLists(new Map([[current, kept]]), new Map([[old, removed]]))]).toEqual([[current, removed]]);
  });

  it('refuses folder paths with hidden characters', () => {
    addProject('plain', 'Plain', { node: 'n', path: '/home/a/plain' }, undefined, kv, 10);
    addProject('hidden', 'Hidden', { node: 'n', path: '/home/a/\u{200b}hidden' }, undefined, kv, 20);
    expect(projectListSnapshot(kv).get('plain')?.folders).toEqual([{ node: 'n', path: '/home/a/plain' }]);
    expect(projectListSnapshot(kv).get('hidden')).toBeUndefined();
    const read = readProjectList(JSON.stringify({ 'agora-projects': 1, projects: { kept: { name: 'Kept', folders: [{ node: 'n', path: '/bad\u{202e}' }], at: 30 } } }));
    if (!read.ok) throw new Error('read');
    expect(read.list.projects.get('kept')?.folders).toEqual([]);
  });

  it('refuses hidden characters in project ids', () => {
    for (const id of ['bad\u200bid', 'bad\u202eid', 'bad\u2028id', 'bad\u2029id']) {
      expect(projectIdOk(id), JSON.stringify(id)).toBe(false);
    }
    const value = JSON.stringify({ 'agora-projects': 1, projects: {
      plain: { name: 'Plain', at: 1 },
      'bad\u200bid': { name: 'Zero width', at: 2 },
      'bad\u2028id': { name: 'Line separator', at: 3 },
    } });
    const read = readProjectList(value);
    expect(read.ok).toBe(true);
    if (!read.ok) return;
    expect([...read.list.projects.keys()]).toEqual(['plain']);
  });

  it('checks every entry again on read and keeps what it does not know', () => {
    const value = JSON.stringify({ 'agora-projects': 1, later: { x: 1 }, projects: {
      ok: { name: ' a‮b\u0007 ', folders: [{ node: 'n', path: '/x' }, { node: 'n', path: '/x' }, { node: '', path: '/y' }, { node: 'n', path: 'bad\nline' }, { node: 'n', path: 'x'.repeat(4097) }], pinned: 'yes', at: -5, colour: 'teal' },
      'bad\u0007id': { name: 'x', at: 1 },
      'folder:n:/home/a/My Docs': { name: 'docs', at: 2 },
      gone: { removed: true, at: 7, note: 1 },
      junk: 3,
    } });
    const read = readProjectList(value);
    expect(read.ok).toBe(true);
    if (!read.ok) return;
    expect([...read.list.projects.keys()]).toEqual(['ok', 'folder:n:/home/a/My Docs', 'gone']);
    const ok = read.list.projects.get('ok')!;
    expect([ok.name, ok.folders, ok.pinned, ok.at, ok.extra]).toEqual(['a b', [{ node: 'n', path: '/x' }], false, 0, { colour: 'teal' }]);
    expect(projectListValue(read.list.projects, read.list.extra)).toEqual({ 'agora-projects': 1, later: { x: 1 }, projects: {
      gone: { note: 1, removed: true, at: 7 },
      'folder:n:/home/a/My Docs': { name: 'docs', folders: [], pinned: false, at: 2 },
      ok: { colour: 'teal', name: 'a b', folders: [{ node: 'n', path: '/x' }], pinned: false, at: 0 },
    } });
    expect(readProjectList(JSON.stringify({ 'agora-projects': 2, projects: {} }))).toEqual({ ok: false, newer: true });
    for (const v of ['', 'not json', '[]', '{"agora-projects":"1"}', null]) expect(readProjectList(v)).toEqual({ ok: true, list: { projects: new Map() } });
  });

  it('keeps at most eight folders and five hundred entries, the oldest marks going first', () => {
    for (let i = 0; i < MAX_FOLDERS + 2; i++) addProject('p', 'p', { node: 'n', path: `/f${i}` }, undefined, kv, i + 1);
    expect(projectListSnapshot(kv).get('p')?.folders.map((f) => f.path)).toEqual(['/f9', '/f8', '/f7', '/f6', '/f5', '/f4', '/f3', '/f2']);
    const many: Record<string, unknown> = {};
    for (let i = 0; i < MAX_PROJECTS; i++) many[`p${i}`] = { name: 'x', at: 1000 + i };
    many.mark1 = { removed: true, at: 5000 };
    many.mark2 = { removed: true, at: 6000 };
    const read = readProjectList(JSON.stringify({ 'agora-projects': 1, projects: many }));
    if (!read.ok) throw new Error('read');
    expect(read.list.projects.size).toBe(MAX_PROJECTS);
    expect([read.list.projects.has('mark1'), read.list.projects.has('mark2'), read.list.projects.has('p0')]).toEqual([false, false, true]);
  });

  it('merges by project, the later time winning, the hub\'s on a tie, no time past the limit', () => {
    const local = new Map([['a', entry(10, { name: 'mine' })], ['b', entry(30, { name: 'mine' })], ['c', entry(99_999, { name: 'future' })]]);
    const remote = new Map([['a', entry(20, { removed: true, name: '' })], ['b', entry(30, { name: 'hub' })], ['d', entry(5, { name: 'hub only' })]]);
    const merged = mergeProjectLists(local, remote, 1000);
    expect([...merged].map(([id, e]) => [id, e.name, e.removed ?? false, e.at])).toEqual([
      ['a', '', true, 20], ['b', 'hub', false, 30], ['c', 'future', false, 1000], ['d', 'hub only', false, 5],
    ]);
  });

  it('undoes the removal of a project no agent runs in with the name the window gave it, since nothing else names it (t-10945)', () => {
    restoreProject('p-5', undefined, kv, 70, 'docs');
    expect(projectListSnapshot(kv).get('p-5')).toEqual({ name: 'docs', folders: [], pinned: false, at: 70 });
    // Without a name it is as before: the one its agents give it.
    restoreProject('p-6', undefined, kv, 71);
    expect(projectListSnapshot(kv).get('p-6')).toEqual({ name: '', folders: [], pinned: false, at: 71 });
  });

  it('undoes the removal of a project only shown for its agents with an entry newer than the mark, so a mark the hub already has does not come back (t-5494)', () => {
    removeProject('p-3', kv, 40);
    const hub = projectListSnapshot(kv); // the mark reached the hub
    restoreProject('p-3', undefined, kv, 50);
    expect(projectListSnapshot(kv).get('p-3')).toEqual({ name: '', folders: [], pinned: false, at: 50 });
    expect(mergeProjectLists(projectListSnapshot(kv), hub).get('p-3')?.removed).toBeUndefined();
    // An entry the person kept comes back as it was.
    addProject('p-4', 'docs', { node: 'laptop', path: '/home/a/docs' }, true, kv, 60);
    const before = projectListSnapshot(kv).get('p-4');
    removeProject('p-4', kv, 70);
    restoreProject('p-4', before, kv, 80);
    expect(projectListSnapshot(kv).get('p-4')).toEqual({ ...before, at: 80 });
  });

  it('puts a removed project back as an entry newer than the mark, so the hub\'s copy of the mark does not bring the removal back (t-5494)', () => {
    removeProject('p-1', kv, 40);
    const hub = projectListSnapshot(kv);
    putBackProject('p-1', 'auth-service', kv, 50);
    expect(projectListSnapshot(kv).get('p-1')).toEqual({ name: 'auth-service', folders: [], pinned: false, at: 50 });
    const merged = mergeProjectLists(projectListSnapshot(kv), hub);
    expect(merged.get('p-1')?.removed).toBeUndefined();
    // A project in the list is left as it is.
    addProject('p-2', 'docs', { node: 'laptop', path: '/home/a/docs' }, true, kv, 60);
    putBackProject('p-2', 'other', kv, 70);
    expect(projectListSnapshot(kv).get('p-2')).toMatchObject({ name: 'docs', pinned: true, at: 60 });
  });
});

describe('the left list by project', () => {
  const agent = (id: string, projectId: string | undefined, startedMs: number, extra: Partial<AgentTileModel> = {}): AgentTileModel =>
    ({ id: `m/${id}`, name: id, accent: '', machine: 'm', machineId: 'm', workspace: `/w/${projectId ?? id}`, state: 'idle', preview: '', startedMs, ...(projectId ? { projectId, project: projectId } : {}), ...extra });

  it('keeps projects by name and agents by start across status changes and shuffled snapshots', () => {
    const fleet = [agent('z', 'zeta', 40), agent('b', 'alpha', 20), agent('a', 'alpha', 10)];
    for (const snapshot of [fleet, [...fleet].reverse().map(a => ({ ...a, state: a.name === 'b' ? 'working' as const : 'idle' as const }))]) {
      const rows = sidebarProjects(snapshot, new Map(), '', true);
      expect(rows.recent.map(p => [p.key, p.agents.map(a => a.name)])).toEqual([['alpha', ['a', 'b']], ['zeta', ['z']]]);
    }
  });

  it('shows kept projects without agents, pinned ones first by name, then the running ones by newest start; a removed project\'s agents go to Other', () => {
    const list = new Map<string, ProjectEntry>([
      ['docs', entry(50, { name: 'docs-site' })],
      ['web', entry(10, { name: 'web-shop', pinned: true })],
      ['auth', entry(20, { name: 'auth-service', pinned: true })],
      ['gone', entry(60, { removed: true, name: '' })],
      ['gone-empty', entry(70, { removed: true, name: '' })],
    ]);
    const fleet = [agent('a1', 'auth', 5), agent('a2', 'parser', 100), agent('a3', 'web', 1), agent('a4', 'gone', 3), agent('a5', undefined, 40)];
    const rows = sidebarProjects(fleet, list);
    expect(rows.pinned.map((p) => [p.name, p.agents.map((a) => a.name)])).toEqual([['auth-service', ['a1']], ['web-shop', ['a3']]]);
    expect(rows.recent.map((p) => [p.name, p.kept])).toEqual([['parser', false], ['a5', false], ['docs-site', true]]);
    expect(rows.other.map((a) => a.name)).toEqual(['a4']);
  });

  // Round 3 close audit, gap 9 (t-4362): a project whose agents all stopped, or that has none, came above the ones whose agents run.
  it('lists the projects with a running agent first, then the others, each part by its newest start', () => {
    const list = new Map([['docs', entry(90, { name: 'docs-site' })]]);
    const fleet = [
      agent('w1', 'web', 80, { closed: true, interrupted: { resumable: true } } as Partial<AgentTileModel>),
      agent('a1', 'api', 70, { closed: true }),
      agent('s1', 'shop', 20),
      agent('s2', 'shop', 85, { closed: true }),
      agent('p1', 'parser', 30, { state: 'working' }),
    ];
    expect(sidebarProjects(fleet, list).recent.map((p) => p.key)).toEqual(['shop', 'parser', 'docs', 'web', 'api']);
  });

  it('a state change never moves a row; the search keeps a project by its name whole, or only the agents that match', () => {
    const list = new Map([['docs', entry(50, { name: 'docs-site' })]]);
    const fleet = [agent('alpha', 'auth', 5), agent('beta', 'auth', 6), agent('gamma', 'web', 7)];
    const before = sidebarProjects(fleet, list).recent.map((p) => p.key);
    const after = sidebarProjects(fleet.map((a) => ({ ...a, state: 'working' as const, since: 99_999 })), list).recent.map((p) => p.key);
    expect(after).toEqual(before);
    expect(before).toEqual(['web', 'auth', 'docs']);
    expect(sidebarProjects(fleet, list, 'DOCS').recent.map((p) => [p.key, p.agents.length])).toEqual([['docs', 0]]);
    expect(sidebarProjects(fleet, list, 'beta').recent.map((p) => [p.key, p.agents.map((a) => a.name)])).toEqual([['auth', ['beta']]]);
    expect(sidebarProjects(fleet, list, 'nothing')).toEqual({ pinned: [], recent: [], other: [] });
    // A project kept by a name of its own: the name finds it with all its agents.
    const named = new Map([['auth', entry(1, { name: 'auth-service' })]]);
    expect(sidebarProjects(fleet, named, 'service').recent.map((p) => [p.key, p.agents.map((a) => a.name)])).toEqual([['auth', ['alpha', 'beta']]]);
  });

  it('counts running agents and detects non-quiet boards/agents across case/.git variants', () => {
    expect(runningInProject([{ projectId: 'github.com/Org/Repo.git#1', closed: false }])('github.com/org/repo#1')).toBe(1);
    expect(isQuietProject('github.com/org/repo#1', [{ projectId: 'github.com/Org/Repo.git#1', closed: false }], [], new Set())).toBe(false);
    expect(isQuietProject(
      'github.com/org/repo#1',
      [],
      [{ projectId: 'github.com/Org/Repo.git#1', tasks: [{ status: 'open' }], folders: [] }],
      new Set(),
    )).toBe(false);
  });

  it('detects removed projects across folded remote case in isProjectRemoved', () => {
    const list: ProjectList = new Map([
      ['github.com/Acme/Repo#root', { name: 'repo', folders: [], pinned: false, at: 1, removed: true }],
      ['github.com/Acme/Active#root', { name: 'active', folders: [], pinned: false, at: 1, removed: false }],
    ]);
    expect(isProjectRemoved(list, 'github.com/acme/repo#root')).toBe(true);
    expect(isProjectRemoved(list, 'github.com/acme/active#root')).toBe(false);
    expect(isProjectRemoved(list, 'github.com/acme/other#root')).toBe(false);
  });

  it('shows a saved pin and removal alongside agents on a machine that still uses the former id', () => {
    const former = 'github.com/ersinkoc/agora#root';
    const current = 'github.com/agorawing/agora#root';
    const anotherRoot = 'github.com/ersinkoc/agora#another';
    const live = [agent('older-machine', former, 10), agent('unrelated', anotherRoot, 20)];
    const pinned = new Map([[current, entry(5, { name: 'Saved name', pinned: true })]]);
    const rows = sidebarProjects(live, pinned);
    expect(rows.pinned).toMatchObject([{ key: current, name: 'Saved name', agents: [live[0]] }]);
    expect(rows.recent).toMatchObject([{ agents: [live[1]] }]);
    expect(runningInProject(live)(current)).toBe(1);

    const removed = new Map([[current, entry(15, { removed: true })]]);
    const hidden = sidebarProjects(live, removed);
    expect(hidden.other).toEqual([live[0]]);
    expect(hidden.recent).toMatchObject([{ agents: [live[1]] }]);
  });

  it('merges pinned/kept list entry and hides removed project in sidebarProjects across folded remote case', () => {
    const agents = [
      agent('n1/a1', 'github.com/acme/repo#root', 10, { name: 'a1', machine: 'box', workspace: '/work/repo', closed: false }),
    ];
    const pinnedList: ProjectList = new Map([
      ['github.com/Acme/Repo#root', { name: 'Custom Name', folders: [], pinned: true, at: 5 }],
    ]);
    const pinnedRes = sidebarProjects(agents, pinnedList);
    expect(pinnedRes.pinned).toHaveLength(1);
    expect(pinnedRes.pinned[0]?.name).toBe('Custom Name');
    expect(pinnedRes.pinned[0]?.agents).toHaveLength(1);
    expect(pinnedRes.recent).toHaveLength(0);

    const removedList: ProjectList = new Map([
      ['github.com/Acme/Repo#root', { name: '', folders: [], pinned: false, at: 5, removed: true }],
    ]);
    const removedRes = sidebarProjects(agents, removedList);
    expect(removedRes.pinned).toHaveLength(0);
    expect(removedRes.recent).toHaveLength(0);
    expect(removedRes.other).toHaveLength(1);
  });

  it('deduplicates folded-case project ids across mutations and mergeProjectLists', () => {
    resetProjectList();
    const kv = new Memory();
    addProject('github.com/Acme/Repo#root', 'Repo', { node: 'n1', path: '/w1' }, false, kv, 100);
    pinProject('github.com/acme/repo#root', true, 'Repo', kv, 200);
    expect(projectListSnapshot(kv).size).toBe(1);

    removeProject('github.com/acme/repo#root', kv, 300);
    expect(projectListSnapshot(kv).size).toBe(1);
    expect([...projectListSnapshot(kv).values()][0]?.removed).toBe(true);

    putBackProject('github.com/Acme/Repo#root', 'Repo', kv, 400);
    expect(projectListSnapshot(kv).size).toBe(1);
    expect([...projectListSnapshot(kv).values()][0]?.removed).toBeFalsy();

    const local: ProjectList = new Map([
      ['github.com/Acme/Repo#root', { name: 'Repo', folders: [], pinned: true, at: 100 }],
    ]);
    const remote: ProjectList = new Map([
      ['github.com/acme/repo#root', { name: '', folders: [], pinned: false, at: 200, removed: true }],
    ]);
    const merged = mergeProjectLists(local, remote);
    expect(merged.size).toBe(1);
    expect([...merged.values()][0]?.removed).toBe(true);
  });
});
