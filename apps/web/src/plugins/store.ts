// The plugins this browser loaded for development (ADR-0114 decision 6, "Development"; docs/ux/plugins.md, "Development loading"). A
// package is loaded from a local file into this browser only, works without the hub, and is marked "development" wherever it shows. The
// package text and the person's grants are kept in this browser's storage; every start checks each package again, exactly as a new file.
// Nothing here is sent anywhere. In safe mode no plugin is checked or shown; the list of kept plugins is read only to name them, so
// the person can remove one from there.
//
// Build step 3 adds the plugins installed on the hub (`attachHub`, plugins/hub.ts): listed and fetched from the hub at each load, checked
// here again exactly as a file, with each person's grants kept by the hub. A plugin the owner removed is gone at the window's next load.
// A development plugin with the id of a hub plugin stands in for it in this browser (its own grants, in this browser's storage). The
// two never share a grant. In safe mode nothing is asked of the hub.
//
// Build step 4 adds the hub's community catalog (`catalog`): what the hub's owner can install, listed read only while the owner has it
// on. Nothing is installed from a window.
import type { Capability } from './capabilities';
import { type GrantRecord, type GrantState, grant, grantState, granted, readGrants } from './grants';
import { type Catalog, type HubLink, loadCatalogScreenshot, loadHubCatalog, loadHubGrants, loadHubPlugins, readHubGrants } from './hub';
import { pluginLinkDelivery } from './linkDelivery';
import { type CheckedPlugin, type PackageResult, MANIFEST, MAX_PACKAGE_BYTES, checkPackage, readManifest } from './package';
import { SAFE } from './safe';
import { answerLost } from '../net/requestKey';

export const DEV_KEY = 'agora.plugins.dev.v1';
export const GRANTS_KEY = 'agora.plugins.grants.v1';
export const MAX_DEV_PLUGINS = 4;

type KV = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;

export interface LoadedPlugin {
  readonly plugin: CheckedPlugin;
  /** A development plugin's package as it was loaded, kept so the next start can check it again; empty for a hub plugin. */
  readonly text: string;
  /** Loaded from a file into this browser ("development"), or installed on the hub (false). */
  readonly dev: boolean;
  /** Digest of a hub package this window fetched and checked. */
  readonly packageSha256?: string;
  readonly linkReviewPending?: boolean;
  readonly grant?: GrantRecord;
  readonly state: GrantState;
  /** What the frame is answered for. */
  readonly granted: readonly Capability[];
}
export interface PluginState {
  readonly plugins: readonly LoadedPlugin[];
  readonly safe: boolean;
  readonly ready: boolean;
  /** Hub plugins a development plugin of the same id stands in for in this browser: listed as replaced, never run. */
  readonly replaced: readonly LoadedPlugin[];
  /** The hub's community catalog (read only); undefined without a hub, from an older hub, and in safe mode. */
  readonly catalog?: Catalog;
}

function read(kv: KV | undefined, key: string): unknown {
  try { const s = kv?.getItem(key); return s ? JSON.parse(s) : undefined; } catch { return undefined; }
}
/** Writes, or says it could not (a full or blocked storage); what was loaded still holds for this visit. */
function write(kv: KV | undefined, key: string, value: unknown): boolean {
  try { if (value === undefined) kv?.removeItem(key); else kv?.setItem(key, JSON.stringify(value)); return true; } catch { return false; }
}

/** Whether two grants allow the same (the hub's form and the one this window made for a review differ only in what is not compared). */
const sameGrant = (a: GrantRecord | undefined, b: GrantRecord | undefined): boolean => {
  if (!a || !b) return a === b;
  const set = (xs: readonly string[]) => [...xs].sort().join('\n');
  return a.version === b.version && (a.packageSha256 ?? '') === (b.packageSha256 ?? '') && set(a.seen) === set(b.seen) && set(a.granted) === set(b.granted);
};

/** A grant command that failed: refused (`false`), or sent with no answer back, so the hub may have kept it (F519014). */
const lost = (e: unknown): false | 'unanswered' => (answerLost((e ?? {}) as { code?: string; unanswered?: boolean }) ? 'unanswered' : false);

export interface PluginStoreEnv { kv?: KV; version: string; safe?: boolean }

