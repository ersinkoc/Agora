// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { diffCut, diffSource, namesAll, readDiff, type DiffSource } from '../net/diff';
import { ChangesView } from './ChangesView';

// ADR-0071 in the window: a diff cut at 512 KiB still names every changed file. The review screen lists the files the text does not
// reach, marked "not read", says how many there are, and reads one of them on its own.

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };
HTMLElement.prototype.scrollIntoView = () => {};
HTMLElement.prototype.scrollTo = () => {};

const bytes = (s: string) => new TextEncoder().encode(s);
const A = 'diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-old\n+new\n';
const B_ALONE = 'diff --git a/src/b.ts b/src/b.ts\n--- a/src/b.ts\n+++ b/src/b.ts\n@@ -1 +1,2 @@\n x\n+y\n';
// What a node of ADR-0071 answers for a diff cut after a.txt: the text, the cut flag and every changed file.
const CUT = {
  diff: A,
  diffTruncated: true,
  paths: [
    { path: bytes('a.txt'), status: 2 },
    { path: bytes('src/b.ts'), status: 2 },
    { path: bytes('img.png'), status: 1, binary: true },
    { path: bytes('new.txt'), status: 4, oldPath: bytes('old.txt') },
    { path: bytes('gone.txt'), status: 3 },
  ],
};

