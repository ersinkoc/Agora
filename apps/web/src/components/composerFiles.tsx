import { useEffect, useMemo, useState } from 'react';
import { t } from '../i18n';
import { atQuery, fileChoices, saidFiles, type AtQuery, type FileChoice } from '../net/atFile';
import type { ChatLine } from '../net/chat';
import type { FileItem, WorkspaceFiles } from '../net/files';
import { visible } from '../net/hidden';
import { stepIndex } from '../net/slash';
import { Icon } from './Icon';

// "@" in the message box (t-16001): the files this conversation named, then the folder that is typed, read from the machine once while the
// menu is asked for. Only a name goes in the box (net/atFile.ts); no file is read here.

/** `none`: "@" is there with nothing typed after it, the folder was asked for, and there is no name to offer. */
export interface AtFiles { q: AtQuery | undefined; choices: readonly FileChoice[]; none: boolean; at: number; step: (by: 1 | -1) => void }

const NONE: readonly FileChoice[] = [];

export function useAtFiles(files: WorkspaceFiles | undefined, text: string, caret: number, lines: readonly ChatLine[], root: string | undefined): AtFiles {
  const q = useMemo(() => (files ? atQuery(text, caret) : undefined), [files, text, caret]);
  const asking = q !== undefined;
  // What was read belongs to `files`, one workspace's: another agent's list never shows here. A folder that could not be read is empty.
  const [read, setRead] = useState<{ files?: WorkspaceFiles; dirs: ReadonlyMap<string, readonly FileItem[]> }>({ dirs: new Map() });
  const dir = q?.dir;
  // The next "@" reads again, so a file made meanwhile is there.
  useEffect(() => { if (!asking) setRead((r) => (r.dirs.size === 0 ? r : { dirs: new Map() })); }, [asking]);
  const known = read.files === files ? read.dirs : undefined;
  const missing = dir !== undefined && !known?.has(dir);
  useEffect(() => {
    if (!files || dir === undefined || !missing) return;
    let live = true;
    const put = (items: readonly FileItem[]) => { if (live) setRead((r) => ({ files, dirs: new Map(r.files === files ? r.dirs : []).set(dir, items) })); };
    files.list(dir).then(put, () => put([]));
    return () => { live = false; };
  }, [files, dir, missing]);
  const said = useMemo(() => (asking ? saidFiles(lines, root) : []), [asking, lines, root]);
  const listing = dir === undefined ? undefined : known?.get(dir);
  const choices = useMemo(() => (q ? fileChoices(q, said, listing) : NONE), [q, said, listing]);
  // The highlighted row is kept by its path: a folder that arrives puts rows in between, and Enter must take what was highlighted.
  const [chosen, setChosen] = useState<string>();
  const at = Math.max(0, choices.findIndex((c) => c.path === chosen));
  const none = choices.length === 0 && q?.name === '' && listing !== undefined;
  return { q, choices, none, at, step: (by) => setChosen(choices[stepIndex(at, by, choices.length)]?.path) };
}

const PANEL = 'absolute start-0 end-0 bottom-full z-20 rounded-m border border-line bg-surface-1 p-1 shadow-card';

/** Said where the menu would be, so "Add a file name" never does nothing: an empty folder, or one that could not be read. */
export const NoFiles = () => <p role="status" className={`${PANEL} m-0 mb-1.5 text-xs text-muted`} data-file-none=""><span className="block px-2.5 py-1.5">{t('at-none')}</span></p>;

/** The menu over the box; the text box itself holds the keyboard (`aria-activedescendant` names `file-opt-<n>`). */
export function FileMenu({ choices, at, take }: { choices: readonly FileChoice[]; at: number; take: (i: number) => void }) {
  return (
    <div className={`${PANEL} mb-1.5`} data-file-menu="">
      <ul id="file-menu" role="listbox" aria-label={t('at-menu')} className="m-0 grid max-h-64 list-none gap-px overflow-y-auto p-0">
        {choices.map((c, i) => {
          const cut = c.path.lastIndexOf('/') + 1;
          return (
            <li key={c.path} id={`file-opt-${i}`} role="option" aria-selected={i === at} data-file-option=""
              className={`flex min-h-9 cursor-pointer items-center gap-2.5 rounded-xs px-2.5 py-1.5 text-xs pointer-coarse:min-h-11 ${i === at ? 'bg-accent/15 text-ink' : 'text-muted hover:bg-surface-2'}`}
              // Pressing here must not move the caret out of the box before the choice is taken.
              onPointerDown={(e) => e.preventDefault()} onClick={() => take(i)}>
              <Icon name={c.isDir ? 'folder' : 'files'} className="size-4 flex-none" />
              {/* The name whole, its folder cut from the left end last: the name is what tells two rows apart. */}
              <span dir="ltr" className="flex min-w-0 flex-1 font-mono"><span className="min-w-0 truncate">{visible(c.path.slice(0, cut))}</span><span className="max-w-full flex-none truncate font-semibold text-ink">{visible(c.path.slice(cut))}{c.isDir && '/'}</span></span>
              {c.said && <span className="flex-none max-md:hidden">{t('at-said')}</span>}
            </li>
          );
        })}
      </ul>
      <p className="m-0 px-2.5 pt-1.5 pb-1 text-xs text-muted" data-file-menu-hint="">{t('at-hint')}</p>
    </div>
  );
}
