// The plugins of this window, and the install screen (ADR-0114 decisions 3 and 6; docs/ux/plugins.md). Opened from the command palette
// ("Plugins"). It lists the plugins installed on the hub (each person chooses whether to show one, and what it may see; only the hub's
// owner adds or removes them, on the hub's machine) and those loaded from a local file into this browser only, for development. The
// install screen lists what a plugin asks to see in plain words and the person allows each one. Everything a plugin's name, author or
// licence says is shown as text, never as the window's own words. When the hub's owner has the community catalog on, its plugins not
// installed yet (or newer than the installed version) are listed read only, with the command the owner runs on the hub's machine:
// nothing is installed from a window (ADR-0114 decisions 6 and 7). A development plugin's file chosen with the picker that lets this
// page read it again is watched for this visit (reload on save, devReload.ts).
import * as Dialog from '../components/kit/Dialog';
import { useEffect, useId, useRef, useState } from 'react';
import { t } from '../i18n';
import { replaceHidden } from '../net/hidden';
import { Button } from '../components/kit';
import { PluginMark } from '../layout/Workspace';
import { type Capability, capabilityKey, isActionCapability, isPresentationCapability, isReadCapability } from './capabilities';
import { keyStore } from '../keys/store';

/** Remove takes the plugin's keybindings out of the file too (ADR-0114 Amendment B, B6): `plugin.<id>.…` entries. */
function removePlugin(id: string) {
  pluginStore.remove(id);
  const file = keyStore.state().file;
  const rest = file.entries.filter((e) => !e.command.startsWith(`plugin.${id}.`));
  if (rest.length !== file.entries.length) keyStore.set({ entries: rest });
}
import { type ReloadProblem, type WatchedFile, canWatchFiles, devReload, pickPackage, useDevReload } from './devReload';
import { type CatalogPlugin, compareVersions } from './hub';
import type { CheckedPlugin, PackageError } from './package';
import { unsafeAddress } from './safe';
import { pluginStore } from './store';
import { granted } from './grants';
import { loadAddress } from '../net/backCloses';
import { usePlugins } from './usePlugins';
import { usePluginPresentation } from './PluginPresentation';
import { pluginPresentation, presentationOrder } from './presentation';

const plain = (s: string) => replaceHidden(replaceHidden(s, '').replace(/[\t\n]/g, ''), '').slice(0, 100);
export const packageErrorText = (code: PackageError | 'full', detail?: string) => t(`plugin-error-${code}`, { detail: plain(detail ?? '') });
/** Why a development plugin's changed file was not loaded (reload on save). */
export const reloadProblemText = (name: string, p: ReloadProblem): string => t('plugin-reload-refused', {
  name,
  reason: p.code === 'other-id' ? t('plugin-reload-other-id', { id: plain(p.detail ?? '') })
    : p.code === 'unreadable' ? t('plugin-reload-unreadable')
      : packageErrorText(p.code, p.detail),
});

type Screen =
  | { at: 'list'; error?: string; note?: string }
  | { at: 'grant'; plugin: CheckedPlugin; text?: string; allow: Capability[]; dev: boolean; fresh?: boolean; watch?: { handle: WatchedFile; file: Pick<File, 'size' | 'lastModified'> } };