export function createPluginStore(env: PluginStoreEnv) {
  const safe = !!env.safe;
  let state: PluginState = Object.freeze({ plugins: Object.freeze([]), safe, ready: safe, replaced: Object.freeze([]) });
  const listeners = new Set<() => void>();
  // The development plugins and the hub's, kept apart; what is shown is both, a development one standing in for a hub one of its id.
  let devs: readonly LoadedPlugin[] = [];
  let hubs: readonly LoadedPlugin[] = [];
  let hub: HubLink | undefined;
  let hubTurn = 0;
  // F519014: a grant change whose answer was lost; the hub's grants are read again once the link is back (`linkBack`), one read at a time.
  let unsure = false;
  let rereading = false;
  let started = safe;
  let activeTouched: Set<string> | undefined;
  const cache = new Map<string, CheckedPlugin>();
  let catalog: Catalog | undefined;
  const show = () => {
    const shadowed = (h: LoadedPlugin) => devs.some((d) => d.plugin.manifest.id === h.plugin.manifest.id);
    state = Object.freeze({ plugins: Object.freeze([...devs, ...hubs.filter((h) => !shadowed(h))]), safe, ready: started, replaced: Object.freeze(hubs.filter(shadowed)), catalog });
    listeners.forEach((l) => l());
  };
  const set = (plugins: readonly LoadedPlugin[]) => { devs = Object.freeze([...plugins]); show(); };
  const grants = () => readGrants(read(env.kv, GRANTS_KEY));
  const entry = (plugin: CheckedPlugin, text: string, g: GrantRecord | undefined, packageSha256?: string): LoadedPlugin => {
    const m = plugin.manifest;
    const dev = packageSha256 === undefined;
    // A hub binding covers the checked package. A local grant still compares
    // its saved declarations. Hold just terminal links while a hub review is due.
    const bound = g !== undefined && g.packageSha256 === packageSha256 && g.seen.includes('links.handle');
    const linkReviewPending = !dev && !!m.links?.length && !bound;
    const manifest = dev ? m : {
      links: undefined,
      capabilities: linkReviewPending ? m.capabilities.filter((c) => c !== 'links.handle') : m.capabilities,
    };
    return Object.freeze({
      plugin, text, dev, packageSha256, linkReviewPending: linkReviewPending && g !== undefined,
      grant: g, state: grantState(manifest, g), granted: granted(manifest, g),
    });
  };
  // The development plugins this browser keeps: what is stored now, so another window's plugins stay (F519015's shape), and only
  // those whose manifest still reads (one that does not is skipped at start, so it holds no place); undefined when nothing is stored.
  const storedDevs = (): unknown[] | undefined => {
    const list = read(env.kv, DEV_KEY);
    return Array.isArray(list) ? list.filter((k) => manifestOf((k as { text?: unknown })?.text) !== undefined) : undefined;
  };
  const storedOthers = (id: string) => storedDevs()?.filter((k) => manifestOf((k as { text?: unknown })?.text)?.id !== id);
  // Keeps one development plugin onto what is stored now, in its place when it is there; this window's own list when nothing is stored.
  const keepDev = (id: string, text: string, own: readonly LoadedPlugin[]) => {
    const kept = storedDevs() ?? own.map((p) => ({ text: p.text }));
    const at = kept.findIndex((k) => manifestOf((k as { text?: unknown })?.text)?.id === id);
    return write(env.kv, DEV_KEY, at < 0 ? [...kept, { text }] : kept.map((k, i) => (i === at ? { text } : k)));
  };
  const devOf = (id: string) => devs.find((x) => x.plugin.manifest.id === id);
  const hubOf = (id: string) => (devOf(id) ? undefined : hubs.find((x) => x.plugin.manifest.id === id));
  const encode = (s: string) => new TextEncoder().encode(s);

  return {
    state: () => state,
    subscribe(l: () => void) { listeners.add(l); return () => { listeners.delete(l); }; },
    /** Reads what this browser kept and checks every package again; one that no longer passes is left out (and dropped). */
    async start(): Promise<void> {
      if (safe) return;
      const localTouched = new Set<string>();
      activeTouched = localTouched;
      const kept = read(env.kv, DEV_KEY);
      const g = grants();
      const out: LoadedPlugin[] = [];
      if (Array.isArray(kept)) {
        for (const k of kept.slice(0, MAX_DEV_PLUGINS)) {
          const text = (k as { text?: unknown })?.text;
          if (typeof text !== 'string') continue;
          const r = await checkPackage(encode(text), env.version);
          if (r.ok && !out.some((p) => p.plugin.manifest.id === r.plugin.manifest.id)) out.push(entry(r.plugin, text, g[r.plugin.manifest.id]));
        }
      }
      if (activeTouched === localTouched) activeTouched = undefined;
      const merged = [
        ...out.filter((p) => !localTouched.has(p.plugin.manifest.id)),
        ...devs.filter((d) => localTouched.has(d.plugin.manifest.id)),
      ];
      started = true;
      set(merged);
    },
    /** Checks a local file as a package (the install screen comes next). Its size is checked before it is read. */
    async check(file: Pick<File, 'size' | 'arrayBuffer'>): Promise<PackageResult & { text?: string }> {
      if (safe) return { ok: false, code: 'format' };
      if (file.size > MAX_PACKAGE_BYTES) return { ok: false, code: 'too-large' };
      const bytes = new Uint8Array(await file.arrayBuffer());
      const r = await checkPackage(bytes, env.version);
      return r.ok ? { ...r, text: new TextDecoder().decode(bytes) } : r;
    },
    /** Keeps a checked package with what the person allowed of it. A plugin with the same id is replaced. Returns whether this browser
     *  could keep it (otherwise it holds for this visit only), or 'full' when MAX_DEV_PLUGINS are loaded already. */
    install(plugin: CheckedPlugin, text: string, allow: readonly Capability[]): 'kept' | 'visit' | 'full' {
      const id = plugin.manifest.id;
      const others = devs.filter((p) => p.plugin.manifest.id !== id);
      if (others.length >= MAX_DEV_PLUGINS || (storedOthers(id)?.length ?? 0) >= MAX_DEV_PLUGINS) return 'full';
      activeTouched?.add(id);
      const g = grant(plugin.manifest, allow);
      const kept = write(env.kv, GRANTS_KEY, { ...grants(), [id]: g });
      const plugins = [...others, entry(plugin, text, g)];
      const stored = keepDev(id, text, plugins);
      set(plugins);
      return kept && stored ? 'kept' : 'visit';
    },
    /** The person looked at a plugin's capabilities (a hub plugin not shown yet, a held plugin, or "What it can see"). A development
     *  plugin's grant is kept in this browser at once; a hub plugin's by the hub, and it changes here only once the hub kept it (false
     *  when it did not; `'unanswered'` (F519014) when the link ended before its answer: it may have kept it, nothing changes here). */
    async regrant(id: string, allow: readonly Capability[], reviewed?: CheckedPlugin): Promise<boolean | 'unanswered'> {
      const d = devOf(id);
      if (d) {
        if (reviewed && reviewed !== d.plugin) return false;
        const g = grant(d.plugin.manifest, allow);
        write(env.kv, GRANTS_KEY, { ...grants(), [id]: g });
        set(devs.map((x) => (x === d ? entry(d.plugin, d.text, g) : x)));
        return true;
      }
      const h = hubOf(id);
      const turn = hubTurn;
      const link = hub;
      const sha256 = h?.packageSha256;
      if (!h || !link || !sha256 || (reviewed && reviewed !== h.plugin)) return false;
      const m = h.plugin.manifest;
      const g = grant(m, allow);
      try { await link.command({ pluginGrantSet: { pluginId: m.id, version: m.version, granted: [...g.granted], sha256 } }); } catch (e) { const r = lost(e); unsure ||= !!r; return r; }
      if (turn !== hubTurn) return false;
      pluginLinkDelivery.discard(h.plugin);
      const saved = entry(h.plugin, '', g, sha256);
      hubs = hubs.map((x) => (x.plugin === h.plugin ? saved : x));
      show();
      if (m.links?.length) {
        // An older hub can acknowledge a grant without recording its binding.
        const recorded = (await loadHubGrants(link))[id];
        // The list was read again meanwhile: from the same hub the review is kept and what the reload shows is current; from another
        // one, this review is not that hub's.
        if (turn !== hubTurn || hubOf(id) !== saved) return hub === link;
        if (recorded) {
          hubs = hubs.map((x) => (x === saved ? entry(h.plugin, '', recorded, sha256) : x));
          show();
        }
      }
      return true;
    },
    /** The person stops showing a hub plugin: the hub forgets their grant, and its panes close (it stays installed for everyone else).
     *  `'unanswered'` as for `regrant`. */
    async hide(id: string): Promise<boolean | 'unanswered'> {
      const h = hubOf(id);
      const turn = hubTurn;
      if (!h || !hub) return false;
      try { await hub.command({ pluginGrantRemove: { pluginId: id } }); } catch (e) { const r = lost(e); unsure ||= !!r; return r; }
      if (turn !== hubTurn) return false;
      pluginLinkDelivery.discard(h.plugin);
      hubs = hubs.map((x) => (x.plugin === h.plugin ? entry(h.plugin, '', undefined, h.packageSha256) : x));
      show();
      return true;
    },
    /** Follows the hub this window is connected to: the plugins installed there and this person's grants, read and checked now (each
     *  connection, so a plugin the owner removed is gone and one added is offered), and the catalog's entries. `undefined` (signed
     *  out) leaves only the development plugins. Nothing is asked in safe mode. */
    async attachHub(link: HubLink | undefined): Promise<void> {
      if (safe) return;
      const turn = ++hubTurn;
      hub = link;
      for (const { plugin } of hubs) pluginLinkDelivery.discard(plugin);
      hubs = [];
      catalog = undefined;
      show();
      if (!link) return;
      try {
        const [found, given, listed] = await Promise.all([loadHubPlugins(link, env.version, cache), loadHubGrants(link), loadHubCatalog(link)]);
        if (turn !== hubTurn) return;
        catalog = listed;
        hubs = found.map(({ plugin, info }) => entry(plugin, '', given[plugin.manifest.id], info.sha256));
        show();
      } catch {
        // Already cleared before awaiting; leave empty on failure.
      }
    },
    /** ADR-0120: screenshot `index` of catalog plugin `id`, from the hub this window follows; undefined without one, in safe mode, or
     *  when the hub refuses it. */
    async screenshot(id: string, index: number): Promise<{ src: string; alt: string } | undefined> {
      return safe || !hub ? undefined : loadCatalogScreenshot(hub, id, index);
    },
    /** The plugins this browser keeps, by their manifests only (nothing is checked or run): what safe mode lists for removal. */
    kept(): { id: string; name: string; version: string }[] {
      const list = read(env.kv, DEV_KEY);
      if (!Array.isArray(list)) return [];
      return list.flatMap((k) => { const m = manifestOf((k as { text?: unknown })?.text); return m ? [{ id: m.id, name: m.name, version: m.version }] : []; });
    },
    /** Forgets a development plugin: its package and its grant, in this browser and on screen, in safe mode too. A hub plugin is not
     *  removed from a window (the owner removes it on the hub; a person can stop showing it). */
    remove(id: string) {
      activeTouched?.add(id);
      const list = read(env.kv, DEV_KEY);
      const left = Array.isArray(list) ? list.filter((k) => manifestOf((k as { text?: unknown })?.text)?.id !== id) : [];
      write(env.kv, DEV_KEY, left.length ? left : undefined);
      const g = grants();
      delete g[id];
      write(env.kv, GRANTS_KEY, Object.keys(g).length ? g : undefined);
      set(devs.filter((p) => p.plugin.manifest.id !== id));
    },
    /** A development plugin's file changed and its new package passed the checks (reload on save, devReload.ts): it takes the loaded
     *  one's place with the grant the person gave, so its frames start again. A capability the person was never shown holds it, as
     *  any new version does. False when no plugin of its id is loaded. */
    replace(plugin: CheckedPlugin, text: string): boolean {
      // Only the development plugins: the hub's are kept apart (`hubs`), never written to this browser's storage.
      const p = devOf(plugin.manifest.id);
      if (safe || !p) return false;
      const plugins = devs.map((x) => (x === p ? entry(plugin, text, p.grant) : x));
      keepDev(plugin.manifest.id, text, plugins);
      set(plugins);
      return true;
    },
    /** The link to the hub is live again: after a grant change whose answer was lost, this window reads the person's grants again, so it
     *  shows what the hub kept without the person opening it again (F519014). Only a plugin whose grant is not the one shown takes the
     *  hub's (its panes start again, as after `regrant`); every other entry stays as it is. A read that fails changes nothing and is
     *  tried again at the next return. Nothing without a lost answer. */
    async linkBack(): Promise<void> {
      const link = hub;
      if (!unsure || !link || rereading) return;
      rereading = true;
      const turn = hubTurn;
      try {
        const given = await readHubGrants(link);
        if (turn !== hubTurn) return;
        unsure = false;
        let changed = false;
        hubs = hubs.map((x) => {
          const g = given[x.plugin.manifest.id];
          if (sameGrant(x.grant, g)) return x;
          changed = true;
          pluginLinkDelivery.discard(x.plugin);
          return entry(x.plugin, '', g, x.packageSha256);
        });
        if (changed) show();
      } catch {
        // Not read: still unsure, so the next return of the link asks again.
      } finally {
        rereading = false;
      }
    },
  };
}
export type PluginStore = ReturnType<typeof createPluginStore>;

/** A kept package's manifest, read as text without checking the package (only to name it); undefined for anything unreadable. */
function manifestOf(text: unknown) {
  try {
    if (typeof text !== 'string' || text.length > MAX_PACKAGE_BYTES * 2) return undefined;
    const files = (JSON.parse(text) as { files?: Record<string, unknown> })?.files;
    const b64 = files && Object.prototype.hasOwnProperty.call(files, MANIFEST) ? files[MANIFEST] : undefined;
    if (typeof b64 !== 'string') return undefined;
    const m = readManifest(JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(Uint8Array.from(atob(b64), (c) => c.charCodeAt(0)))));
    return m.ok ? m.manifest : undefined;
  } catch { return undefined; }
}

function storage(): KV | undefined {
  try { return typeof window !== 'undefined' ? window.localStorage : undefined; } catch { return undefined; }
}
export const AGORA_VERSION: string = typeof __AGORA_VERSION__ === 'string' ? __AGORA_VERSION__ : '0.0.0';
// In safe mode the store keeps its storage only to list and remove what is kept; it checks and shows nothing.
export const pluginStore: PluginStore = createPluginStore({ kv: storage(), version: AGORA_VERSION, safe: SAFE });
