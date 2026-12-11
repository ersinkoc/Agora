import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { toHex } from './approval';
import { CLONE_KEEP_MS, CloneBoard, folderCreateMessage, hostOf, repoCloneMessage, repoName } from './repoClone';

// ADR-0171 (t-5890): the window signs the same bytes as the node checks (vectors shared with crates/agora-protocol and the node).
interface FolderCase { name: string; node_id: string; parent: string; folder: string; nonce: string; expires_at_ms: number; signed_hex: string }
interface CloneCase extends FolderCase { address: string; branch: string; submodules: boolean }
const folders = JSON.parse(readFileSync('../../schema/fixtures/signing/folder-create-v1.json', 'utf8')) as { cases: FolderCase[] };
const clones = JSON.parse(readFileSync('../../schema/fixtures/signing/repo-clone-v1.json', 'utf8')) as { cases: CloneCase[] };

describe('a new folder and a clone (ADR-0171)', () => {
  it('signs the same bytes as the node (folder-create-v1 and repo-clone-v1 vectors)', () => {
    expect(folders.cases.length).toBeGreaterThan(0);
    for (const c of folders.cases) expect(toHex(folderCreateMessage(c.node_id, c.parent, c.folder, c.nonce, c.expires_at_ms)), c.name).toBe(c.signed_hex);
    expect(clones.cases.length).toBeGreaterThan(0);
    for (const c of clones.cases) {
      const ask = { address: c.address, parent: c.parent, name: c.folder, branch: c.branch, submodules: c.submodules };
      expect(toHex(repoCloneMessage(c.node_id, ask, c.nonce, c.expires_at_ms)), c.name).toBe(c.signed_hex);
    }
  });

  it('names the folder and the host as the machine will', () => {
    expect(repoName('owner/repo')).toBe('repo');
    expect(repoName('https://github.com/o/app.git/')).toBe('app');
    expect(repoName('git@host:team/tool.git')).toBe('tool');
    expect(hostOf('https://github.com/o/r.git')).toBe('github.com');
    expect(hostOf('ssh://git@git.example.com:2222/o/r')).toBe('git.example.com');
    expect(hostOf('git@gitlab.com:o/r.git')).toBe('gitlab.com');
  });

  it('names the host of an IPv6 scp clone in an auth failure', () => {
    const b = new CloneBoard();
    b.started('laptop', 'cl-v6', '/w/repo');
    b.finished({ nodeId: 'laptop', cloneId: 'cl-v6', address: 'git@[::1]:owner/repo.git', errorCode: 'git.clone_auth', exitCode: 128 });
    expect(b.get('laptop', 'cl-v6')?.error?.params.host).toBe('[::1]');
  });

  it('keeps only the clones this window started, until each ends', () => {
    const b = new CloneBoard();
    const seen: number[] = [];
    b.started('laptop', 'cl-1', '/w/repo');
    const stop = b.watch('laptop', 'cl-1', (s) => seen.push(s.percent));
    b.progress({ nodeId: 'laptop', cloneId: 'cl-1', line: 'Receiving objects:  40%', percent: 40 });
    b.progress({ nodeId: 'desk', cloneId: 'cl-1', line: 'x', percent: 90 });
    b.progress({ nodeId: 'laptop', cloneId: 'cl-9', line: 'x', percent: 90 });
    expect(b.get('laptop', 'cl-1')?.line).toBe('Receiving objects:  40%');
    b.finished({ nodeId: 'laptop', cloneId: 'cl-1', address: 'https://github.com/o/r.git', path: '/w/repo', errorCode: 'git.clone_auth', exitCode: 128 });
    const s = b.get('laptop', 'cl-1');
    expect(s?.done).toBe(true);
    expect(s?.error).toEqual({ code: 'git.clone_auth', params: { detail: '', exit_code: '128', path: '/w/repo', host: 'github.com' } });
    b.progress({ nodeId: 'laptop', cloneId: 'cl-1', line: 'late', percent: 99 });
    expect(seen).toEqual([40, 40]);
    stop();
  });

  it('remembers a running clone for a reload of the tab until it ends (t-6143)', () => {
    const kept = new Map<string, string>();
    const store = { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => { kept.set(k, v); }, removeItem: (k: string) => { kept.delete(k); } };
    let now = 1_000_000;
    const ask = { address: 'o/r', parent: '/w', name: 'r', branch: 'main', submodules: true };
    const before = new CloneBoard(store, 'k', () => now);
    before.started('laptop', 'cl-1', '/w/r', ask);
    before.started('laptop', 'cl-2', '/w/s');
    before.finished({ nodeId: 'laptop', cloneId: 'cl-2', path: '/w/s' });
    // The reload: a new board over the same storage has the running one, as asked, and not the ended one.
    const after = new CloneBoard(store, 'k', () => now);
    expect(after.running('laptop')).toMatchObject({ cloneId: 'cl-1', path: '/w/r', done: false, restored: true, ask });
    expect(after.get('laptop', 'cl-2')).toBeUndefined();
    expect(after.running('desk')).toBeUndefined();
    after.progress({ nodeId: 'laptop', cloneId: 'cl-1', line: 'Receiving objects:  10%', percent: 10 });
    expect(after.get('laptop', 'cl-1')?.percent).toBe(10);
    // Forgotten after 35 minutes, and when it ends.
    now += CLONE_KEEP_MS;
    expect(new CloneBoard(store, 'k', () => now).running('laptop')).toBeUndefined();
    now -= CLONE_KEEP_MS;
    after.finished({ nodeId: 'laptop', cloneId: 'cl-1', path: '/w/r' });
    expect(kept.has('k')).toBe(false);
    // Anything else in the storage is nothing.
    kept.set('k', '[{"node":"laptop"},7,null,{"node":"x","cloneId":"c","path":"/p","at":"soon"}]');
    expect(new CloneBoard(store, 'k', () => now).running('laptop')).toBeUndefined();
    kept.set('k', '{');
    expect(new CloneBoard(store, 'k', () => now).running('x')).toBeUndefined();
  });
});
