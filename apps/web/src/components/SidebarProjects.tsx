// The left list's projects (docs/ux/sidebar-projects.md, ADR-0157): a project row's menu (pin, colour, remove from the list), the question
// before removing a project agents still run in, and Add a project. The list is the person's own view: adding chooses a folder on a
// machine the ordinary way (the machine resolves it, nothing on it changes, no agent starts), removing never deletes a file, stops an
// agent or changes a board.
import * as Dialog from './kit/Dialog';
import { restoreDialogFocus, type DialogReturnFocus } from './kit/dialogFocus';
import { draftsCleared, keepDraft, keptDraft } from '../net/reloadDrafts';
import { useUnsavedForm } from './kit/useDiscardChanges';
import { createContext, useContext, useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { Menu, type MenuItem } from '../layout/Menu';
import { childPath, directoryReasonKey, knownFolders, type DirectoryInfo, type DirectoryListing } from '../net/directory';
import { visible } from '../net/hidden';
import type { MachineColour } from '../net/machineColour';
import { addProject, pinProject, projectIdOk, projectListEntry, projectListSnapshot, removeProject, restoreProject, type ProjectEntry, type ProjectList } from '../net/projectList';
import { useProjectQuotaAccess } from '../net/projectQuota';
import type { SidebarProject } from '../net/sidebarProjects';
import { refusalCode } from '../net/startRefusal';
import type { MachineModel, ProjectChoice } from '../net/view';
import { Icon } from './Icon';
import { Button, SegmentedControl } from './kit';
import { useKnownFolderForget, type ForgetFolder } from './KnownFolderForget';
import { ProjectFolder, projectColourItems } from './ProjectMark';
import { ProjectQuotaDialog } from './ProjectQuota';
import { ProjectQuotaViewDialog } from './ProjectQuotaView';
import { useQuotaViewAccess } from '../net/quotaView';

/** What Add a project needs: the machines, the folders the window already knows, and the machine's own answer for a folder. */
export interface ProjectAdding {
  machines: readonly MachineModel[];
  known: readonly ProjectChoice[];
  inspect: (node: string, path: string, createIdentity: boolean) => Promise<DirectoryInfo>;
  list?: (node: string, path: string) => Promise<DirectoryListing>;
  // ADR-0157 Amendment B: the owner's Forget for a known folder; absent in a member's window.
  forgetFolder?: ForgetFolder;
}
/** Present where this window may add projects (where it may start agents); absent for a viewer. */
export const ProjectAddContext = createContext<ProjectAdding | undefined>(undefined);
export const useProjectAdding = () => useContext(ProjectAddContext);

/** Any valid project key (`id:`, `folder:`, or `local:`) can be kept, pinned, coloured, or removed in the person's list. */
export const keepable = (key: string) => projectIdOk(key);

/** A project row's ⋯: its start entries first when this window may start agents (`start`, read when the menu opens; ProjectStart.tsx),
 * then Pin or Unpin, Colour, Plan limits… (ADR-0156: the owner of the whole hub changes its settings and sees what the project sees;
 * anyone else whose hub answers sees what the project sees) and Remove from list. */
export function ProjectMenu({ row, colour, onRemove, start, className }: { row: Pick<SidebarProject, 'key' | 'name' | 'pinned'>; colour?: MachineColour; onRemove: () => void; start?: () => MenuItem[]; className?: string }) {
  const { own, dialog } = useProjectMenu(row, colour, onRemove);
  if (own.length === 0 && !start) return null;
  const items = start ? () => [...start(), ...own.map((item, i) => (i === 0 ? { ...item, divider: true } : item))] : own;
  return <>
    <Menu label={t('project-actions', { name: visible(row.name) })} items={items} className={className}><Icon name="more" className="size-3.5" /></Menu>
    {dialog}
  </>;
}

/** A project's own menu items (Pin or Unpin, Colour, Plan limits…, Remove from list) and the Plan limits dialog they open: shared by its ⋯
 *  and its right click (t-5511), so the two never differ. */
export function useProjectMenu(row: Pick<SidebarProject, 'key' | 'name' | 'pinned'>, colour: MachineColour | undefined, onRemove: () => void) {
  const quota = useProjectQuotaAccess();
  const quotaView = useQuotaViewAccess();
  const [quotaOpen, setQuotaOpen] = useState(false);
  const own: MenuItem[] = [
    ...(keepable(row.key) ? [{ label: t(row.pinned ? 'project-unpin' : 'project-pin'), run: () => pinProject(row.key, !row.pinned, row.name) }] : []),
    ...(colour ? [{ label: t('project-colour-menu'), items: projectColourItems(row.key, row.name, colour) }] : []),
    ...((quota || quotaView) && keepable(row.key) ? [{ label: t('project-quota-menu'), run: () => setQuotaOpen(true) }] : []),
    ...(keepable(row.key) ? [{ label: t('project-remove'), divider: true, run: onRemove }] : []),
  ];
  const dialog = <>
    {quotaOpen && quota && <ProjectQuotaDialog access={quota} view={quotaView} projectId={row.key} name={row.name} onClose={() => setQuotaOpen(false)} />}
    {quotaOpen && !quota && quotaView && <ProjectQuotaViewDialog access={quotaView} projectId={row.key} name={row.name} onClose={() => setQuotaOpen(false)} />}
  </>;
  return { own, dialog };
}

/** Where a row's ⋯ (and +) sit: at the row's end, shown on hover or focus, always where there is no hover. */
export const projectRowActions = 'absolute inset-y-0 end-0 my-auto me-1 flex h-fit flex-none items-center rounded-xs bg-inherit opacity-0 focus-within:opacity-100 group-hover:opacity-100 has-[[aria-expanded=true]]:opacity-100 [@media(hover:none)]:static [@media(hover:none)]:bg-transparent [@media(hover:none)]:opacity-100';

/**
 * Remove from list as every project list does it (t-5494): at once when no agent runs in the project, else after the question; then a
 * short "Removed web-shop · Undo" line. `runningIn` counts the agents running in a project. Render `dialog` once and `line` at the
 * list's top.
 */
export function useProjectRemoval(runningIn: (key: string) => number, lineClassName = 'm-0 mx-1 mb-1.5') {
  const [removing, setRemoving] = useState<{ key: string; name: string; opener: HTMLElement | null }>();
  const undo = useRef<HTMLButtonElement>(null);
  const [removed, setRemoved] = useState<{ key: string; name: string; before?: ProjectEntry; quiet: boolean }>();
  useEffect(() => {
    if (!removed) return;
    const timer = setTimeout(() => setRemoved(undefined), 8000);
    return () => clearTimeout(timer);
  }, [removed]);
  const remove = (row: { key: string; name: string }) => {
    const before = projectListEntry(projectListSnapshot(), row.key);
    removeProject(row.key);
    setRemoving(undefined);
    setRemoved({ key: row.key, name: row.name, before, quiet: runningIn(row.key) === 0 });
  };
  const ask = (row: { key: string; name: string }) => {
    if (runningIn(row.key) > 0) {
      const focused = document.activeElement;
      const opener = focused instanceof HTMLElement && focused !== document.body ? focused : null;
      setRemoving({ ...row, opener });
    } else remove(row);
  };
  const dialog = removing && <RemoveProjectDialog name={removing.name} agents={runningIn(removing.key)}
    returnFocus={() => removing.opener} fallbackFocus={() => undo.current}
    onKeep={() => setRemoving(undefined)} onRemove={() => remove(removing)} />;
  const line = removed ? <p role="status" data-project-removed className={`${lineClassName} flex items-center gap-2 rounded-s border border-edge bg-surface-1 px-2 py-1 text-xs`}>
    <span className="min-w-0 flex-1 truncate">{t('project-removed', { name: visible(removed.name) })}</span>
    <button ref={undo} type="button" className="ide-chip flex-none text-ink" onClick={() => { restoreProject(removed.key, removed.before, undefined, undefined, removed.quiet ? removed.name : ''); setRemoved(undefined); }}>{t('project-removed-undo')}</button>
  </p> : null;
  return { ask, dialog, line };
}

/** Pinned projects first, by name, as the Agents list puts them (t-5494); the others keep the order they came in. */
export function pinnedFirst<T>(rows: readonly T[], list: ProjectList, key: (r: T) => string, name: (r: T) => string): T[] {
  const isPinned = (r: T) => { const e = projectListEntry(list, key(r)); return !!e?.pinned && !e.removed; };
  const pinned = rows.filter(isPinned)
    .sort((a, b) => name(a).localeCompare(name(b), undefined, { sensitivity: 'base', numeric: true }) || (key(a) < key(b) ? -1 : key(a) > key(b) ? 1 : 0));
  return [...pinned, ...rows.filter((r) => !isPinned(r))];
}

/** The question before removing a project that agents still run in: Keep it is the answer in focus. */
export function RemoveProjectDialog({ name, agents, onKeep, onRemove, returnFocus, fallbackFocus }: {
  name: string; agents: number; onKeep: () => void; onRemove: () => void;
} & DialogReturnFocus) {
  return <Dialog.Root open onOpenChange={(open) => { if (!open) onKeep(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
      <Dialog.Content data-project-remove=""
        onCloseAutoFocus={(event) => restoreDialogFocus(event, returnFocus, fallbackFocus)}
        className="fixed left-1/2 top-1/2 z-50 grid max-h-[calc(100dvh-2rem)] w-[min(28rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 grid-cols-[auto_minmax(0,1fr)] items-start gap-x-3 gap-y-1 overflow-auto rounded-l border border-line bg-surface-raised p-5 text-ink shadow-pop">
        <span aria-hidden className="kit-chip row-span-2"><Icon name="folder" /></span>
        <Dialog.Title className="m-0 min-w-0 break-words text-title font-semibold normal-case tracking-normal text-ink">{t('project-remove-title', { name: visible(name) })}</Dialog.Title>
        <Dialog.Description className="col-start-2 m-0 min-w-0 text-muted">{t('project-remove-body', { count: agents })}</Dialog.Description>
        <div className="col-span-2 mt-3 flex flex-wrap justify-end gap-2">
          <Button variant="primary" autoFocus onClick={onKeep}>{t('project-remove-keep')}</Button>
          <Button onClick={onRemove}>{t('project-remove')}</Button>
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

const lastPart = (path: string) => path.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || path;
const absolute = (p: string) => p.startsWith('/') || /^[A-Za-z]:[\\/]/.test(p);

// Keep form values in this window only, without reusing a previous folder inspection. They are forgotten with the other drafts (sign-out,
// Lock, another person or hub: net/reloadDrafts.ts), and never kept by App's inspect callback: that is made anew once this browser's key is
// read, after the page is drawn, and the folder typed before would be gone (t-18239).
type FolderDraft = { node: string; path: string; pin: boolean };
const folderDraft = () => keptDraft('project-folder') as FolderDraft | undefined;

/** A browser whose device was removed forgets the typed folder: when the window learns it, and again when a new key takes its place. */
export function useRemovedForgetsFolder(removed: boolean) {
  useEffect(() => {
    if (!removed) return;
    const forget = () => keepDraft('project-folder', undefined);
    forget();
    return forget;
  }, [removed]);
}

/**
 * Add a project: the machine, then the folder (a known one, a typed path, or Browse folders), then the machine's answer; nothing is
 * added before the person presses Add project, and nothing on the machine changes.
 */
export function AddProjectDialog({ adding, onClose, initialNode, guest }: { adding: ProjectAdding; onClose: () => void; initialNode?: string; guest?: boolean }) {
  const online = adding.machines.filter((m) => m.online);
  const [draft] = useState(() => {
    const saved = folderDraft();
    return saved && (!initialNode || saved.node === initialNode) ? saved : undefined;
  });
  const era = useRef(draftsCleared());
  // Until the person types or chooses, the machine follows the list, which may come after the dialog. From then on it is that one: a folder
  // never goes over to another machine, and one that is away stays in the choice and says so.
  const [picked, setPicked] = useState(draft?.node);
  const node = picked ?? (online.find((m) => m.id === initialNode) ?? online[0])?.id ?? '';
  const away = !online.some((m) => m.id === node);
  const machine = adding.machines.find((m) => m.id === node);
  const [path, setPath] = useState(draft?.path ?? '');
  // The field holds its own words: React writes a `value` over them when it draws between the browser's input event and onChange, and
  // then never calls onChange (t-18239). A path that is not typed is put into the field here.
  const field = useRef<HTMLInputElement>(null);
  const putPath = (at: string) => { setPath(at); if (field.current) field.current.value = at; };
  useUnsavedForm(!!path);
  const [info, setInfo] = useState<DirectoryInfo>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [pin, setPin] = useState(draft?.pin ?? false);
  const keep = (at: string) => {
    if (era.current !== draftsCleared()) return;
    if (at) keepDraft('project-folder', { node, path: at, pin } satisfies FolderDraft);
    else if (folderDraft()?.node === node) keepDraft('project-folder', undefined);
  };
  // Kept while the person types, not only at Cancel: the dialog can also go with the page it stands on.
  useEffect(() => keep(path), [node, path, pin]);
  const [browse, setBrowse] = useState<{ listing?: DirectoryListing; busy: boolean; failed?: boolean }>();
  const asked = useRef(0);
  const busyRef = useRef(false);
  useEffect(() => () => { asked.current++; busyRef.current = false; }, []);
  const closeControl = useRef<HTMLButtonElement>(null);
  const forgetting = useKnownFolderForget(adding.forgetFolder, () => closeControl.current);
  const known = knownFolders(adding.known, node, machine?.os).filter((p) => forgetting.shown(node, p.path));
  const changeNode = (id: string) => { asked.current++; busyRef.current = false; setPicked(id); setInfo(undefined); setError(undefined); setBrowse(undefined); setBusy(false); };
  const choose = async (at = path.trim()) => {
    if (!at || away || busyRef.current) return;
    busyRef.current = true;
    setPicked(node);
    const mine = ++asked.current;
    setBusy(true); setError(undefined);
    try {
      const next = await adding.inspect(node, at, false);
      if (mine === asked.current) { setInfo(next); setPath(next.path); }
    } catch (e) {
      if (mine === asked.current) {
        const reason = directoryReasonKey(refusalCode(e, 'DirectoryInspect'));
        if (reason === 'approval-not-trusted') putPath(at);
        setError(reason);
      }
    } finally {
      if (mine === asked.current) { busyRef.current = false; setBusy(false); }
    }
  };
  const look = async (at: string) => {
    if (!adding.list || away) return;
    setPicked(node);
    const mine = ++asked.current;
    setError(undefined);
    setBrowse((b) => ({ ...b, busy: true }));
    try {
      const listing = await adding.list(node, at);
      if (mine === asked.current) setBrowse({ listing, busy: false });
    } catch (e) {
      if (mine !== asked.current) return;
      if (directoryReasonKey(refusalCode(e, 'DirectoryList')) === 'approval-not-trusted') {
        setBrowse(undefined);
        setError('approval-not-trusted');
      } else setBrowse((b) => ({ ...b, busy: false, failed: true }));
    }
  };
  const add = () => {
    if (!info || !keepable(info.projectId)) return;
    keepDraft('project-folder', undefined);
    addProject(info.projectId, lastPart(info.gitRoot || info.path), { node, path: info.path }, pin);
    onClose();
  };
  const items = online.map((m) => ({ value: m.id, label: visible(m.name), title: visible(m.name) }));
  if (node && away) {
    const name = t('map-machine-offline', { name: visible(machine?.name ?? node) });
    items.push({ value: node, label: name, title: name });
  }

  return <Dialog.Root open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
      <Dialog.Content aria-describedby={undefined} data-project-add=""
        className="fixed left-1/2 top-[8dvh] z-50 flex max-h-[84dvh] w-[min(32rem,calc(100vw-1.5rem))] -translate-x-1/2 flex-col overflow-hidden rounded-l border border-line bg-surface-raised shadow-pop">
        <div className="flex items-center gap-2.5 px-5 pb-1 pt-4">
          <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="folder" /></span>
          <Dialog.Title className="m-0 flex-1 text-title font-semibold tracking-normal text-ink normal-case">{t('project-add')}</Dialog.Title>
          <Dialog.Close ref={closeControl} className="ide-iconbtn" aria-label={t('start-cancel')} disabled={busy}><Icon name="close" /></Dialog.Close>
        </div>
        {!items.length ? <div className="px-5 py-4"><p className="m-0">{t(guest && adding.machines.length === 0 ? 'start-guest-none' : 'start-no-machines')}</p></div> : <div className="grid min-h-0 gap-5 overflow-y-auto px-5 py-4">
          <div className="grid gap-2">
            <h2 className="m-0 text-caption font-medium text-muted normal-case tracking-normal">{t('start-machine')}</h2>
            <div><SegmentedControl label={t('start-machine')} value={node} disabled={busy} onChange={(id) => { if (id !== node) changeNode(id); }}
              items={items} /></div>
          </div>
          <div className="grid gap-2">
            <h2 className="m-0 text-caption font-medium text-muted normal-case tracking-normal">{t('project-add-folder')}</h2>
            {info ? <div className="kit-card kit-card--dense flex items-start gap-3" data-project-add-chosen="">
              <span aria-hidden className="kit-chip kit-tone-accent"><ProjectFolder /></span>
              <div className="min-w-0 flex-1">
                <p className="m-0 truncate font-medium text-ink">{visible(lastPart(info.gitRoot || info.path))}</p>
                <p className="m-0 break-all font-mono text-caption text-muted">{visible(info.path)}</p>
                {info.branch && <p className="m-0 mt-0.5 text-caption text-muted"><Icon name="branch" className="me-1 inline size-3" />{visible(info.branch)}</p>}
              </div>
              <Button size="sm" onClick={() => setInfo(undefined)}>{t('ide-folder-change')}</Button>
            </div> : <>
              <div className="flex gap-2">
                <input ref={field} defaultValue={path} disabled={busy} autoFocus className="min-w-0 flex-1 font-mono text-body" aria-label={t('start-directory')} placeholder={t('start-directory-placeholder')}
                  onChange={(e) => { setPicked(node); setPath(e.target.value); keep(e.target.value); /* now: the dialog may close before these words are drawn */ }} onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing && e.keyCode !== 229 && path.trim() && !busy) void choose(); }} />
                <Button variant="primary" disabled={!path.trim() || busy || away} onClick={() => void choose()}>{t('start-select-directory')}</Button>
              </div>
              {adding.list && !browse && <Button variant="ghost" size="sm" className="justify-self-start" disabled={busy || away} onClick={() => void look(absolute(path.trim()) ? path.trim() : '')}><Icon name="folder" className="size-4" />{t('start-browse')}</Button>}
              {browse && <div className="grid gap-1 rounded-m border border-edge bg-surface-1 p-2" aria-busy={browse.busy}>
                <div className="flex items-center gap-1.5">
                  <button type="button" className="ide-iconbtn" disabled={!browse.listing?.parent || browse.busy} onClick={() => void look(browse.listing?.parent ?? '')} aria-label={t('start-browse-up')} title={t('start-browse-up')}><Icon name="chevron" className="size-4 rotate-180 rtl:rotate-0" /></button>
                  <code dir="ltr" className="min-w-0 flex-1 truncate text-caption" title={visible(browse.listing?.path ?? '')}>{browse.listing ? visible(browse.listing.path) : '…'}</code>
                  <Button variant="primary" size="sm" disabled={!browse.listing || busy || away} onClick={() => { const p = browse.listing?.path ?? ''; setBrowse(undefined); putPath(p); void choose(p); }}>{t('start-select-directory')}</Button>
                  <button type="button" className="ide-iconbtn" onClick={() => setBrowse(undefined)} aria-label={t('start-browse-close')} title={t('start-browse-close')}><Icon name="close" className="size-4" /></button>
                </div>
                {browse.failed && <p role="alert" className="m-0 text-caption text-danger">{t('start-browse-failed')}</p>}
                <ul className="m-0 grid max-h-52 list-none gap-0.5 overflow-y-auto p-0">
                  {browse.listing?.entries.length === 0 && <li className="muted px-2 py-1 text-caption">{t('start-browse-empty')}</li>}
                  {browse.listing?.entries.map((e) => <li key={e.name}><button type="button" className="kit-row" disabled={browse.busy} onClick={() => void look(childPath(browse.listing?.path ?? '', e.name))}>
                    <Icon name="folder" className="size-4 text-muted" /><span className="kit-row__label">{visible(e.name)}</span>{e.isGit && <span className="kit-tag" title={t('start-browse-git')}><Icon name="branch" className="size-3" />git</span>}
                  </button></li>)}
                </ul>
                {browse.listing?.truncated && <p className="muted m-0 text-caption">{t('start-browse-more')}</p>}
              </div>}
              {known.length > 0 && !browse && <div className="grid min-w-0 grid-cols-1 gap-1">
                <span className="text-caption text-muted">{t('ide-folder-known')}</span>
                <ul className="m-0 grid grid-cols-1 max-h-44 list-none gap-0.5 overflow-y-auto p-0">
                  {known.map((p) => <li key={p.path} className="flex min-w-0 items-center gap-1"><button type="button" className="kit-row min-w-0 flex-1 py-1.5" disabled={busy || away} onClick={() => { putPath(p.path); void choose(p.path); }}>
                    <Icon name="folder" className="size-4 text-muted" /><span className="min-w-0 flex-1"><span className="block truncate">{visible(p.label)}</span><span className="block truncate font-mono text-caption text-muted">{visible(p.path)}</span></span>
                  </button>
                  {forgetting.button(node, p, false, busy)}</li>)}
                </ul>
                {forgetting.error}
              </div>}
            </>}
          </div>
          {error === 'approval-not-trusted' && guest ? <p role="alert" className="m-0 text-danger">{t('approval-not-trusted-guest')}</p>
          : error === 'approval-not-trusted' ? <p role="alert" className="m-0 break-words">
            {t('project-add-trust', { machine: visible(machine?.name ?? node) })}{' '}
            <a className="font-medium text-accent underline" href="#/device/devices" onClick={onClose}>{t('shell-settings-devices')}</a>
          </p> : error && <p role="alert" className="m-0 text-danger">{t(error)}</p>}
          <label className="touch-row flex items-center gap-2 text-body"><input type="checkbox" checked={pin} onChange={(e) => setPin(e.target.checked)} />{t('project-pin-on-add')}</label>
          <p className="m-0 text-caption text-muted">{t('project-add-note')}</p>
          <div className="flex flex-wrap justify-end gap-2">
            <Button onClick={onClose} disabled={busy}>{t('start-cancel')}</Button>
            <Button variant="primary" disabled={!info || busy || !keepable(info.projectId)} onClick={add} data-project-add-confirm="">{t('project-add-confirm')}</Button>
          </div>
        </div>}
        {forgetting.dialog}
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
