// The start window's folder explorer: the machine's folders as a place to walk through, not a list to read. Its bar says where one is,
// each part of the path a way back; a folder opens with a click, Enter or the right arrow, and the left arrow or Backspace goes up and
// lands on the folder just left. Typing a letter goes to the next folder that starts with it. The folder shown is the one the field
// above names, so there is nothing to choose twice. Only reads (`directory.list`, ADR-0053).
import { searchFold } from '../searchFold';
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { t } from '../i18n';
import { childPath, pathCrumbs, type DirectoryListing } from '../net/directory';
import { visible } from '../net/hidden';
import { Icon } from './Icon';

export function FolderBrowser({ listing, busy, disabled, failed, nearest, onOpen, newFolder }: {
  listing?: DirectoryListing;
  busy: boolean;
  disabled?: boolean;
  /** Why the folder asked for could not be listed, in words. */
  failed?: string;
  /** The folder asked for, when the nearest one above it is shown instead (t-6195). */
  nearest?: string;
  /** Opens a folder; an empty path is the machine's home folder. */
  onOpen: (path: string) => void;
  /** The form that makes a folder inside the one shown; without it there is no "+" (the machine does not offer it). */
  newFolder?: (form: { onMade: (path: string) => void; onClose: () => void }) => ReactNode;
}) {
  const path = listing?.path ?? '';
  const entries = listing?.entries ?? [];
  const crumbs = pathCrumbs(path);
  const [at, setAt] = useState(0);
  const [making, setMaking] = useState(false);
  const plus = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const trail = useRef<HTMLElement>(null);
  // Where the last step came from, so the next list takes the focus the opened folder's row had (it is gone with its list).
  const step = useRef<{ from: string } | undefined>(undefined);
  const rows = () => [...(list.current?.querySelectorAll<HTMLButtonElement>('button') ?? [])];
  const go = (to: string) => { if (busy || disabled) return; step.current = { from: path }; onOpen(to); };
  const up = () => { if (listing?.parent) go(listing.parent); };
  useLayoutEffect(() => {
    if (trail.current) trail.current.scrollLeft = trail.current.scrollWidth;
    const came = step.current;
    step.current = undefined;
    const left = came ? entries.findIndex((e) => childPath(path, e.name) === came.from) : -1;
    setAt(Math.max(0, left));
    setMaking(false);
    if (!came) return;
    const row = rows()[Math.max(0, left)];
    if (row) row.focus({ preventScroll: left < 0 }); else list.current?.focus();
    if (left < 0 && list.current) list.current.scrollTop = 0;
  }, [path]); // eslint-disable-line react-hooks/exhaustive-deps
  // A step that failed leaves the list as it was: the next change of folder is not that step's.
  useEffect(() => { if (failed) step.current = undefined; }, [failed]);
  const focusRow = (i: number) => { const n = Math.min(Math.max(i, 0), entries.length - 1); setAt(n); rows()[n]?.focus(); };
  const onKey = (e: KeyboardEvent) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const rtl = getComputedStyle(e.currentTarget).direction === 'rtl';
    const open = rtl ? 'ArrowLeft' : 'ArrowRight', back = rtl ? 'ArrowRight' : 'ArrowLeft';
    if (e.key === 'ArrowDown') focusRow(at + 1);
    else if (e.key === 'ArrowUp') focusRow(at - 1);
    else if (e.key === 'Home') focusRow(0);
    else if (e.key === 'End') focusRow(entries.length - 1);
    else if (e.key === open) { const row = entries[at]; if (row) go(childPath(path, row.name)); }
    else if (e.key === back || e.key === 'Backspace') up();
    else if (e.key.length === 1 && e.key !== ' ') {
      const key = searchFold(e.key);
      const next = [...entries.keys()].map((i) => (at + 1 + i) % entries.length).find((i) => searchFold(entries[i]?.name ?? '').startsWith(key));
      if (next === undefined) return;
      focusRow(next);
    } else return;
    e.preventDefault();
  };
  return <div className="folder-browser" aria-busy={busy} data-folder-browser="">
    <div className="folder-browser__bar">
      <button type="button" className="ide-iconbtn" disabled={!listing?.parent || busy || disabled} onClick={up} aria-label={t('start-browse-up')} title={t('start-browse-up')}><Icon name="chevron" className="size-4 -rotate-90" /></button>
      <button type="button" className="ide-iconbtn" disabled={busy || disabled} onClick={() => go('')} aria-label={t('start-browse-home')} title={t('start-browse-home')}><Icon name="home" className="size-4" /></button>
      <nav ref={trail} dir="ltr" className="folder-browser__trail" aria-label={t('start-browse-trail')} title={visible(path)}>
        {crumbs.map((c, i) => <span key={c.path} className="flex flex-none items-center">
          {i > 0 && <Icon name="chevron" className="size-3 flex-none text-muted" />}
          <button type="button" disabled={busy || disabled} aria-current={i === crumbs.length - 1 ? 'location' : undefined} onClick={() => { if (i < crumbs.length - 1) go(c.path); }}>{visible(c.name)}</button>
        </span>)}
      </nav>
      {newFolder && listing && <button ref={plus} type="button" className="ide-iconbtn" disabled={busy || disabled} aria-expanded={making} onClick={() => setMaking(!making)} aria-label={t('start-new-folder')} title={t('start-new-folder')}><Icon name="plus" className="size-4" /></button>}
    </div>
    {making && newFolder && <div className="border-b border-line p-1.5">
      {newFolder({ onMade: (made) => { step.current = { from: '' }; onOpen(made); }, onClose: () => { setMaking(false); plus.current?.focus(); } })}
    </div>}
    {failed && <p role="alert" className="m-0 px-2 py-1.5 text-caption text-danger">{failed}</p>}
    {nearest && !failed && <p role="status" data-start-browse-nearest="" className="m-0 break-words px-2 py-1.5 text-caption text-muted">{t('start-browse-nearest', { path: visible(nearest) })}</p>}
    <ul ref={list} tabIndex={listing && entries.length === 0 ? 0 : -1} data-scrolls={entries.length > 8 || undefined} className="folder-browser__list" aria-label={t('start-browse-list')} onKeyDown={onKey}>
      {listing && entries.length === 0 && <li className="grid h-full place-content-center text-caption text-muted"><span className="folder-browser__empty"><Icon name="folder" className="size-5" />{t('start-browse-empty')}</span></li>}
      {entries.map((e, i) => <li key={e.name}><button type="button" className="kit-row w-full" tabIndex={i === at ? 0 : -1} disabled={disabled} onFocus={() => setAt(i)} onClick={() => go(childPath(path, e.name))}>
        <Icon name="folder" className={`size-4 ${e.isGit ? 'text-accent' : 'text-muted'}`} /><span className="kit-row__label">{visible(e.name)}</span>{e.isGit && <span className="kit-tag" title={t('start-browse-git')}><Icon name="branch" className="size-3" />git</span>}
        <Icon name="chevron" className="size-3.5 flex-none text-muted rtl:rotate-180" />
      </button></li>)}
    </ul>
    {listing?.truncated && <p className="muted m-0 border-t border-line p-2 text-caption">{t('start-browse-more')}</p>}
  </div>;
}
