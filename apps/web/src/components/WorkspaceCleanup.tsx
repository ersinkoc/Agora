import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { bytesLabel } from '../net/view';
import { agentWorkspace, buildOutputOnly, folderOffer, keptKey, removable, workspacesErrorKey, type AgentWorkspace, type FolderOffer, type Workspace, type WorkspaceOutcome } from '../net/workspaces';
import { Icon } from './Icon';
import { Button } from './kit';
import { restoreDialogFocus, type DialogReturnFocus } from './kit/dialogFocus';
import { isolated } from './pairChoice';

/** What the dialog asks of the machine: its listing, and a clean-up of exact paths (signed by this device in the caller). */
export interface WorkspaceActions {
  list: (node: string) => Promise<Workspace[]>;
  clean: (node: string, paths: string[], buildOutputOnly: boolean) => Promise<WorkspaceOutcome[]>;
  /** ADR-0064 Amendment B (t-10726): the selected folders of a machine the window knows agents work in (none where the machine does
   * not take them), and a signed dry run of one folder's build output. */
  folders?: (node: string) => string[];
  preview?: (node: string, path: string) => Promise<WorkspaceOutcome[]>;
}

/** The folder's own name: the place a workspace is told by (its full path is the row's title). */
const folderName = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

// ADR-0064 decisions 3 and 4: clean up the worktrees one machine made for agents that ended. The machine says what may go (nothing
// would be lost) and what stays and why; the person picks among the first, and the window sends exactly those paths. Build output can
// go on its own, from any workspace not in use. A destructive dialog (ADR-0102): the safe answer first and focused, the removal in red,
// named with how much it frees.
export function WorkspaceCleanup({ machine, actions, onClose, initial, only, initialFolders, returnFocus, fallbackFocus }: {
  machine: { id: string; name: string };
  actions: WorkspaceActions;
  onClose: () => void;
  /** The gallery: a listing to show at once, without asking a machine. */
  initial?: Workspace[];
  /** A closed agent's Remove workspace: only that agent's own workspace (its branch and folder; the machine's listing decides whether
   * it made one). */
  only?: AgentWorkspace;
  /** The gallery: the selected folders' offers to show at once. */
  initialFolders?: FolderOffer[];
} & DialogReturnFocus) {
  const [list, setList] = useState<Workspace[] | undefined>(initial);
  const [chosen, setChosen] = useState<Set<string>>(() => new Set((initial ?? []).filter(removable).map((w) => w.path)));
  // ADR-0064 Amendment B: the selected folders' offers (undefined while asked), and those the person ticked; none ticked at first, as
  // a selected folder's build output is only ever offered.
  const [folders, setFolders] = useState<FolderOffer[] | undefined>(initialFolders ?? (only === undefined && actions.folders && actions.preview ? undefined : []));
  const [ticked, setTicked] = useState<Set<string>>(() => new Set());
  const [failure, setFailure] = useState<string>();
  const [done, setDone] = useState<WorkspaceOutcome[]>();
  const [busy, setBusy] = useState(false);
  const mounted = useRef(true);
  // Set at once on a press, before React draws `busy`: a second press of the other button in the same moment sends nothing.
  const busyRef = useRef(false);
  // Each listing asked for; an answer to an older one (the machine or the agent changed meanwhile) is dropped.
  const asked = useRef(0);
  const cleanGen = useRef(0);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  useEffect(() => {
    cleanGen.current++;
    busyRef.current = false;
    setBusy(false);
    return () => { cleanGen.current++; busyRef.current = false; };
  }, [machine.id, only?.branch, only?.folder]);
  useEffect(() => {
    if (initial) return;
    const mine = ++asked.current;
    setList(undefined);
    setFailure(undefined);
    setDone(undefined);
    actions.list(machine.id).then((all) => {
      if (!mounted.current || mine !== asked.current) return;
      const l = only === undefined ? all : agentWorkspace(all, only);
      setList(l);
      setChosen(new Set(l.filter(removable).map((w) => w.path)));
    }, (e: { code?: string }) => { if (mounted.current && mine === asked.current) setFailure(workspacesErrorKey(e?.code)); });
  }, [actions, machine.id, initial, only?.branch, only?.folder]);
  // Each folder is its own dry run: the machine refuses a whole request naming one folder it does not know (an agent's folder the
  // window still lists but the machine forgot), so that folder alone is left out.
  const foldersAsked = useRef(0);
  const forAgent = only !== undefined;
  useEffect(() => {
    if (initialFolders) return;
    const mine = ++foldersAsked.current;
    setTicked(new Set());
    const paths = !forAgent && actions.preview ? actions.folders?.(machine.id) ?? [] : [];
    if (paths.length === 0 || !actions.preview) { setFolders([]); return; }
    setFolders(undefined);
    const preview = actions.preview;
    void Promise.allSettled(paths.map((p) => preview(machine.id, p).then((o) => folderOffer(p, o)))).then((answers) => {
      if (!mounted.current || mine !== foldersAsked.current) return;
      setFolders(answers.flatMap((a) => (a.status === 'fulfilled' && a.value ? [a.value] : [])));
    });
  }, [actions, machine.id, initialFolders, forAgent]);
  const goes = (list ?? []).filter(removable);
  const stays = (list ?? []).filter((w) => !removable(w));
  const picked = goes.filter((w) => chosen.has(w.path));
  const frees = picked.reduce((n, w) => n + w.sizeBytes, 0);
  const builds = (list ?? []).filter((w) => buildOutputOnly(w) && !chosen.has(w.path));
  const offered = (folders ?? []).filter((f) => !f.keptKey);
  const tickedFolders = offered.filter((f) => ticked.has(f.path));
  const buildPaths = [...builds.map((w) => w.path), ...tickedFolders.map((f) => f.path)];
  const buildBytes = builds.reduce((n, w) => n + w.buildOutputBytes, 0) + tickedFolders.reduce((n, f) => n + f.bytes, 0);
  const toggle = (path: string) => setChosen((c) => { const n = new Set(c); if (n.has(path)) n.delete(path); else n.add(path); return n; });
  const tick = (path: string) => setTicked((c) => { const n = new Set(c); if (n.has(path)) n.delete(path); else n.add(path); return n; });
  const run = async (paths: string[], buildOnly: boolean) => {
    if (busyRef.current || paths.length === 0) return;
    busyRef.current = true;
    const gen = ++cleanGen.current;
    setBusy(true);
    setFailure(undefined);
    try {
      const outcomes = await actions.clean(machine.id, paths, buildOnly);
      if (mounted.current && cleanGen.current === gen) setDone(outcomes);
    } catch (e) {
      if (mounted.current && cleanGen.current === gen) setFailure(workspacesErrorKey((e as { code?: string })?.code));
    } finally {
      if (cleanGen.current === gen) {
        busyRef.current = false;
        if (mounted.current) setBusy(false);
      }
    }
  };
  const freed = (done ?? []).reduce((n, o) => n + o.freedBytes, 0);
  const keptAfter = (done ?? []).filter((o) => o.action === 'kept');
  const row = (path: string, detail: string) => (
    <span className="grid min-w-0 flex-1" title={path}>
      <span className="wrap-anywhere font-medium"><bdi className="font-mono">{folderName(path)}</bdi></span>
      <span className="text-xs text-muted">{detail}</span>
    </span>
  );
  const sizeOf = (w: Workspace) => (w.sizeTruncated ? t('workspaces-size-at-least', { size: bytesLabel(w.sizeBytes) }) : bytesLabel(w.sizeBytes));
  return (
    <Dialog.Root open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content role="alertdialog" aria-describedby="workspaces-explain"
          onCloseAutoFocus={(event) => restoreDialogFocus(event, returnFocus, fallbackFocus)}
          onEscapeKeyDown={(e) => { if (busy) e.preventDefault(); }}
          onPointerDownOutside={(e) => { if (busy) e.preventDefault(); }}
          onInteractOutside={(e) => { if (busy) e.preventDefault(); }}
          onOpenAutoFocus={(e) => { e.preventDefault(); (e.currentTarget as HTMLElement).querySelector<HTMLElement>('[data-keep]')?.focus(); }}
          className="kit-dialog workspace-cleanup">
          <div className="flex items-start gap-3">
            <span aria-hidden className="kit-chip kit-tone-danger"><Icon name="trash" /></span>
            <div className="grid min-w-0 gap-1">
              <Dialog.Title className="m-0 text-base font-semibold tracking-normal text-ink normal-case">{t('workspaces-title', { name: isolated(machine.name) })}</Dialog.Title>
              <p id="workspaces-explain" className="muted m-0">{t('workspaces-explain')}</p>
            </div>
          </div>
          {failure && <p role="alert" className="m-0 text-sm text-danger">{t(failure)}</p>}
          {done ? (
            <div className="grid gap-2" data-done>
              <p className="m-0 text-sm">{t('workspaces-done', { size: bytesLabel(freed) })}</p>
              {keptAfter.length > 0 && <ul className="m-0 grid list-none gap-1 p-0">
                {keptAfter.map((o) => <li key={o.path} className="text-xs text-muted" title={o.path}><bdi className="font-mono">{folderName(o.path)}</bdi> · {t(keptKey(o.state, o.reason))}</li>)}
              </ul>}
              <div className="flex justify-end"><Button data-keep onClick={onClose}>{t('workspaces-close')}</Button></div>
            </div>
          ) : !list || (list.length === 0 && folders === undefined) ? (
            !failure && <p className="muted m-0 text-sm">{t('workspaces-loading', { name: isolated(machine.name) })}</p>
          ) : list.length === 0 && (folders ?? []).length === 0 ? (
            <p className="m-0 text-sm">{only === undefined ? t('workspaces-none', { name: isolated(machine.name) }) : t('workspaces-not-made')}</p>
          ) : (
            <>
              {goes.length > 0 && <section className="grid gap-2" aria-label={t('workspaces-can-go', { count: goes.length })}>
                <h3 className="m-0 text-sm font-semibold">{t('workspaces-can-go', { count: goes.length })}</h3>
                <ul className="workspace-cleanup__list m-0 grid list-none gap-2 p-0">
                  {goes.map((w) => (
                    <li key={w.path}><label className="forget-row">
                      <input type="checkbox" checked={chosen.has(w.path)} onChange={() => toggle(w.path)} />
                      {row(w.path, w.branch ? t('workspaces-branch', { branch: w.branch }) : '')}
                      <span className="text-xs text-muted">{sizeOf(w)}</span>
                    </label></li>
                  ))}
                </ul>
              </section>}
              {stays.length > 0 && <section className="grid gap-2" aria-label={t('workspaces-stays', { count: stays.length })}>
                <h3 className="m-0 text-sm font-semibold">{t('workspaces-stays', { count: stays.length })}</h3>
                <ul className="workspace-cleanup__list m-0 grid list-none gap-2 p-0">
                  {stays.map((w) => (
                    <li key={w.path}><div className="forget-row">
                      {row(w.path, t(keptKey(w.state, w.reason)))}
                      <span className="text-xs text-muted">{w.buildOutputBytes > 0 ? t('workspaces-build-output', { size: bytesLabel(w.buildOutputBytes) }) : sizeOf(w)}</span>
                    </div></li>
                  ))}
                </ul>
              </section>}
              {folders !== undefined && folders.length > 0 && <section className="grid gap-2" data-workspace-folders="" aria-label={t('workspaces-folders', { count: folders.length })}>
                <h3 className="m-0 text-sm font-semibold">{t('workspaces-folders', { count: folders.length })}</h3>
                <p className="muted m-0 text-xs">{t('workspaces-folders-explain')}</p>
                <ul className="workspace-cleanup__list m-0 grid list-none gap-2 p-0">
                  {folders.map((f) => f.keptKey ? (
                    <li key={f.path} data-workspace-folder={f.path}><div className="forget-row">
                      {row(f.path, t(f.keptKey))}
                    </div></li>
                  ) : (
                    <li key={f.path} data-workspace-folder={f.path}><label className="forget-row">
                      <input type="checkbox" checked={ticked.has(f.path)} disabled={busy} onChange={() => tick(f.path)} />
                      {row(f.path, t('workspaces-folder-goes', { names: f.removed.join(', ') }))}
                      <span className="text-xs text-muted">{bytesLabel(f.bytes)}</span>
                    </label></li>
                  ))}
                </ul>
              </section>}
              {folders === undefined && <p className="muted m-0 text-xs">{t('workspaces-folders-loading')}</p>}
              <div className="dialog-actions flex flex-wrap justify-end gap-2">
                <Button data-keep disabled={busy} onClick={onClose}>{t('workspaces-keep')}</Button>
                {buildPaths.length > 0 && <Button disabled={busy} data-clean-build="" onClick={() => void run(buildPaths, true)}>
                  {t('workspaces-clean-build', { size: bytesLabel(buildBytes) })}
                </Button>}
                {goes.length > 0 && <Button variant="danger" disabled={busy || picked.length === 0} onClick={() => void run(picked.map((w) => w.path), false)}>
                  <Icon name="trash" className="size-3.5" />{t('workspaces-remove', { count: picked.length, size: bytesLabel(frees) })}
                </Button>}
              </div>
            </>
          )}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