export function PluginsDialog({ onClose }: { onClose: () => void }) {
  const { plugins, safe, replaced, catalog } = usePlugins();
  const { muted, order } = usePluginPresentation();
  const ordered = presentationOrder(plugins, order, (p) => p.plugin.manifest.id);
  const orderedPlugins = ordered.filter((p) => p.state === 'ready' && (p.granted.includes('status.show') || p.granted.includes('links.handle')));
  const orderedIds = orderedPlugins.map((p) => p.plugin.manifest.id);
  const linksInOrder = orderedPlugins.some((p) => p.granted.includes('links.handle'));
  const reload = useDevReload();
  // The hub plugin a development plugin of this id stands in for (or would), by its name.
  const hubTwin = (id: string) => [...replaced, ...plugins].find((p) => !p.dev && p.plugin.manifest.id === id)?.plugin.manifest.name;
  const [screen, setScreen] = useState<Screen>({ at: 'list' });
  const screenGen = useRef(0);
  const saving = useRef(false);
  const loading = useRef(false);
  const mounted = useRef(true);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; screenGen.current++; saving.current = false; loading.current = false; };
  }, []);
  const goScreen = (next: Screen) => { screenGen.current++; setScreen(next); };
  const file = useRef<HTMLInputElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const titleId = useId();

  const checkFile = async (f: File, handle?: WatchedFile) => {
    const gen = screenGen.current;
    let r: Awaited<ReturnType<typeof pluginStore.check>>;
    try {
      r = await pluginStore.check(f);
    } catch {
      if (file.current) file.current.value = '';
      if (screenGen.current === gen) goScreen({ at: 'list', error: packageErrorText('format') });
      return;
    }
    if (file.current) file.current.value = '';
    if (screenGen.current !== gen) return;
    if (!r.ok) { goScreen({ at: 'list', error: packageErrorText(r.code, r.detail) }); return; }
    // A plugin loaded again keeps what the person allowed it, for the capabilities it still asks for.
    // A development plugin never takes a hub plugin's grant, even with the same id.
    const before = plugins.find((p) => p.dev && p.plugin.manifest.id === r.plugin.manifest.id)?.grant;
    const m = r.plugin.manifest;
    const linkKept = granted({ capabilities: ['links.handle'], links: m.links }, before).includes('links.handle');
    const allow = m.capabilities.filter((c) => before?.granted.includes(c) && (c !== 'links.handle' || linkKept));
    goScreen({ at: 'grant', plugin: r.plugin, text: r.text, allow, dev: true, ...(handle ? { watch: { handle, file: f } } : {}) });
  };
  const choose = async (f: File | undefined, handle?: WatchedFile) => {
    if (!f || loading.current) return;
    loading.current = true;
    const gen = screenGen.current;
    setBusy(true);
    try {
      await checkFile(f, handle);
    } finally {
      loading.current = false;
      if (mounted.current) setBusy(false);
    }
  };
  // The picker that lets this page read the file again where there is one (reload on save), else the file input.
  const load = async () => {
    if (loading.current) return;
    if (!canWatchFiles()) { file.current?.click(); return; }
    loading.current = true;
    const gen = screenGen.current;
    setBusy(true);
    try {
      const picked = await pickPackage(t('plugin-file-kind'));
      if (screenGen.current !== gen) return;
      if (picked === 'failed') file.current?.click();
      else if (picked) await checkFile(picked.file, picked.handle);
    } finally {
      loading.current = false;
      if (mounted.current) setBusy(false);
    }
  };
  const save = async (s: Extract<Screen, { at: 'grant' }>) => {
    if (saving.current) return;
    if (s.text === undefined) {
      saving.current = true;
      const gen = screenGen.current;
      try {
        const kept = await pluginStore.regrant(s.plugin.manifest.id, s.allow, s.plugin);
        if (screenGen.current !== gen) return;
        goScreen(kept === true ? { at: 'list' } : { at: 'list', error: t(kept === 'unanswered' ? 'plugin-grant-unanswered' : 'plugin-grant-failed') });
      } catch {
        if (screenGen.current === gen) goScreen({ at: 'list', error: t('plugin-grant-failed') });
      } finally {
        saving.current = false;
      }
      return;
    }
    const kept = pluginStore.install(s.plugin, s.text, s.allow);
    if (kept === 'full') { goScreen({ at: 'list', error: packageErrorText('full') }); return; }
    if (s.watch) devReload.watch(s.plugin.manifest.id, s.watch.handle, s.watch.file); else devReload.unwatch(s.plugin.manifest.id);
    goScreen({ at: 'list', note: t(kept === 'kept' ? 'plugin-added' : 'plugin-added-visit', { name: s.plugin.manifest.name }) });
  };

  return (
    <Dialog.Root open onOpenChange={(open) => { if (!open) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        {/* The dialog itself takes the focus when it opens, never one of its buttons: the Enter that chose "Plugins" in the palette
            must not press Remove or Done. */}
        <Dialog.Content aria-labelledby={titleId} aria-describedby={undefined} data-plugins-dialog="" tabIndex={-1}
          ref={content} onOpenAutoFocus={(e) => { e.preventDefault(); content.current?.focus(); }}
          className="fixed left-1/2 top-1/2 z-50 grid outline-none max-h-[calc(100dvh-2rem)] w-[min(32rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 gap-3 overflow-y-auto rounded-l border border-line bg-surface-1 p-5 shadow-card">
          {screen.at === 'list' ? <>
            <Dialog.Title id={titleId} className="m-0 text-base font-semibold normal-case tracking-normal text-ink">{t('plugins-title')}</Dialog.Title>
            <p className="m-0 text-muted">{t(safe ? 'plugins-safe' : 'plugins-intro')}</p>
            {/* In safe mode no plugin runs; what this browser keeps is listed by name only, to be removed. */}
            {safe && pluginStore.kept().length > 0 && <ul className="m-0 grid list-none gap-2 p-0">
              {pluginStore.kept().map((k) => (
                <li key={k.id} className="flex min-w-0 flex-wrap items-center gap-2 rounded-m border border-edge bg-surface-0 p-3" data-plugin-row={k.id}>
                  <span className="min-w-0 flex-1 truncate font-medium text-ink">{k.name}</span>
                  <span className="text-xs text-muted">{k.version}</span>
                  <Button size="sm" variant="danger-ghost" onClick={() => removePlugin(k.id)}>{t('plugin-remove')}</Button>
                </li>
              ))}
            </ul>}
            {plugins.length > 0 && <ul className="m-0 grid list-none gap-2 p-0">
              {ordered.map((p) => {
                const m = p.plugin.manifest;
                const position = orderedIds.indexOf(m.id);
                return (
                  <li key={m.id} className="grid gap-1.5 rounded-m border border-edge bg-surface-0 p-3" data-plugin-row={m.id}>
                    <div className="flex min-w-0 flex-wrap items-center gap-2">
                      <span className="min-w-0 truncate font-medium text-ink">{m.name}</span>
                      <PluginMark dev={p.dev} />
                      <span className="text-xs text-muted">{t('plugin-version-by', { version: m.version, author: m.author })}</span>
                      {!p.dev && <span className="text-xs text-muted" data-plugin-hub="">{t('plugin-from-hub')}</span>}
                    </div>
                    <p className="m-0 text-xs text-muted">{p.state === 'new' ? t('plugin-not-shown') : p.state === 'held' ? t('plugin-held') : t('plugin-sees', { count: p.granted.filter(isReadCapability).length })}</p>
                    {p.linkReviewPending && <p className="m-0 text-xs text-muted" data-plugin-link-review="">{t('plugin-link-review-needed')}</p>}
                    {p.dev && reload.watching.includes(m.id) && <p className="m-0 text-xs text-muted" data-plugin-reload={m.id}>{t('plugin-reload-on')}</p>}
                    {p.dev && reload.problems[m.id] && <p role="alert" className="m-0 text-xs text-danger">{reloadProblemText(m.name, reload.problems[m.id]!)}</p>}
                    <div className="flex flex-wrap gap-2">
                      <Button size="sm" onClick={() => goScreen({ at: 'grant', plugin: p.plugin, allow: [...p.granted], dev: p.dev, fresh: p.state === 'new' })}>{t(p.state === 'new' ? 'plugin-look' : p.state === 'held' || p.linkReviewPending ? 'plugin-review' : 'plugin-change')}</Button>
                      {/* A hub plugin is the owner's to remove, on the hub's machine; a person can stop showing it. */}
                      {p.dev ? <Button size="sm" variant="danger-ghost" onClick={() => removePlugin(m.id)}>{t('plugin-remove')}</Button>
                        : p.state !== 'new' && <Button size="sm" variant="danger-ghost" onClick={() => { const gen = screenGen.current; void pluginStore.hide(m.id).then((ok) => { if (screenGen.current === gen && ok !== true) goScreen({ at: 'list', error: t(ok === 'unanswered' ? 'plugin-grant-unanswered' : 'plugin-grant-failed') }); }, () => { if (screenGen.current === gen) goScreen({ at: 'list', error: t('plugin-grant-failed') }); }); }}>{t('plugin-hide')}</Button>}
                      {position >= 0 && orderedIds.length > 1 && <>
                        <Button size="sm" disabled={position === 0} onClick={() => pluginPresentation.move(orderedIds, m.id, -1)}>{t(linksInOrder ? 'plugin-order-up' : 'plugin-status-move-up')}</Button>
                        <Button size="sm" disabled={position === orderedIds.length - 1} onClick={() => pluginPresentation.move(orderedIds, m.id, 1)}>{t(linksInOrder ? 'plugin-order-down' : 'plugin-status-move-down')}</Button>
                      </>}
                    </div>
                    {p.state === 'ready' && p.granted.includes('notice.show') && <label className="touch-row flex items-center gap-2 text-xs">
                      <input type="checkbox" checked={muted.has(m.id)} onChange={(e) => pluginPresentation.mute(m.id, e.target.checked)} />
                      {t('plugin-notice-mute')}
                    </label>}
                  </li>
                );
              })}
            </ul>}
            {/* A hub plugin a development plugin stands in for here: still listed, marked as replaced in this browser, never run. */}
            {replaced.length > 0 && <ul className="m-0 grid list-none gap-2 p-0">
              {replaced.map((p) => (
                <li key={`hub:${p.plugin.manifest.id}`} className="grid gap-1.5 rounded-m border border-edge bg-surface-0 p-3" data-plugin-row={p.plugin.manifest.id} data-plugin-replaced="">
                  <div className="flex min-w-0 flex-wrap items-center gap-2">
                    <span className="min-w-0 truncate font-medium text-ink">{p.plugin.manifest.name}</span>
                    <PluginMark dev={false} />
                    <span className="text-xs text-muted">{t('plugin-version-by', { version: p.plugin.manifest.version, author: p.plugin.manifest.author })}</span>
                    <span className="text-xs text-muted">{t('plugin-from-hub')}</span>
                  </div>
                  <p className="m-0 text-xs text-muted">{t('plugin-replaced')}</p>
                </li>
              ))}
            </ul>}
            {!safe && catalog?.on && <a className="kit-btn kit-btn--ghost kit-btn--sm w-fit" href="#/catalog/plugins" onClick={onClose} data-gallery-link="">{t('catalog-gallery-open')}</a>}
            {!safe && catalog?.on && <CatalogList entries={catalog.entries} installed={(id) => [...plugins, ...replaced].find((p) => !p.dev && p.plugin.manifest.id === id)?.plugin.manifest.version} />}
            {!safe && !canWatchFiles() && <p className="m-0 text-xs text-muted" data-plugin-reload-unsupported="">{t('plugin-reload-unsupported')}</p>}
            {screen.error && <p role="alert" className="m-0 text-danger">{screen.error}</p>}
            {screen.note && <p role="status" className="m-0">{screen.note}</p>}
            <div className="mt-1 flex flex-wrap justify-end gap-2">
              {safe ? <Button onClick={() => loadAddress(unsafeAddress(location.href))}>{t('safe-mode-leave')}</Button>
                : <><input ref={file} type="file" accept=".json,application/json" className="sr-only" tabIndex={-1} aria-hidden data-plugin-file="" onChange={(e) => void choose(e.target.files?.[0])} />
                  <Button disabled={busy} onClick={() => void load()}>{t('plugin-load')}</Button></>}
              <Button variant="primary" onClick={onClose}>{t('plugins-done')}</Button>
            </div>
          </> : <Grant titleId={titleId} screen={screen} onChange={(allow) => setScreen({ ...screen, allow })} onCancel={() => goScreen({ at: 'list' })} onSave={() => void save(screen)} twin={screen.dev ? hubTwin(screen.plugin.manifest.id) : undefined} />}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

// The install screen: who made it, that it was loaded for development, what it can never do, each thing it asks to see, and then each
// thing it asks to do (ADR-0114 Amendment B: only right after the person clicks or types in its pane).
function Grant({ titleId, screen, onChange, onCancel, onSave, twin }: { titleId: string; screen: Extract<Screen, { at: 'grant' }>; onChange: (allow: Capability[]) => void; onCancel: () => void; onSave: () => void; twin?: string }) {
  const m = screen.plugin.manifest;
  const toggle = (c: Capability, on: boolean) => onChange(m.capabilities.filter((x) => (x === c ? on : screen.allow.includes(x))));
  const sees = m.capabilities.filter(isReadCapability);
  const does = m.capabilities.filter((c) => isActionCapability(c) || isPresentationCapability(c) || c === 'links.handle');
  const choice = (c: Capability) => (
    <label key={c} className="touch-row flex items-start gap-2">
      <input type="checkbox" className="mt-0.5 size-4 flex-none" checked={screen.allow.includes(c)} onChange={(e) => toggle(c, e.target.checked)} data-cap={c} />
      <span>{t(capabilityKey(c))}
        {c === 'links.handle' && m.links?.map((link) => <span key={link.id} className="mt-0.5 block wrap-anywhere text-xs text-muted">{link.label} · <code>{link.pattern}</code></span>)}
        {/* B6: the commands it would add, by name, as the plugin's own text. */}
        {c === 'commands.add' && m.commands.length > 0 && <span className="mt-0.5 block text-xs text-muted" data-plugin-commands="">{m.commands.map((x) => x.name).join(' · ')}</span>}
      </span>
    </label>
  );
  return <>
    <Dialog.Title id={titleId} className="m-0 text-base font-semibold normal-case tracking-normal text-ink">{t(screen.fresh === false ? 'plugin-grant-title-edit' : screen.dev ? 'plugin-grant-title' : 'plugin-grant-title-hub', { name: m.name })}</Dialog.Title>
    <div className="flex flex-wrap items-center gap-2 text-xs text-muted">
      <PluginMark dev={screen.dev} />
      {!screen.dev && <span>{t('plugin-from-hub')}</span>}
      <span>{t('plugin-version-by', { version: m.version, author: m.author })}</span>
      <span>{t('plugin-licence', { licence: m.licence })}</span>
    </div>
    {twin !== undefined && <p className="m-0" role="note" data-plugin-replaces="">{t('plugin-replaces-hub', { name: twin })}</p>}
    <p className="m-0 text-muted">{t('plugin-grant-never')}</p>
    {sees.length === 0 ? <p className="m-0">{t('plugin-grant-nothing')}</p> : <fieldset className="m-0 grid gap-2 border-0 p-0" data-plugin-grants="">
      <legend className="mb-1 p-0 font-medium text-ink">{t('plugin-grant-asks')}</legend>
      {sees.map(choice)}
    </fieldset>}
    {does.length > 0 && <fieldset className="m-0 grid gap-2 border-0 p-0" data-plugin-grants-do="">
      <legend className="mb-1 p-0 font-medium text-ink">{t('plugin-grant-does')}</legend>
      {does.map(choice)}
    </fieldset>}
    <div className="mt-1 flex flex-wrap justify-end gap-2">
      <Button onClick={onCancel}>{t('plugin-cancel')}</Button>
      <Button variant="primary" onClick={onSave} data-plugin-save="">{t(screen.text !== undefined ? 'plugin-add' : screen.fresh ? 'plugin-show' : 'plugin-save')}</Button>
    </div>
  </>;
}

// The hub's community catalog, read only: what is not installed on the hub (or is newer there), what each asks to see, and the command
// the hub's owner runs on the hub's machine. The command is plain text to copy; nothing here installs.
function CatalogList({ entries, installed }: { entries: readonly CatalogPlugin[]; installed: (id: string) => string | undefined }) {
  const offered = entries.flatMap((e) => {
    const have = installed(e.id);
    if (have !== undefined && compareVersions(e.version, have) <= 0) return [];
    return [{ e, upgrade: have !== undefined }];
  });
  return <section className="grid gap-2" data-plugin-catalog="">
    <h3 className="m-0 text-sm font-semibold normal-case tracking-normal text-ink">{t('plugin-catalog-title')}</h3>
    <p className="m-0 text-xs text-muted">{t(offered.length ? 'plugin-catalog-intro' : 'plugin-catalog-none')}</p>
    {offered.length > 0 && <ul className="m-0 grid list-none gap-2 p-0">
      {offered.map(({ e, upgrade }) => {
        const command = `agora hub plugins ${upgrade ? 'upgrade' : 'install'} ${e.id}`;
        return (
          <li key={e.id} className="grid gap-1.5 rounded-m border border-edge bg-surface-0 p-3" data-catalog-row={e.id}>
            <div className="flex min-w-0 flex-wrap items-center gap-2">
              <span className="min-w-0 truncate font-medium text-ink">{e.name}</span>
              <span className="text-xs text-muted">{t('plugin-version-by', { version: e.version, author: e.author })}</span>
              <span className="text-xs text-muted">{t('plugin-licence', { licence: e.licence })}</span>
            </div>
            {e.description && <p className="m-0 text-xs text-muted">{e.description}</p>}
            <p className="m-0 text-xs">{e.capabilities.length || e.unknown ? t('plugin-catalog-asks', { what: [...e.capabilities.map((c) => t(capabilityKey(c))), ...(e.unknown ? [t('plugin-catalog-unknown', { count: e.unknown })] : [])].join('; ') }) : t('plugin-grant-nothing')}</p>
            <p className="m-0 text-xs text-muted">{t(upgrade ? 'plugin-catalog-upgrade-how' : 'plugin-catalog-install-how')}</p>
            <code className="break-all font-mono text-caption text-muted select-all" data-catalog-command="">{command}</code>
          </li>
        );
      })}
    </ul>}
  </section>;
}

/** In safe mode, a note that says so, with the way out. In the main window it is a part of the status line (`bar`), so it covers
 *  nothing (t-395: floating at the bottom it lay over the composer's send button at 1200×800); on the other pages it floats at the
 *  bottom of the window, and the floating one hides itself while a status-line one is on the page (`app.css`). */
export function SafeModeNote({ bar = false }: { bar?: boolean }) {
  const leave = () => loadAddress(unsafeAddress(location.href));
  if (bar) {
    return (
      <span role="status" data-safe-mode="bar" className="inline-flex min-w-0 items-center gap-2">
        <span className="truncate">{t('safe-mode-on')}</span>
        <button type="button" className="shrink-0 text-accent hover:underline" onClick={leave}>{t('safe-mode-leave')}</button>
      </span>
    );
  }
  return (
    <div role="status" data-safe-mode="float" className="fixed bottom-8 start-1/2 z-30 flex -translate-x-1/2 items-center gap-3 rounded-s border border-line bg-surface-1 py-1.5 pe-1.5 ps-4 text-xs text-ink shadow-card rtl:translate-x-1/2">
      <span>{t('safe-mode-on')}</span>
      <Button size="sm" onClick={leave}>{t('safe-mode-leave')}</Button>
    </div>
  );
}
