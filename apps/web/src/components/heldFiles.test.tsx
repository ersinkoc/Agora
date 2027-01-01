import { beforeEach, describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { setLanguage, t, getLanguage } from '../i18n';
import type { FileItem } from '../net/files';
import { heldFiles, holderOf, type HeldFile } from '../net/fileview';
import type { BoardModel } from '../net/view';
import { TreeLevel } from './FilesView';

// t-4158: a file or folder another agent holds through a mesh lease shows a lock, its tooltip naming the agent and until when.
const LIST: FileItem[] = [
  { name: 'docs', isDir: true, size: 0 },
  { name: 'src', isDir: true, size: 0 },
  { name: 'notes.md', isDir: false, size: 12 },
];
const SRC: FileItem[] = [{ name: 'main.rs', isDir: false, size: 40 }];
const UNTIL = new Date(2026, 11, 8, 14, 5).getTime();
const HELD: HeldFile[] = [{ path: 'notes.md', holder: 'laptop/agent-3', untilMs: UNTIL }, { path: 'src', holder: 'agent-7', untilMs: UNTIL }];
// As the view formats it: in the window's language, not the system's (a Turkish Windows gives 14:05, the English window 02:05 PM).
const clock = (ms: number) => new Date(ms).toLocaleTimeString(getLanguage(), { hour: '2-digit', minute: '2-digit' });
const tree = (held?: readonly HeldFile[]) => renderToStaticMarkup(
  <TreeLevel dir="" depth={0} listings={new Map([['', LIST], ['src', SRC]])} open={new Set(['src'])} list={() => {}} toggle={() => {}} pick={() => {}} status={new Map()} folders={new Set()} held={held} />,
);
const row = (html: string, path: string) => {
  const at = html.indexOf(`data-path="${path}"`);
  return at < 0 ? '' : html.slice(at, html.indexOf('</button>', at));
};

describe('files another agent holds', () => {
  beforeEach(() => setLanguage('en'));

  it('marks a held file and a held folder with a lock that names the holder and the time', () => {
    const html = tree(HELD);
    expect(row(html, 'notes.md')).toContain(`aria-label="${t('files-held', { agent: 'laptop/agent-3', when: clock(UNTIL) })}"`);
    expect(row(html, 'notes.md')).toContain(`laptop/agent-3 holds it until ${clock(UNTIL)}`);
    expect(row(html, 'src')).toContain(`agent-7 holds it until ${clock(UNTIL)}`);
  });

  it('marks a file under a held folder too, and nothing else', () => {
    const html = tree(HELD);
    expect(row(html, 'src/main.rs')).toContain('agent-7 holds it until');
    expect(row(html, 'docs')).not.toContain('holds it');
  });

  it('negative control: without leases no row says it is held', () => {
    expect(tree()).not.toContain('holds it');
    expect(tree([])).not.toContain('holds it');
  });

  it('a lease on a folder covers what is below it, never a sibling that shares its prefix', () => {
    const held: HeldFile[] = [{ path: 'src/', holder: 'a', untilMs: 1 }, { path: './docs/a.md', holder: 'b', untilMs: 1 }];
    expect(holderOf('src', held)?.holder).toBe('a');
    expect(holderOf('src/main.rs', held)?.holder).toBe('a');
    expect(holderOf('srcx/main.rs', held)).toBeUndefined();
    expect(holderOf('docs/a.md', held)?.holder).toBe('b');
    expect(holderOf('docs', held)).toBeUndefined();
  });

  it('compares lease paths with the same case and NFC fold as the mesh board', () => {
    const held: HeldFile[] = [{ path: 'Docs/Café/main.rs', holder: 'other', untilMs: 1 }];
    expect(holderOf('Docs/Café/main.rs', held)?.holder).toBe('other');
    expect(holderOf('docs/cafe\u0301/MAIN.rs', held)?.holder).toBe('other');
    expect(holderOf('Docs/Cafex/main.rs', held)).toBeUndefined();
  });

  it('folds Straße, STRASSE and STRAẞE to one lease path, as agora-core fold_path does', () => {
    const held: HeldFile[] = [{ path: 'Straße/main.rs', holder: 'other', untilMs: 1 }];
    for (const path of ['Straße/main.rs', 'STRASSE/main.rs', 'STRAẞE/main.rs', 'straße/main.rs']) {
      expect(holderOf(path, held)?.holder, path).toBe('other');
    }
    expect(holderOf('STRAẞE/OTHER.rs', held), 'a sibling file stays outside the folder lease').toBeUndefined();
  });

  it('takes the leases of the agent\'s project, without the agent\'s own', () => {
    const board = (projectId: string, leases: BoardModel['leases']): BoardModel => ({ projectId, project: projectId, folders: [], tasks: [], leases });
    const boards = [
      board('p1', [{ path: 'a.md', holder: 'Builder', holderId: 'n/agent-2', expiresAtMs: 5 }, { path: 'b.md', holder: 'Me', holderId: 'n/agent-1', expiresAtMs: 6 }]),
      board('p2', [{ path: 'c.md', holder: 'Other', holderId: 'n/agent-9', expiresAtMs: 7 }]),
    ];
    expect(heldFiles(boards, { id: 'n/agent-1', projectId: 'p1' })).toEqual([{ path: 'a.md', holder: 'Builder', untilMs: 5 }]);
    expect(heldFiles(boards, { id: 'n/agent-1' })).toEqual([]);
  });

  it('says it in Turkish', () => {
    setLanguage('tr');
    expect(t('files-held', { agent: 'agent-7', when: '14:05' })).toBe('Bu dosya 14:05 saatine kadar agent-7 ajanının rezervasyonunda');
  });
});
