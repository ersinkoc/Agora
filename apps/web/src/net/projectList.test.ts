import { beforeEach, describe, expect, it } from 'vitest';
import type { AgentTileModel } from '../model';
import {
  MAX_FOLDERS, MAX_PROJECTS, STORAGE_KEY, addProject, mergeProjectLists, pinProject, projectIdOk, projectListSnapshot, projectListValue, readProjectList,
  putBackProject, removeProject, resetProjectList, restoreProject, type ProjectEntry,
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
});
