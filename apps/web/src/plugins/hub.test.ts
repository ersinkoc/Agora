// Plugins installed on the hub (ADR-0114 decision 6, build step 3): the window lists them, fetches each package in pieces, checks it
// again as a file, and keeps each person's grants on the hub; a plugin the owner removed is gone at the next load; a version that asks for
// more is held until the person looks again; safe mode asks the hub nothing; and a development plugin never takes a hub plugin's grant.
import { createHash } from 'node:crypto';
import { describe, expect, it } from 'vitest';
import type { agora } from '../gen/agora.js';
import { CommandError, type CommandBody } from '../net/live';
import { type HubLink, fetchPackage } from './hub';
import { pluginLinkDelivery } from './linkDelivery';
import { checkPackage } from './package';
import { pluginPanels } from './registry';
import { createPluginStore } from './store';
import { ENTRY, baseManifest, bundle } from './testPackage';

const V = '0.3.39';
const sha = (b: Uint8Array) => createHash('sha256').update(b).digest('hex');

/** A hub as the Rust one answers (crates/agora-hub/src/plugins.rs), pieces of `piece` bytes. */
function fakeHub(piece = 100, bindLinks = true) {
  const installed = new Map<string, { version: string; caps: string[]; bytes: Uint8Array }>();
  const grants = new Map<string, { version: string; seen: string[]; granted: string[]; packageSha256?: string }>();
  const sent: string[] = [];
  let refuse = false;
  const link: HubLink = {
    async command(body: CommandBody): Promise<agora.v1.CommandOk.$Properties> {
      const kind = Object.keys(body)[0] ?? '';
      sent.push(kind);
      if (refuse) throw new Error('auth.forbidden');
      if (body.pluginList) {
        return { pluginList: { plugins: [...installed].map(([id, p]) => ({ pluginId: id, version: p.version, name: id, sha256: sha(p.bytes), size: p.bytes.length, capabilities: p.caps, installedMs: 1 })) } };
      }
      if (body.pluginFetch) {
        const f = body.pluginFetch;
        const p = installed.get(f.pluginId ?? '');
        if (!p || sha(p.bytes) !== f.sha256) throw new Error('plugin.not_found');
        const at = Number(f.offset ?? 0);
        return { pluginFetch: { pluginId: f.pluginId, sha256: f.sha256, totalSize: p.bytes.length, offset: at, data: p.bytes.slice(at, at + piece) } };
      }
      if (body.pluginGrantList) return { pluginGrantList: { grants: [...grants].map(([id, g]) => ({ pluginId: id, ...g })) } };
      if (body.pluginGrantSet) {
        const g = body.pluginGrantSet;
        const p = installed.get(g.pluginId ?? '');
        if (!p || p.version !== g.version || sha(p.bytes) !== g.sha256) throw new Error('plugin.not_found');
        grants.set(g.pluginId ?? '', {
          version: p.version, seen: p.caps, granted: p.caps.filter((c) => (g.granted ?? []).includes(c)),
          ...(bindLinks && p.caps.includes('links.handle') ? { packageSha256: sha(p.bytes) } : {}),
        });
        return { empty: {} };
      }
      if (body.pluginGrantRemove) { grants.delete(body.pluginGrantRemove.pluginId ?? ''); return { empty: {} }; }
      throw new Error('protocol.invalid_message');
    },
  };
  const install = (id: string, version: string, caps: string[]) => {
    const files = { 'panel.js': `${ENTRY}//${id}${version}` };
    installed.set(id, { version, caps, bytes: bundle(files, { manifest: baseManifest(files, { id, version, capabilities: caps }) }) });
  };
  return { link, install, installed, grants, sent, refuseAll: () => { refuse = true; } };
}

function tickets(label: string) {
  const files = { 'panel.js': ENTRY };
  const caps = ['agents.read', 'links.handle'];
  const manifest = baseManifest(files, {
    id: 'tickets', capabilities: caps, links: [{ id: 'ticket', panel: 'main', label, pattern: 'AB-[0-9]' }],
  });
  return { version: '1.0.0', caps, bytes: bundle(files, { manifest }) };
}