describe('a diff that names every changed file', () => {
  beforeEach(() => setLanguage('en'));

  it('reads the node answer: names, statuses, the cut flag', () => {
    const src = diffSource(CUT);
    expect(diffCut(src)).toBe(true);
    expect(namesAll(src)).toBe(true);
    const files = readDiff(src);
    expect(files.map((f) => [f.path, f.status, !!f.unread])).toEqual([
      ['a.txt', 'modified', false],
      ['src/b.ts', 'modified', true],
      ['img.png', 'added', true],
      ['new.txt', 'renamed', true],
      ['gone.txt', 'deleted', true],
    ]);
    expect(files.find((f) => f.path === 'new.txt')?.oldPath).toBe('old.txt');
    expect(files.find((f) => f.path === 'img.png')?.binary).toBe(true);
  });

  it('an older node (no names, no flag) stays the text, cut judged by its length', () => {
    const src = diffSource({ diff: A });
    expect(src).toBe(A);
    expect(diffCut(src)).toBe(false);
    expect(namesAll(src)).toBe(false);
    expect(readDiff(src)).toHaveLength(1);
  });

  it('a name git C-quotes in the text (a tab, a non-ASCII byte) is the same file as its bytes, not listed twice', () => {
    const quoted = 'diff --git "a/t\\tb\\303\\251" "b/t\\tb\\303\\251"\n--- "a/t\\tb\\303\\251"\n+++ "b/t\\tb\\303\\251"\n@@ -1 +1 @@\n-a\n+b\n';
    const files = readDiff(diffSource({ diff: quoted, paths: [{ path: bytes('t\tbé'), status: 2 }] }));
    expect(files.map((f) => [f.path, !!f.unread])).toEqual([['t\tbé', false]]);
  });

  it('names cut at 5,000 do not count as every file', () => {
    expect(namesAll(diffSource({ ...CUT, pathsTruncated: true }))).toBe(false);
  });

  it('a secret file the text names only by its header keeps its counts and is not unread', () => {
    const src = diffSource({ diff: 'diff --git a/.env b/.env\nindex 1..2 100644\n', secretFiles: [{ path: '.env', added: 2, removed: 1 }], paths: [{ path: bytes('.env'), status: 2 }] });
    const [env] = readDiff(src);
    expect(env).toMatchObject({ path: '.env', secret: true, added: 2, removed: 1 });
    expect(env?.unread).toBeUndefined();
  });

  it('the review screen says how many have no lines, marks them, and reads one on its own', async () => {
    const asked: (string | undefined)[] = [];
    const load = (path?: string): Promise<DiffSource> => {
      asked.push(path);
      return Promise.resolve(path === 'src/b.ts' ? diffSource({ diff: B_ALONE, paths: [{ path: bytes('src/b.ts'), status: 2 }] }) : diffSource(CUT));
    };
    const host = document.createElement('div'); document.body.append(host); const root = createRoot(host);
    await act(async () => { root.render(<ChangesView load={load} changed={5} />); await Promise.resolve(); });
    const text = host.textContent ?? '';
    expect(text).toContain('4 of the 5 changed files have no lines here');
    // Every file is listed; the four the text does not reach say so instead of counts.
    const rows = [...host.querySelectorAll('[role=option]')];
    expect(rows).toHaveLength(5);
    expect(rows.filter((r) => r.textContent?.includes('not read'))).toHaveLength(4);
    // It opens on the file it could read.
    expect(host.querySelector('[aria-selected=true]')?.textContent).toContain('a.txt');

    const b = rows.find((r) => r.textContent?.includes('b.ts')) as HTMLElement;
    await act(async () => { b.click(); await Promise.resolve(); });
    expect(host.textContent).toContain("This file's changes were not read with the others");
    const readIt = [...host.querySelectorAll('button')].find((x) => x.textContent === 'Read only this file') as HTMLButtonElement;
    await act(async () => { readIt.click(); await Promise.resolve(); await Promise.resolve(); });
    expect(asked).toEqual([undefined, 'src/b.ts']);
    expect(host.textContent).not.toContain("This file's changes were not read with the others");
    expect(host.textContent).toContain('+1');
    // The list counts it now, in place of "not read".
    const bRow = [...host.querySelectorAll('[role=option]')].find((r) => r.textContent?.includes('b.ts'));
    expect(bRow?.textContent).not.toContain('not read');
    expect(bRow?.textContent).toContain('+1');

    // A binary file the text does not reach says it is binary; there is nothing to read on its own.
    const png = [...host.querySelectorAll('[role=option]')].find((r) => r.textContent?.includes('img.png')) as HTMLElement;
    await act(async () => { png.click(); await Promise.resolve(); });
    expect(host.textContent).not.toContain('Read only this file');
    act(() => root.unmount()); host.remove();
  });

  it('new files past the 50 the text shows are named too, with their own notice (the text is not cut)', async () => {
    const src = diffSource({ diff: A, paths: [{ path: bytes('a.txt'), status: 2 }, { path: bytes('untracked-51.txt'), status: 1 }] });
    expect(diffCut(src)).toBe(false);
    const host = document.createElement('div'); document.body.append(host); const root = createRoot(host);
    await act(async () => { root.render(<ChangesView load={() => Promise.resolve(src)} />); await Promise.resolve(); });
    expect(host.textContent).toContain('One of the 2 changed files has no lines here: there were too many to read at once.');
    expect(host.textContent).not.toContain('512 KiB');
    act(() => root.unmount()); host.remove();
  });

  it('negative control: a cut diff from an older node keeps the old notice and lists only what it read', async () => {
    const host = document.createElement('div'); document.body.append(host); const root = createRoot(host);
    await act(async () => { root.render(<ChangesView load={() => Promise.resolve(diffSource({ diff: A }))} changed={5} />); await Promise.resolve(); });
    expect(host.querySelectorAll('[role=option]')).toHaveLength(1);
    expect(host.textContent).not.toContain('not read');
    act(() => root.unmount()); host.remove();
  });

  const shown = async (load: (path?: string) => Promise<DiffSource>) => {
    const host = document.createElement('div'); document.body.append(host); const root = createRoot(host);
    await act(async () => { root.render(<ChangesView load={load} />); await Promise.resolve(); });
    return { host, done: () => { act(() => root.unmount()); host.remove(); } };
  };

  it('says it failed when the file alone comes back with a name and no text (F518754)', async () => {
    const only = { ...CUT, diff: '', paths: [{ path: bytes('src/b.ts'), status: 2 }] };
    const { host, done } = await shown(() => Promise.resolve(diffSource(only)));
    const readIt = [...host.querySelectorAll('button')].find((x) => x.textContent === 'Read only this file') as HTMLButtonElement;
    await act(async () => { readIt.click(); await Promise.resolve(); await Promise.resolve(); });
    expect(host.querySelector('[role=alert]')?.textContent).toBe('This file could not be read on its own. It may be too large, or its machine could not answer.');
    done();
  });

  it.each([
    ['a new empty file', 'diff --git a/e b/e\nnew file mode 100644\nindex 0000000..e69de29\n', 'This new file is empty.'],
    ['a deleted empty file', 'diff --git a/e b/e\ndeleted file mode 100644\nindex e69de29..0000000\n', 'This file was empty when it was deleted.'],
    ['a change of permissions', 'diff --git a/e b/e\nold mode 100644\nnew mode 100755\n', 'Only the name or the permissions of this file changed.'],
    ['an exact copy', 'diff --git a/e b/c\nsimilarity index 100%\ncopy from e\ncopy to c\n', 'Only the name or the permissions of this file changed.'],
  ])('%s says what happened (F518755)', async (_, text, words) => {
    const { host, done } = await shown(() => Promise.resolve(text));
    expect(host.textContent).toContain(words);
    done();
  });

  it('a new file cut off before its first line is not called empty', async () => {
    const { host, done } = await shown(() => Promise.resolve({ diff: 'diff --git a/e b/e\nnew file mode 100644\nindex 0000000..e69', cut: true }));
    expect(host.textContent).toContain('This file is cut off');
    expect(host.textContent).not.toContain('is empty');
    done();
  });

  it('a file its machine could not open is named with that reason, not as one of too many (F518757)', async () => {
    const src = { diff: A, paths: [{ path: bytes('a.txt'), status: 2 }, { path: bytes('shut.txt'), status: 2 }] };
    const { host, done } = await shown(() => Promise.resolve(diffSource(src)));
    expect(host.querySelector('[role=status]')?.textContent).toBe('One changed file could not be opened on its machine (no permission, or a program holds it), so its lines are not shown.');
    done();
  });

  it('says that the files changed after they were read, and reads an empty list again by itself (F518759)', async () => {
    let now = A;
    let loads = 0;
    const load = async () => { loads++; return now; };
    const host = document.createElement('div'); document.body.append(host); const root = createRoot(host);
    // Each draw is a while after the last: a view reads again by itself at most every few seconds (`useReadAgain`).
    let clock = Date.now();
    vi.spyOn(Date, 'now').mockImplementation(() => clock);
    const draw = (changed: number, since: number, mark?: string) => act(async () => { clock += 60_000; root.render(<ChangesView load={load} changed={changed} mark={mark} since={since} />); });
    const line = () => host.querySelector('[data-changes-newer]');
    await draw(1, 1);
    await draw(1, 2); // the agent ended its turn and changed nothing
    expect(line()).toBeNull();
    now = A.replace('+new', '+newer');
    await draw(1, 3);
    expect(line()?.textContent).toContain('The files changed after these changes were read.');
    expect(host.textContent).not.toContain('newer'); // what the person reads stays until they ask
    await act(async () => { line()!.querySelector('button')!.click(); });
    expect(line()).toBeNull();
    expect(host.textContent).toContain('newer');
    now = A.replace('+new', '+newest');
    await draw(1, 3, '2/0/a'); // the same turn, more lines (t-14323)
    expect(line()).not.toBeNull();
    // It says so already: nothing more is read until the person asks.
    const before = loads;
    await draw(1, 3, '3/0/a');
    expect(loads).toBe(before);
    now = '';
    await act(async () => { (host.querySelector('button[title="Read the changes again"]') as HTMLButtonElement).click(); });
    now = A;
    await draw(2, 4);
    expect(host.querySelectorAll('[role=option]')).toHaveLength(1);
    act(() => root.unmount()); host.remove();
  });

  it('reads by itself once the machine it could not reach is back (F518761)', async () => {
    let there = false;
    const load = async () => { if (!there) throw new Error('away'); return A; };
    const host = document.createElement('div'); document.body.append(host); const root = createRoot(host);
    // Each draw is a while after the last: a view reads again by itself at most every few seconds (`useReadAgain`).
    let clock = Date.now();
    vi.spyOn(Date, 'now').mockImplementation(() => clock);
    const draw = (since: number) => act(async () => { clock += 60_000; root.render(<ChangesView load={load} changed={1} since={since} />); });
    await draw(0);
    expect(host.querySelector('[role=alert]')).not.toBeNull();
    there = true;
    await draw(7);
    expect(host.querySelectorAll('[role=option]')).toHaveLength(1);
    act(() => root.unmount()); host.remove();
  });
});