const ids = (s: ReturnType<typeof createPluginStore>) => s.state().plugins.map((p) => `${p.plugin.manifest.id}@${p.plugin.manifest.version}:${p.dev ? 'dev' : 'hub'}:${p.state}`);

describe('plugins installed on the hub', () => {
  it('are fetched in pieces, checked again, and offered only once the person shows them', async () => {
    const hub = fakeHub(64);
    hub.install('agents', '1.0.0', ['agents.read', 'theme.read']);
    const s = createPluginStore({ version: V });
    await s.attachHub(hub.link);
    expect(ids(s)).toEqual(['agents@1.0.0:hub:new']);
    expect(hub.sent.filter((k) => k === 'pluginFetch').length).toBeGreaterThan(3);
    // Not shown yet: no panel, nothing granted.
    expect(pluginPanels(s.state().plugins)).toEqual([]);
    expect(await s.regrant('agents', ['agents.read'])).toBe(true);
    expect(hub.grants.get('agents')).toEqual({ version: '1.0.0', seen: ['agents.read', 'theme.read'], granted: ['agents.read'] });
    expect(ids(s)).toEqual(['agents@1.0.0:hub:ready']);
    expect(s.state().plugins[0]?.granted).toEqual(['agents.read']);
    const panels = pluginPanels(s.state().plugins);
    expect(panels.map((p) => [p.id, p.plugin])).toEqual([['plugin.agents.main', { name: 'Demo', dev: false }]]);
  });

  it('keeps grants on the hub, so another window of the person reads them back', async () => {
    const hub = fakeHub();
    hub.install('agents', '1.0.0', ['agents.read', 'theme.read']);
    const first = createPluginStore({ version: V });
    await first.attachHub(hub.link);
    await first.regrant('agents', ['theme.read']);
    const second = createPluginStore({ version: V });
    await second.attachHub(hub.link);
    expect(ids(second)).toEqual(['agents@1.0.0:hub:ready']);
    expect(second.state().plugins[0]?.granted).toEqual(['theme.read']);
    // Stop showing: the hub forgets the grant and its panes close; it stays installed.
    expect(await second.hide('agents')).toBe(true);
    expect(hub.grants.has('agents')).toBe(false);
    expect(ids(second)).toEqual(['agents@1.0.0:hub:new']);
    expect(pluginPanels(second.state().plugins)).toEqual([]);
  });

  it('holds legacy hub links until review, and remembers a review that leaves links off', async () => {
    const hub = fakeHub();
    const installed = tickets('Ticket');
    const { caps } = installed;
    hub.installed.set('tickets', installed);
    hub.grants.set('tickets', { version: '1.0.0', seen: caps, granted: caps });
    const s = createPluginStore({ version: V });
    await s.attachHub(hub.link);
    expect(ids(s)).toEqual(['tickets@1.0.0:hub:ready']);
    expect(s.state().plugins[0]?.linkReviewPending).toBe(true);
    expect(s.state().plugins[0]?.granted).toEqual(['agents.read']);
    expect(await s.regrant('tickets', ['agents.read'])).toBe(true);
    expect(hub.grants.get('tickets')?.packageSha256).toBe(sha(installed.bytes));
    expect(s.state().plugins[0]?.linkReviewPending).toBe(false);
    expect(s.state().plugins[0]?.granted).toEqual(['agents.read']);
    expect(await s.regrant('tickets', ['agents.read', 'links.handle'])).toBe(true);
    expect(s.state().plugins[0]?.granted).toEqual(caps);
  });

  it('keeps links off when an older hub acknowledges the review without returning a binding', async () => {
    const hub = fakeHub(100, false);
    const installed = tickets('Ticket');
    hub.installed.set('tickets', installed);
    const s = createPluginStore({ version: V });
    await s.attachHub(hub.link);
    expect(await s.regrant('tickets', ['agents.read', 'links.handle'])).toBe(true);
    expect(hub.grants.get('tickets')?.granted).toEqual(installed.caps);
    expect(s.state().plugins[0]?.linkReviewPending).toBe(true);
    expect(s.state().plugins[0]?.granted).toEqual(['agents.read']);
  });

  it('rejects stale reviews and bindings on either side of a same-version package replacement', async () => {
    const hub = fakeHub();
    const old = tickets('Ticket');
    const next = tickets('Changed ticket');
    const caps = old.caps;
    const record = (bytes: Uint8Array) => ({ version: old.version, seen: caps, granted: caps, packageSha256: sha(bytes) });
    hub.installed.set('tickets', old);
    hub.grants.set('tickets', record(old.bytes));
    const s = createPluginStore({ version: V });
    await s.attachHub(hub.link);
    const reviewed = s.state().plugins[0]!.plugin;
    expect(s.state().plugins[0]?.granted).toEqual(caps);

    // The old package can finish loading while the grant read sees the replacement.
    hub.grants.set('tickets', record(next.bytes));
    await s.attachHub(hub.link);
    expect(s.state().plugins[0]?.granted).toEqual(['agents.read']);
    expect(s.state().plugins[0]?.linkReviewPending).toBe(true);

    // The replacement can finish loading while the grant read sees the old review.
    hub.installed.set('tickets', next);
    hub.grants.set('tickets', record(old.bytes));
    await s.attachHub(hub.link);
    expect(s.state().plugins[0]?.granted).toEqual(['agents.read']);
    expect(s.state().plugins[0]?.linkReviewPending).toBe(true);
    expect(await s.regrant('tickets', ['links.handle'], reviewed)).toBe(false);
    expect(hub.sent).not.toContain('pluginGrantSet');

    expect(await s.regrant('tickets', ['agents.read', 'links.handle'])).toBe(true);
    expect(s.state().plugins[0]?.granted).toEqual(caps);
  });

  it('still reports a saved review when the list reloads from the same hub while its binding is read back', async () => {
    const hub = fakeHub();
    const installed = tickets('Ticket');
    hub.installed.set('tickets', installed);
    let saved = false;
    let held = false;
    let release!: () => void;
    // The read-back that follows the grant is held; the reload's own grant read is not.
    const link: HubLink = {
      async command(body) {
        if (body.pluginGrantSet) saved = true;
        if (saved && body.pluginGrantList && !held) {
          held = true;
          await new Promise<void>((resolve) => { release = resolve; });
        }
        return hub.link.command(body);
      },
    };
    const s = createPluginStore({ version: V });
    await s.attachHub(link);
    const pending = s.regrant('tickets', ['agents.read', 'links.handle']);
    while (!held) await Promise.resolve();
    await s.attachHub(link);
    release();
    // The hub kept the review: the person is told so, and the window shows what the hub recorded.
    expect(await pending).toBe(true);
    expect(hub.grants.get('tickets')?.granted).toEqual(installed.caps);
    expect(s.state().plugins[0]?.granted).toEqual(installed.caps);
    expect(s.state().plugins[0]?.linkReviewPending).toBe(false);
  });

  it('discards pending terminal clicks when the cached package reconnects or its grant changes', async () => {
    const hub = fakeHub();
    const installed = tickets('Ticket');
    hub.installed.set('tickets', installed);
    const s = createPluginStore({ version: V });
    await s.attachHub(hub.link);
    await s.regrant('tickets', ['links.handle']);
    const target = { plugin: s.state().plugins[0]!.plugin, pane: 'p1', panel: 'main' };
    const payload = { text: 'AB-1', pattern_id: 'ticket' };
    const assertedEmpty = () => {
      const received: string[] = [];
      const disconnect = pluginLinkDelivery.connect(target, (link) => received.push(link.text));
      disconnect();
      expect(received).toEqual([]);
    };

    pluginLinkDelivery.offer(target, payload);
    await s.attachHub(hub.link);
    expect(s.state().plugins[0]?.plugin).toBe(target.plugin);
    assertedEmpty();

    pluginLinkDelivery.offer(target, payload);
    await s.regrant('tickets', []);
    assertedEmpty();
  });

  it('is gone at the next load once the owner removed it', async () => {
    const hub = fakeHub();
    hub.install('agents', '1.0.0', ['agents.read']);
    hub.install('tasks', '1.0.0', ['tasks.read']);
    const s = createPluginStore({ version: V });
    await s.attachHub(hub.link);
    expect(ids(s)).toEqual(['agents@1.0.0:hub:new', 'tasks@1.0.0:hub:new']);
    hub.installed.delete('agents');
    await s.attachHub(hub.link);
    expect(ids(s)).toEqual(['tasks@1.0.0:hub:new']);
    // Signed out: only development plugins are left.
    await s.attachHub(undefined);
    expect(ids(s)).toEqual([]);
  });

  it('holds a version that asks for more until the person looks again', async () => {
    const hub = fakeHub();
    hub.install('agents', '1.0.0', ['agents.read']);
    const s = createPluginStore({ version: V });
    await s.attachHub(hub.link);
    await s.regrant('agents', ['agents.read']);
    hub.install('agents', '1.1.0', ['agents.read', 'chat.read']);
    await s.attachHub(hub.link);
    expect(ids(s)).toEqual(['agents@1.1.0:hub:held']);
    expect(s.state().plugins[0]?.granted).toEqual([]);
    expect(pluginPanels(s.state().plugins)).toEqual([]);
    expect(await s.regrant('agents', ['agents.read'])).toBe(true);
    expect(ids(s)).toEqual(['agents@1.1.0:hub:ready']);
    expect(hub.grants.get('agents')?.version).toBe('1.1.0');
    // A version that asks for nothing more stays ready.
    hub.install('agents', '1.2.0', ['agents.read']);
    await s.attachHub(hub.link);
    expect(ids(s)).toEqual(['agents@1.2.0:hub:ready']);
  });

  it('leaves out a package whose digest differs from the list even when the grant and the pieces repeat the listed digest', async () => {
    const installed = tickets('Ticket');
    const listedSha = 'a'.repeat(64);
    expect(sha(installed.bytes)).not.toBe(listedSha);
    const hub: HubLink = {
      async command(body) {
        if (body.pluginList) {
          return { pluginList: { plugins: [{ pluginId: 'tickets', version: installed.version, sha256: listedSha, size: installed.bytes.length }] } };
        }
        if (body.pluginFetch) {
          const offset = Number(body.pluginFetch.offset ?? 0);
          return { pluginFetch: { pluginId: 'tickets', sha256: listedSha, offset, totalSize: installed.bytes.length, data: installed.bytes.slice(offset) } };
        }
        if (body.pluginGrantList) {
          return { pluginGrantList: { grants: [{ pluginId: 'tickets', version: installed.version, seen: installed.caps, granted: installed.caps, packageSha256: listedSha }] } };
        }
        return { pluginCatalogList: {} };
      },
    };
    const s = createPluginStore({ version: V });
    await s.attachHub(hub);
    expect(s.state().plugins).toEqual([]);
  });

  it('leaves out a package whose version differs from the list, and a grant the hub did not keep changes nothing', async () => {
    const hub = fakeHub();
    hub.install('agents', '1.0.0', ['agents.read']);
    hub.install('liar', '1.0.0', ['agents.read']);
    // The list says version 2.0.0, the package says 1.0.0: left out.
    const link: HubLink = {
      async command(body) {
        const ok = await hub.link.command(body);
        if (ok.pluginList?.plugins) ok.pluginList.plugins = ok.pluginList.plugins.map((p) => (p.pluginId === 'liar' ? { ...p, version: '2.0.0' } : p));
        return ok;
      },
    };
    const s = createPluginStore({ version: V });
    await s.attachHub(link);
    expect(ids(s)).toEqual(['agents@1.0.0:hub:new']);
    // A piece that does not add up, or a hub that does not have it: nothing.
    expect(await fetchPackage(hub.link, 'agents', '0'.repeat(64), 10)).toBeUndefined();
    expect(await fetchPackage(hub.link, 'agents', sha(hub.installed.get('agents')?.bytes ?? new Uint8Array()), 3)).toBeUndefined();
    // The owner replaced it meanwhile: the hub refuses the grant for the old version, and the window keeps what it had.
    hub.install('agents', '1.0.1', ['agents.read']);
    expect(await s.regrant('agents', ['agents.read'])).toBe(false);
    expect(ids(s)).toEqual(['agents@1.0.0:hub:new']);
    // Or put another package in under the same version (asking for more): the grant names the package shown, so it is refused too.
    hub.install('agents', '1.0.0', ['agents.read', 'chat.read']);
    expect(await s.regrant('agents', ['agents.read'])).toBe(false);
    expect(hub.grants.has('agents')).toBe(false);
  });

  it('means no hub plugins with an older hub, and asks the hub nothing in safe mode', async () => {
    const older = fakeHub();
    older.install('agents', '1.0.0', ['agents.read']);
    older.refuseAll();
    const s = createPluginStore({ version: V });
    await s.attachHub(older.link);
    expect(ids(s)).toEqual([]);
    const hub = fakeHub();
    hub.install('agents', '1.0.0', ['agents.read']);
    const safe = createPluginStore({ version: V, safe: true });
    await safe.attachHub(hub.link);
    expect(hub.sent).toEqual([]);
    expect(safe.state().plugins).toEqual([]);
  });

  it('lets a development plugin of the same id stand in for the hub one, with its own grant in this browser', async () => {
    const m = new Map<string, string>();
    const kv = { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), removeItem: (k: string) => void m.delete(k) };
    const hub = fakeHub();
    hub.install('agents', '1.0.0', ['agents.read']);
    const s = createPluginStore({ kv, version: V });
    await s.start();
    await s.attachHub(hub.link);
    await s.regrant('agents', ['agents.read']);
    const files = { 'panel.js': `${ENTRY}//dev` };
    const r = await checkPackage(bundle(files, { manifest: baseManifest(files, { id: 'agents', version: '2.0.0', capabilities: ['agents.read'] }) }), V);
    if (!r.ok) throw new Error(r.code);
    s.install(r.plugin, 'x', []);
    expect(ids(s)).toEqual(['agents@2.0.0:dev:ready']);
    expect(s.state().plugins[0]?.granted).toEqual([]);
    // The hub's is kept apart, listed as replaced, never run.
    expect(s.state().replaced.map((p) => `${p.plugin.manifest.id}@${p.plugin.manifest.version}`)).toEqual(['agents@1.0.0']);
    // Its grant is this browser's; the hub's record is untouched.
    await s.regrant('agents', ['agents.read']);
    expect(hub.sent.filter((k) => k === 'pluginGrantSet').length).toBe(1);
    expect(JSON.parse(m.get('agora.plugins.grants.v1') ?? '{}').agents.version).toBe('2.0.0');
    // Removed from this browser: the hub plugin is back, with the person's hub grant.
    s.remove('agents');
    expect(ids(s)).toEqual(['agents@1.0.0:hub:ready']);
    expect(s.state().replaced).toEqual([]);
  });
  it('keeps the hub plugins apart when a development plugin is reloaded on save', async () => {
    const m = new Map<string, string>();
    const kv = { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), removeItem: (k: string) => void m.delete(k) };
    const hub = fakeHub();
    hub.install('agents', '1.0.0', ['agents.read']);
    const s = createPluginStore({ kv, version: V });
    await s.start();
    await s.attachHub(hub.link);
    const dev = async (version: string) => {
      const files = { 'panel.js': `${ENTRY}//clock${version}` };
      const r = await checkPackage(bundle(files, { manifest: baseManifest(files, { id: 'clock', version, capabilities: [] }) }), V);
      if (!r.ok) throw new Error(r.code);
      return r.plugin;
    };
    s.install(await dev('1.0.0'), 'one', []);
    expect(s.replace(await dev('1.0.1'), 'two')).toBe(true);
    expect(ids(s)).toEqual(['clock@1.0.1:dev:ready', 'agents@1.0.0:hub:new']);
    // Only the development plugin is kept in this browser; the hub's is never written there.
    expect(JSON.parse(m.get('agora.plugins.dev.v1') ?? '[]')).toEqual([{ text: 'two' }]);
    // A hub plugin is not a development plugin to replace.
    const hubOne = s.state().plugins.find((p) => !p.dev)!.plugin;
    expect(s.replace(hubOne, 'x')).toBe(false);
    // Signed out: only the development plugin is left.
    await s.attachHub(undefined);
    expect(ids(s)).toEqual(['clock@1.0.1:dev:ready']);
  });
  it('ignores stale regrant and hide from an earlier hub connection after attachHub', async () => {
    const hub1 = fakeHub();
    hub1.install('agents', '1.0.0', ['agents.read', 'theme.read']);
    const hub2 = fakeHub();
    hub2.install('agents', '1.0.0', ['agents.read', 'theme.read']);
    let releaseSet!: () => void;
    let releaseRemove!: () => void;
    const link1: HubLink = {
      command(body) {
        if (body.pluginGrantSet) return new Promise((r) => { releaseSet = () => void hub1.link.command(body).then(r); });
        if (body.pluginGrantRemove) return new Promise((r) => { releaseRemove = () => void hub1.link.command(body).then(r); });
        return hub1.link.command(body);
      },
    };
    const s = createPluginStore({ version: V });
    await s.attachHub(hub2.link);
    await s.regrant('agents', ['theme.read']);
    await s.attachHub(link1);
    const pendingSet = s.regrant('agents', ['agents.read']);
    await s.attachHub(hub2.link);
    releaseSet();
    expect(await pendingSet).toBe(false);
    expect(s.state().plugins[0]?.granted).toEqual(['theme.read']);

    await s.attachHub(link1);
    const pendingHide = s.hide('agents');
    await s.attachHub(hub2.link);
    releaseRemove();
    expect(await pendingHide).toBe(false);
    expect(s.state().plugins[0]?.granted).toEqual(['theme.read']);
  });

  // F519014 (t-14027): a grant change the hub kept but whose answer was lost is not said to be refused: it may have been kept.
  it('says a grant change whose answer was lost may have been kept, and a refusal still fails', async () => {
    const hub = fakeHub();
    hub.install('agents', '1.0.0', ['agents.read', 'theme.read']);
    let after: (() => Error) | undefined;
    const link: HubLink = {
      async command(body) {
        const ok = await hub.link.command(body);
        if (after && (body.pluginGrantSet || body.pluginGrantRemove)) throw after();
        return ok;
      },
    };
    const s = createPluginStore({ version: V });
    await s.attachHub(link);
    after = () => new CommandError('node.offline', {}, true);
    expect(await s.regrant('agents', ['agents.read'])).toBe('unanswered');
    expect(hub.grants.get('agents')?.granted).toEqual(['agents.read']);
    // Nothing changes here: what the hub kept is read at the next load.
    expect(ids(s)).toEqual(['agents@1.0.0:hub:new']);
    after = undefined;
    expect(await s.regrant('agents', ['agents.read'])).toBe(true);
    after = () => new CommandError('node.timeout');
    expect(await s.hide('agents')).toBe('unanswered');
    expect(hub.grants.has('agents')).toBe(false);
    expect(ids(s)).toEqual(['agents@1.0.0:hub:ready']);
    // An answer that refuses is a refusal, a plain error too.
    after = () => new CommandError('rate_limited', { limit: '30' });
    expect(await s.hide('agents')).toBe(false);
    after = () => new Error('auth.forbidden');
    expect(await s.regrant('agents', ['theme.read'])).toBe(false);
  });

  // F519014: after a lost answer the window reads the person's grants again once the link is back, and only then; only the plugin whose
  // grant changed is replaced, a failed read changes nothing and is tried at the next return, and two returns at once ask once.
  it('reads the grants again when the link is back after a lost answer, and changes only what differs', async () => {
    const hub = fakeHub();
    hub.install('agents', '1.0.0', ['agents.read', 'theme.read']);
    hub.install('other', '1.0.0', ['theme.read']);
    let lose = false;
    let listFails = false;
    const link: HubLink = {
      async command(body) {
        if (listFails && body.pluginGrantList) throw new CommandError('node.offline', {}, true);
        const ok = await hub.link.command(body);
        if (lose && (body.pluginGrantSet || body.pluginGrantRemove)) throw new CommandError('node.offline', {}, true);
        return ok;
      },
    };
    const s = createPluginStore({ version: V });
    await s.attachHub(link);
    expect(await s.regrant('other', ['theme.read'])).toBe(true);
    const lists = () => hub.sent.filter((k) => k === 'pluginGrantList').length;
    const other = () => s.state().plugins.find((p) => p.plugin.manifest.id === 'other');
    const before = lists();
    await s.linkBack();
    expect(lists()).toBe(before);
    lose = true;
    expect(await s.regrant('agents', ['agents.read'])).toBe('unanswered');
    lose = false;
    expect(ids(s)).toEqual(['agents@1.0.0:hub:new', 'other@1.0.0:hub:ready']);
    const otherEntry = other();
    // The link comes back but the read fails: the list stays, and the next return asks again.
    listFails = true;
    await s.linkBack();
    expect(ids(s)).toEqual(['agents@1.0.0:hub:new', 'other@1.0.0:hub:ready']);
    expect(other()).toBe(otherEntry);
    listFails = false;
    // Two returns at once: one read.
    const asked = lists();
    await Promise.all([s.linkBack(), s.linkBack()]);
    expect(lists()).toBe(asked + 1);
    expect(ids(s)).toEqual(['agents@1.0.0:hub:ready', 'other@1.0.0:hub:ready']);
    expect(s.state().plugins[0]?.granted).toEqual(['agents.read']);
    expect(other()).toBe(otherEntry);
    // Once: the next return asks nothing.
    const again = lists();
    await s.linkBack();
    expect(lists()).toBe(again);
    // Stop showing whose answer was lost: the window stops showing it once the link is back; the other stays the same object.
    lose = true;
    expect(await s.hide('agents')).toBe('unanswered');
    lose = false;
    await s.linkBack();
    expect(ids(s)).toEqual(['agents@1.0.0:hub:new', 'other@1.0.0:hub:ready']);
    expect(pluginPanels(s.state().plugins).map((p) => p.id)).toEqual(['plugin.other.main']);
    expect(other()).toBe(otherEntry);
  });

  // F519014: a read of the grants that answers after the window attached another hub changes nothing there.
  it('drops a grants read again that answers after another hub was attached', async () => {
    const first = fakeHub();
    first.install('agents', '1.0.0', ['agents.read', 'theme.read']);
    let lose = false;
    let hold: ((v: void) => void) | undefined;
    const held = new Promise<void>((r) => { hold = r; });
    let gate = false;
    const link: HubLink = {
      async command(body) {
        if (gate && body.pluginGrantList) await held;
        const ok = await first.link.command(body);
        if (lose && body.pluginGrantSet) throw new CommandError('node.offline', {}, true);
        return ok;
      },
    };
    const s = createPluginStore({ version: V });
    await s.attachHub(link);
    lose = true;
    expect(await s.regrant('agents', ['agents.read'])).toBe('unanswered');
    lose = false;
    gate = true;
    const back = s.linkBack();
    // Meanwhile the window follows another hub, where the same plugin is installed and not shown.
    const second = fakeHub();
    second.install('agents', '1.0.0', ['agents.read', 'theme.read']);
    await s.attachHub(second.link);
    expect(ids(s)).toEqual(['agents@1.0.0:hub:new']);
    hold?.();
    await back;
    expect(ids(s)).toEqual(['agents@1.0.0:hub:new']);
  });
});
