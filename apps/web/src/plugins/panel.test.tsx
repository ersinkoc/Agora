// @vitest-environment jsdom
// A plugin panel in the window (ADR-0114 decisions 2 and 4; layout.md, "Host-set facts"): the window's pane bar names it with the plugin's
// own name as plain text and the "plugin" marker (on a tab too), it is offered in Show… and the chooser by that name, its frame is
// sandboxed with scripts only, a pane naming a plugin panel this window does not have shows the placeholder, and a plugin never stands
// in for a built-in panel. Safe mode and the frame's page policy are checked here too.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { act, useLayoutEffect } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { AnswerGuard } from '../components/useAnswerGuard';
import { BUILTIN_REGISTRY, type HostActions } from '../layout/builtinPanels';
import { workspaceOf, type Workspace as WorkspaceState } from '../layout/engine';
import { type PanelDef, type PanelRegistry, type PanelState, type PluginHost, panelRegistry } from '../layout/panels';
import type { Action } from '../layout/engine';
import { drafts } from './drafts';
import { LAYOUT_VERSION, type LayoutNode } from '../layout/tree';
import { Workspace, panelName } from '../layout/Workspace';
import { PluginFrame } from './PluginFrame';
import { MAX_WATCHES } from './protocol';
import { viewOf } from './projection';
import { FRAME_POLICY, FRAME_SANDBOX, frameUrl } from './frameDoc';
import { checkPackage } from './package';
import { pluginPanels, withPlugins } from './registry';
import { isSafe, isSafeKey, safeAddress, unsafeAddress } from './safe';
import type { LoadedPlugin } from './store';
import { ENTRY, baseManifest, bundle } from './testPackage';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.querySelectorAll('[role=menu]').forEach((m) => m.remove()); });

const agent = (id: string, name: string): AgentTileModel => ({ id, name, accent: 'var(--agent-teal)', machine: 'Laptop', workspace: 'proj', project: 'proj', state: 'working', preview: '' });
const fleet = [agent('n/a', 'claude · amber')];
const state: PanelState = Object.freeze({ fleet, machines: [], approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: 0, link: 'live' as const });
const none = () => {};
const actions: HostActions = Object.freeze({ openAgent: none, openFromHome: none, openTool: none, review: none, history: none, browse: none, showNeeds: none, showChanges: none, dismiss: none, answers: {} as AnswerGuard, chat: {} });
const ws = (root: LayoutNode): WorkspaceState => workspaceOf({ version: LAYOUT_VERSION, root });
const pane = (id: string, panel: string) => ({ type: 'pane' as const, id, panel });

async function loaded(name: string, extra: Record<string, unknown> = {}): Promise<LoadedPlugin> {
  const files = { 'panel.js': ENTRY };
  const r = await checkPackage(bundle(files, { manifest: baseManifest(files, { name, ...extra }) }), '0.3.39');
  if (!r.ok) throw new Error(r.code);
  return { plugin: r.plugin, text: '', dev: true, state: 'ready', granted: ['agents.read'] };
}
function draw(start: WorkspaceState, panels: PanelRegistry) {
  act(() => root.render(<div style={{ position: 'relative', width: 800, height: 600 }}>
    <Workspace ws={start} dispatch={() => {}} fleet={fleet} bindings={{ attention: new Map() }} narrow={false} panels={panels} state={state} sources={{}} actions={actions}
      terminalFor={() => ({ connect: () => ({ sendInput() {}, resize() {}, close() {} }) })} welcome={<p data-welcome>welcome</p>} />
  </div>));
}

describe('a plugin panel in the window', () => {
  it('hears the frame’s single boot before passive effects run', async () => {
    const p = await loaded('Meter');
    const view = viewOf({ pane: 'p1', kind: 'global', fleet, boards: [], now: 0 });
    const post = vi.fn();
    function EarlyBoot() {
      // Child layout effects have run. Deliver the loader's one message before the passive effects.
      useLayoutEffect(() => {
        const source = host.querySelector('iframe')!.contentWindow!;
        source.postMessage = post;
        window.dispatchEvent(new MessageEvent('message', { source, data: { agora: 1, type: 'boot' } }));
      }, []);
      return <PluginFrame plugin={p.plugin} panel={p.plugin.manifest.panels[0]!} granted={p.granted} view={view} dev />;
    }
    act(() => root.render(<EarlyBoot />));
    expect(post).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ type: 'load' }), '*');
  });

  it('is named by the plugin\'s own name as text, never as one of the window\'s words, with the marker beside it', async () => {
    // A plugin named like a Fluent key of the window ("Needs you") is shown as exactly that text.
    const reg = withPlugins(BUILTIN_REGISTRY, [await loaded('attention-title')]);
    expect(panelName(reg, 'plugin.demo.main')).toBe('attention-title');
    draw(ws({ type: 'split', direction: 'row', ratios: [0.5, 0.5], children: [pane('p1', 'plugin.demo.main'), pane('p2', 'usage')] }), reg);
    const bar = host.querySelector('.pane-bar') as HTMLElement;
    expect(bar.querySelector('[data-pane-name]')?.textContent).toBe('attention-title');
    expect(bar.querySelector('[data-plugin-mark]')?.textContent).toBe('Plugin development');
    expect(host.textContent).not.toContain('Needs you');
    // Only the plugin's pane has the marker.
    expect(host.querySelectorAll('[data-plugin-mark]')).toHaveLength(1);
  });

  it('keeps the marker on its tab in a tab group', async () => {
    const reg = withPlugins(BUILTIN_REGISTRY, [await loaded('Agents at a glance')]);
    draw(ws({ type: 'split', direction: 'row', ratios: [0.5, 0.5], children: [{ type: 'tabs', active: 1, children: [pane('p1', 'plugin.demo.main'), pane('p3', 'usage')] }, pane('p2', 'tasks')] }), reg);
    const tab = host.querySelector('#tab-p1') as HTMLElement;
    expect(tab.textContent).toContain('Agents at a glance');
    expect(tab.querySelector('[data-plugin-mark]')).not.toBeNull();
  });

  it('is offered in the empty pane\'s chooser by its name', async () => {
    const reg = withPlugins(BUILTIN_REGISTRY, [await loaded('Agents at a glance')]);
    draw(ws({ type: 'split', direction: 'row', ratios: [0.5, 0.5], children: [pane('p1', 'empty'), pane('p2', 'usage')] }), reg);
    expect([...host.querySelectorAll('button.ide-chip')].map((b) => b.textContent)).toContain('Agents at a glance');
  });

  it('draws a frame with scripts only and nothing else of the window\'s', async () => {
    const reg = withPlugins(BUILTIN_REGISTRY, [await loaded('Demo')]);
    draw(ws({ type: 'split', direction: 'row', ratios: [0.5, 0.5], children: [pane('p1', 'plugin.demo.main'), pane('p2', 'usage')] }), reg);
    const frame = host.querySelector('iframe') as HTMLIFrameElement;
    expect(frame.getAttribute('sandbox')).toBe('allow-scripts');
    expect(frame.getAttribute('src')).toBe('/plugin-frame.html');
    expect(frame.getAttribute('referrerpolicy')).toBe('no-referrer');
    expect(frame.closest('[data-pane]')?.getAttribute('data-pane')).toBe('p1');
    expect(FRAME_SANDBOX).toBe('allow-scripts');
    const src = readFileSync(join(__dirname, 'PluginFrame.tsx'), 'utf8') + readFileSync(join(__dirname, 'frameDoc.ts'), 'utf8');
    for (const flag of ['allow-same-origin', 'allow-forms', 'allow-popups', 'allow-modals', 'allow-top-navigation', 'allow-downloads']) expect(src.includes(`"${flag}`) || src.includes(`'${flag}`), flag).toBe(false);
  });

  it('keeps the frame inert until the person clicks into it, and inert again once they click elsewhere', async () => {
    const reg = withPlugins(BUILTIN_REGISTRY, [await loaded('Demo')]);
    draw(ws({ type: 'split', direction: 'row', ratios: [0.5, 0.5], children: [pane('p1', 'plugin.demo.main'), pane('p2', 'usage')] }), reg);
    const frame = () => host.querySelector('iframe') as HTMLIFrameElement;
    const box = host.querySelector('[data-plugin-box]') as HTMLElement;
    expect(frame().hasAttribute('inert')).toBe(true);
    expect(box.getAttribute('aria-label')).toBe('Demo (plugin): click or press Enter to use it');
    act(() => { box.dispatchEvent(new Event('pointerdown', { bubbles: true })); });
    expect(frame().hasAttribute('inert')).toBe(false);
    act(() => { (host.querySelector('[data-pane="p2"]') as HTMLElement).dispatchEvent(new Event('pointerdown', { bubbles: true })); });
    expect(frame().hasAttribute('inert')).toBe(true);
    // Enter on the frame's box is the keyboard's way in.
    act(() => { box.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); });
    expect(frame().hasAttribute('inert')).toBe(false);
  });

  it('offers safe mode in a plugin pane\'s menu', async () => {
    const reg = withPlugins(BUILTIN_REGISTRY, [await loaded('Demo')]);
    draw(ws({ type: 'split', direction: 'row', ratios: [0.5, 0.5], children: [pane('p1', 'plugin.demo.main'), pane('p2', 'usage')] }), reg);
    const menus = [...host.querySelectorAll('button[aria-haspopup]')] as HTMLButtonElement[];
    act(() => { menus[0]?.click(); });
    const items = [...document.querySelectorAll('[role=menuitem]')].map((x) => x.textContent);
    expect(items).toContain('Open in safe mode');
    act(() => { (document.activeElement as HTMLElement | null)?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
  });

  it('shows the placeholder for a plugin panel this window does not have, and never replaces a built-in', async () => {
    draw(ws({ type: 'split', direction: 'row', ratios: [0.5, 0.5], children: [pane('p1', 'plugin.gone.main'), pane('p2', 'usage')] }), BUILTIN_REGISTRY);
    // Named in plain words, never by its internal id (visual-language.md, "UI vocabulary"): its bar says it is a plugin's panel.
    const placeholder = host.querySelector('[data-pane="p1"]')?.textContent ?? '';
    expect(placeholder).toContain(t('layout-panel-plugin-missing'));
    expect([...host.querySelectorAll('[data-pane-name]')].map((n) => n.textContent)).toContain(t('layout-panel-plugin'));
    expect(placeholder).not.toContain('plugin.gone.main');
    expect(host.querySelector('iframe')).toBeNull();
    const p = await loaded('Demo', { panels: [{ id: 'approvals', kind: 'global' }] });
    const reg = withPlugins(BUILTIN_REGISTRY, [p, p]);
    expect(reg.get('approvals')).toStrictEqual(BUILTIN_REGISTRY.get('approvals'));
    for (const id of BUILTIN_REGISTRY.ids) { expect(reg.get(id)?.render, id).toBe(BUILTIN_REGISTRY.get(id)?.render); expect(reg.get(id)?.plugin, id).toBeUndefined(); }
    expect(pluginPanels([p, p]).map((d) => d.id)).toEqual(['plugin.demo.approvals', 'plugin.demo.approvals']);
    expect(reg.ids.filter((id) => id.startsWith('plugin.'))).toEqual(['plugin.demo.approvals']);
    // No plugin panel stands alone without the bar or draws a terminal.
    for (const d of pluginPanels([p])) expect([d.lone, d.streams]).toEqual([false, false]);
  });
});

describe('the frame\'s page', () => {
  // A Rust string constant of web.rs, its line continuations joined.
  // A Windows checkout (core.autocrlf) has CRLF line ends; the line continuations are matched with LF.
  const rs = readFileSync(join(__dirname, '../../../../crates/agora-hub/src/web.rs'), 'utf8').replace(/\r\n/g, '\n');
  const constant = (name: string) => {
    const m = new RegExp(`const ${name}: &str = "((?:[^"\\\\]|\\\\.)*)";`, 's').exec(rs);
    return m?.[1]?.replace(/\\\n\s*/g, '');
  };

  it('is served by the hub under the policy the window expects, and the window frames only its own origin', () => {
    expect(constant('PLUGIN_FRAME_CSP')).toBe(FRAME_POLICY);
    expect(constant('PLUGIN_FRAME_PATH')).toBe(`/${'plugin-frame.html'}`);
    expect(frameUrl('/')).toBe(constant('PLUGIN_FRAME_PATH'));
    expect(frameUrl('/app')).toBe('/app/plugin-frame.html');
    const app = constant('APP_CSP') ?? '';
    expect(app).toContain("frame-src 'self'");
    expect(app).toContain("frame-ancestors 'none'");
    // t-5245: no plugin-like content, no base and no form that leaves the window, even if an HTML sink ever appears.
    for (const d of ["object-src 'none'", "base-uri 'none'", "form-action 'none'"]) expect(app).toContain(d);
    // The window's own policy is not loosened for plugins: no blob scripts, no other frames.
    expect(app).not.toContain('blob:');
    expect(app).not.toMatch(/script-src/);
    for (const d of ["sandbox allow-scripts", "default-src 'none'", "connect-src 'none'", "frame-src 'none'", "form-action 'none'", "base-uri 'none'", "frame-ancestors 'self'"]) expect(FRAME_POLICY).toContain(d);
  });

  it('holds the same policy in the page itself, without what only a header can say, and runs only the loader', () => {
    const html = readFileSync(join(__dirname, '../../public/plugin-frame.html'), 'utf8');
    const doc = new DOMParser().parseFromString(html, 'text/html');
    const first = doc.head.firstElementChild as HTMLMetaElement;
    expect(first.httpEquiv).toBe('Content-Security-Policy');
    expect(first.content).toBe(FRAME_POLICY.replace('sandbox allow-scripts; ', '').replace("; frame-ancestors 'self'", ''));
    expect([...doc.scripts].map((x) => x.getAttribute('src'))).toEqual(['plugin-frame.js']);
    expect(doc.body.innerHTML.trim()).toBe('');
  });

  it('ships the loader beside the window\'s files, refusing to run anywhere but an opaque frame', () => {
    const loader = readFileSync(join(__dirname, '../../public/plugin-frame.js'), 'utf8');
    expect(loader).toContain("if (self.origin !== 'null' || window.parent === window) return;");
    expect(loader).toContain('if (e.source !== host) return;');
  });
});

describe('safe mode', () => {
  it('is on with ?safe in the address, and the key is Ctrl or ⌘ with Alt, Shift and S by its place', () => {
    expect(isSafe('?safe')).toBe(true);
    expect(isSafe('?x=1&safe=')).toBe(true);
    expect(isSafe('')).toBe(false);
    expect(isSafe('?unsafe')).toBe(false);
    const key = { code: 'KeyS', ctrlKey: true, metaKey: false, altKey: true, shiftKey: true };
    expect(isSafeKey(key)).toBe(true);
    expect(isSafeKey({ ...key, ctrlKey: false, metaKey: true })).toBe(true);
    expect(isSafeKey({ ...key, shiftKey: false })).toBe(false);
    expect(isSafeKey({ ...key, code: 'KeyA' })).toBe(false);
    expect(safeAddress('https://hub/#/demo')).toBe('https://hub/?safe#/demo');
    expect(safeAddress('https://hub/?a=1#/x')).toBe('https://hub/?a=1&safe#/x');
    expect(unsafeAddress('https://hub/?safe#/demo')).toBe('https://hub/#/demo');
  });

  it('keeps the stored theme and plugins out: neither store reads storage in safe mode', () => {
    expect(readFileSync(join(__dirname, '../themes/store.ts'), 'utf8')).toContain('kv: SAFE ? undefined : storage(),');
    // The plugin store keeps its storage only to list and remove what is kept (grants.test.ts: nothing is checked or shown).
    expect(readFileSync(join(__dirname, 'store.ts'), 'utf8')).toContain('createPluginStore({ kv: storage(), version: AGORA_VERSION, safe: SAFE })');
    // The key is listened for before the theme and the plugins start.
    const main = readFileSync(join(__dirname, '../main.tsx'), 'utf8');
    expect(main.indexOf('installSafeKey();')).toBeLessThan(main.indexOf('initTheme();'));
  });
});

describe('the bridge', () => {
  // F518900: grants saved unchanged (Plugins → Change → Save) rebuild the plugin's entry with the same words in a new array. Its frame is
  // kept (registry.tsx keys it by the words) and says `boot` only once, so the bridge goes on answering it: a watch that runs gets its
  // changes, and a request its answer.
  it('goes on answering its frame when the grants are saved unchanged', async () => {
    const files = { 'panel.js': ENTRY };
    const r = await checkPackage(bundle(files, { manifest: baseManifest(files, { capabilities: ['agents.read', 'status.show'] }) }), '0.3.39');
    if (!r.ok) throw new Error(r.code);
    const entry = (): LoadedPlugin => ({ plugin: r.plugin, text: '', dev: true, state: 'ready', granted: ['agents.read', 'status.show'] });
    const draw = (p: LoadedPlugin, agents: AgentTileModel[]) => {
      const def = pluginPanels([p])[0]!;
      act(() => root.render(<div>{def.render!({ pane: 'p1', state: { ...state, fleet: agents }, sources: {}, actions, agent: undefined, bind: undefined } as never)}</div>));
    };
    draw(entry(), fleet);
    const frame = host.querySelector('iframe') as HTMLIFrameElement;
    const win = frame.contentWindow as Window;
    const got: { type: string; id?: number }[] = [];
    (win as unknown as { postMessage: (m: unknown) => void }).postMessage = (m) => { got.push(m as never); };
    const send = (data: unknown) => act(() => { window.dispatchEvent(new MessageEvent('message', { source: win, data })); });
    send({ agora: 1, type: 'boot' });
    send({ agora: 1, type: 'watch', id: 1, cap: 'agents.read' });
    draw(entry(), fleet);
    expect(host.querySelector('iframe')).toBe(frame);
    draw(entry(), [...fleet, agent('n/b', 'codex · teal')]);
    await act(async () => { await new Promise((res) => setTimeout(res, 400)); });
    send({ agora: 1, type: 'status', id: 2, text: 'ready' });
    expect(got.filter((m) => m.type === 'update' && m.id === 1)).toHaveLength(1);
    expect(got.find((m) => m.id === 2)).toMatchObject({ type: 'result' });
    expect(got.filter((m) => m.type === 'load')).toHaveLength(1);
  });

  // F1822: a watch the window refuses at once (`unavailable`) is not running: the frame's loader forgets it and never sends `unwatch`, so
  // it takes none of the frame's MAX_WATCHES slots.
  it('keeps no slot for a watch it refused', async () => {
    const files = { 'panel.js': ENTRY };
    const r = await checkPackage(bundle(files, { manifest: baseManifest(files, { capabilities: ['agents.read', 'chat.read', 'changes.read'] }) }), '0.3.39');
    if (!r.ok) throw new Error(r.code);
    // A global pane is bound to no agent: its conversation and changes are unavailable.
    const view = viewOf({ pane: 'p1', kind: 'global', fleet, boards: [], now: 0 });
    act(() => root.render(<PluginFrame plugin={r.plugin} panel={r.plugin.manifest.panels[0]!} granted={['agents.read', 'chat.read', 'changes.read']} view={view} dev />));
    const win = (host.querySelector('iframe') as HTMLIFrameElement).contentWindow as Window;
    const got: { id: number; ok?: boolean; error?: string }[] = [];
    (win as unknown as { postMessage: (m: unknown) => void }).postMessage = (m) => { got.push(m as never); };
    const send = (data: unknown) => act(() => { window.dispatchEvent(new MessageEvent('message', { source: win, data })); });
    for (let id = 1; id <= MAX_WATCHES; id++) send({ agora: 1, type: 'watch', id, cap: id % 2 ? 'chat.read' : 'changes.read' });
    await act(async () => { await Promise.resolve(); });
    expect(got.filter((m) => m.error === 'unavailable')).toHaveLength(MAX_WATCHES);
    send({ agora: 1, type: 'watch', id: 100, cap: 'agents.read' });
    expect(got.find((m) => m.id === 100)).toMatchObject({ ok: true });
  });

  // F1823: a `changes.read` watch reads the bound agent's changes again each time they move; reads that finish out of order leave the
  // plugin with the newest, never an older one sent last.
  it('answers a watch of the changes with the newest read, whatever order the reads finish in', async () => {
    const files = { 'panel.js': ENTRY };
    const r = await checkPackage(bundle(files, { manifest: baseManifest(files, { capabilities: ['changes.read'], panels: [{ id: 'main', kind: 'tool' }] }) }), '0.3.39');
    if (!r.ok) throw new Error(r.code);
    const granted = ['changes.read'] as const;
    const pending: ((d: string) => void)[] = [];
    const loadDiff = () => new Promise<string>((res) => { pending.push(res); });
    const diff = (line: string) => `diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1 @@\n-old\n+${line}\n`;
    const draw = (n: number) => act(() => root.render(<PluginFrame plugin={r.plugin} panel={r.plugin.manifest.panels[0]!} granted={granted} dev
      view={viewOf({ pane: 'p1', kind: 'tool', agent: { ...fleet[0]!, filesChanged: n }, fleet, boards: [], now: 0, loadDiff })} />));
    draw(1);
    const win = (host.querySelector('iframe') as HTMLIFrameElement).contentWindow as Window;
    const got: { type: string; data?: { files: { lines: { text: string }[] }[] } }[] = [];
    (win as unknown as { postMessage: (m: unknown) => void }).postMessage = (m) => { got.push(m as never); };
    const added = () => got.map((m) => m.data?.files[0]?.lines.at(-1)?.text);
    const settle = (f: () => void) => act(async () => { f(); for (let i = 0; i < 3; i++) await Promise.resolve(); });
    act(() => { window.dispatchEvent(new MessageEvent('message', { source: win, data: { agora: 1, type: 'watch', id: 1, cap: 'changes.read' } })); });
    await settle(() => pending.shift()?.(diff('v1')));
    // The changes move twice; each starts a read, and the newer one finishes first.
    for (const n of [2, 3]) { draw(n); await act(async () => { await new Promise((res) => setTimeout(res, 300)); }); }
    expect(pending).toHaveLength(2);
    const [older, newer] = [pending.shift()!, pending.shift()!];
    await settle(() => newer(diff('v3')));
    await settle(() => older(diff('v2')));
    expect(added()).toEqual(['v1', 'v3']);
    expect(got.map((m) => m.type)).toEqual(['result', 'update']);
    // In order, every read answers: a watch whose changes keep moving is not starved of updates.
    for (const n of [4, 5]) { draw(n); await act(async () => { await new Promise((res) => setTimeout(res, 300)); }); }
    expect(pending).toHaveLength(2);
    await settle(() => pending.shift()?.(diff('v4')));
    await settle(() => pending.shift()?.(diff('v5')));
    expect(added()).toEqual(['v1', 'v3', 'v4', 'v5']);
  });
});

describe('actions (ADR-0114 Amendment B)', () => {
  const agents = [agent('a1', 'one'), agent('a2', 'two')];
  async function frameFor(caps: string[], granted: string[], opts: { kind?: 'tool' | 'global'; bound?: AgentTileModel } = {}) {
    const files = { 'panel.js': ENTRY };
    const panels = [{ id: 'main', kind: opts.kind ?? 'global' }, { id: 'side', kind: 'global' }, { id: 'tool', kind: 'tool' }];
    const r = await checkPackage(bundle(files, { manifest: baseManifest(files, { capabilities: caps, panels }) }), '0.3.39');
    if (!r.ok) throw new Error(r.code);
    const calls: unknown[][] = [];
    const host = { open: (...a: unknown[]) => { calls.push(['open', ...a]); return undefined; }, focus: (...a: unknown[]) => { calls.push(['focus', ...a]); return undefined; }, prepare: (...a: unknown[]) => { calls.push(['prepare', ...a]); return undefined; } };
    const view = viewOf({ pane: 'p1', kind: opts.kind ?? 'global', ...(opts.bound ? { agent: opts.bound } : {}), fleet: agents, boards: [], now: 0 });
    act(() => root.render(<PluginFrame plugin={r.plugin} panel={r.plugin.manifest.panels[0]!} granted={granted as never} view={view} dev host={host} />));
    const frame = hostEl().querySelector('iframe') as HTMLIFrameElement;
    const win = frame.contentWindow as Window;
    const got: { id: number; ok: boolean; error?: string; data?: unknown }[] = [];
    (win as unknown as { postMessage: (m: unknown) => void }).postMessage = (m) => { got.push(m as never); };
    let id = 0;
    const send = (m: Record<string, unknown>) => { id++; act(() => { window.dispatchEvent(new MessageEvent('message', { source: win, data: { agora: 1, id, ...m } })); }); return got.find((g) => g.id === id); };
    // The person clicks into the frame: in use, and focused.
    const use = () => { act(() => { (hostEl().querySelector('[data-plugin-box]') as HTMLElement).dispatchEvent(new Event('pointerdown', { bubbles: true })); }); act(() => { frame.focus(); }); };
    return { send, use, calls, frame };
  }
  const hostEl = () => host;
  let activation: { isActive: boolean } | undefined;
  const restore: (() => void)[] = [];
  beforeEach(() => {
    activation = { isActive: true };
    Object.defineProperty(navigator, 'userActivation', { configurable: true, get: () => activation });
    const rect = HTMLIFrameElement.prototype.getBoundingClientRect;
    HTMLIFrameElement.prototype.getBoundingClientRect = () => ({ width: 300, height: 200, x: 0, y: 0, top: 0, left: 0, right: 300, bottom: 200, toJSON: () => ({}) });
    const hasFocus = document.hasFocus;
    document.hasFocus = () => true;
    // A second between calls, so the action rate (one a second, a burst of two) is not what a case meets.
    let clock = Date.now();
    const now = vi.spyOn(Date, 'now').mockImplementation(() => (clock += 1000));
    restore.push(() => { now.mockRestore(); HTMLIFrameElement.prototype.getBoundingClientRect = rect; document.hasFocus = hasFocus; delete (navigator as { userActivation?: unknown }).userActivation; });
  });
  afterEach(() => { while (restore.length) restore.pop()?.(); });

  it('takes one action in the person\'s turn, then none until they click again; never without activation, an engine without it included', async () => {
    const f = await frameFor(['agents.read', 'agent.focus'], ['agents.read', 'agent.focus']);
    expect(f.send({ type: 'focus', agent: 'a1' })).toMatchObject({ ok: false, error: 'no-gesture' });
    f.use();
    activation = { isActive: false };
    expect(f.send({ type: 'focus', agent: 'a1' })).toMatchObject({ ok: false, error: 'no-gesture' });
    activation = undefined;
    expect(f.send({ type: 'focus', agent: 'a1' })).toMatchObject({ ok: false, error: 'no-gesture' });
    activation = { isActive: true };
    expect(f.send({ type: 'focus', agent: 'a1' })).toEqual({ agora: 1, type: 'result', id: expect.any(Number), ok: true, data: null });
    expect(f.calls).toEqual([['focus', 'a1']]);
    expect(f.frame.hasAttribute('inert')).toBe(true);
    expect(f.send({ type: 'focus', agent: 'a2' })).toMatchObject({ ok: false, error: 'no-gesture' });
    expect(f.calls).toHaveLength(1);
  });

  it('names only agents its own view holds: every agent with agents.read, the pane\'s own with pane.context, any other alike unavailable', async () => {
    const all = await frameFor(['agents.read', 'agent.focus'], ['agents.read', 'agent.focus']);
    all.use();
    expect(all.send({ type: 'focus', agent: 'nobody' })).toMatchObject({ ok: false, error: 'unavailable' });
    act(() => root.unmount()); root = createRoot(host);
    const own = await frameFor(['pane.context', 'agent.focus'], ['pane.context', 'agent.focus'], { kind: 'tool', bound: agents[1] });
    own.use();
    expect(own.send({ type: 'focus', agent: 'a1' })).toMatchObject({ ok: false, error: 'unavailable' });
    expect(own.send({ type: 'focus', agent: 'a2' })).toMatchObject({ ok: true });
    expect(own.calls).toEqual([['focus', 'a2']]);
  });

  it('opens only its own panels: a global one with no agent, a tool one with an agent it knows, by the full id', async () => {
    const f = await frameFor(['agents.read', 'pane.open'], ['agents.read', 'pane.open']);
    f.use();
    for (const bad of [{ panel: 'nope', agent: null }, { panel: 'side', agent: 'a1' }, { panel: 'tool', agent: null }, { panel: 'tool', agent: 'nobody' }]) {
      expect(f.send({ type: 'open', ...bad }), JSON.stringify(bad)).toMatchObject({ ok: false, error: 'unavailable' });
    }
    expect(f.send({ type: 'open', panel: 'tool', agent: 'a1' })).toMatchObject({ ok: true });
    expect(f.calls).toEqual([['open', 'plugin.demo.tool', { agent: 'a1' }]]);
  });

  it('prepares text only for an agent its view holds, refuses bad text before the window acts, and names itself to the box', async () => {
    const f = await frameFor(['agents.read', 'prompt.prepare'], ['agents.read', 'prompt.prepare']);
    f.use();
    expect(f.send({ type: 'prepare', agent: 'nobody', text: 'hi' })).toMatchObject({ ok: false, error: 'unavailable' });
    for (const text of ['/exit', 'a\u202eb', '', 'x\ry']) expect(f.send({ type: 'prepare', agent: 'a1', text }), JSON.stringify(text)).toMatchObject({ ok: false, error: 'bad-text' });
    expect(f.calls).toEqual([]);
    expect(f.send({ type: 'prepare', agent: 'a1', text: 'Run the tests' })).toMatchObject({ ok: true, data: null });
    expect(f.calls).toEqual([['prepare', 'a1', 'Run the tests', { name: 'Demo', dev: true }]]);
  });

  it('answers not-granted for an action not allowed, and busy while a dialog of the window is open', async () => {
    const f = await frameFor(['agents.read', 'pane.open', 'agent.focus'], ['agents.read', 'pane.open']);
    f.use();
    expect(f.send({ type: 'focus', agent: 'a1' })).toMatchObject({ ok: false, error: 'not-granted' });
    const dialog = document.createElement('div');
    dialog.setAttribute('role', 'alertdialog');
    document.body.append(dialog);
    const rects = Element.prototype.getClientRects;
    Element.prototype.getClientRects = function (this: Element) { return (this === dialog ? [{}] : []) as unknown as DOMRectList; };
    try {
      expect(f.send({ type: 'open', panel: 'side', agent: null })).toMatchObject({ ok: false, error: 'busy' });
      expect(f.calls).toEqual([]);
    } finally { Element.prototype.getClientRects = rects; dialog.remove(); }
    expect(f.send({ type: 'open', panel: 'side', agent: null })).toMatchObject({ ok: true });
  });
});

describe('the window\'s side of a prepared prompt (Workspace)', () => {
  // A plugin panel that only hands its host out, in a window whose fleet has a chat agent, a terminal agent and an ended chat agent.
  function hostIn(opts: { canSend: boolean }) {
    let got: PluginHost | undefined;
    const def: PanelDef = { id: 'plugin.demo.main', label: 'plugin-panel', kind: 'global', binds: 'nothing', streams: false, lone: false, plugin: { name: 'Demo', dev: false }, render: (ctx) => { got = ctx.pluginHost; return <p />; } };
    const reg = panelRegistry<PanelDef>([...BUILTIN_REGISTRY.ids.map((id) => BUILTIN_REGISTRY.get(id) as PanelDef), def]);
    const people = [{ ...agent('n/chat', 'chat'), terminal: false }, { ...agent('n/term', 'term'), terminal: true }, { ...agent('n/ended', 'ended'), terminal: false, closed: true }];
    const dispatched: Action[] = [];
    const acts = opts.canSend ? { ...actions, sendPrompt: async () => true } : actions;
    act(() => root.render(<div style={{ position: 'relative', width: 800, height: 600 }}>
      <Workspace ws={ws(pane('p1', 'plugin.demo.main'))} dispatch={(a) => dispatched.push(a)} fleet={people} bindings={{ attention: new Map() }} narrow={false} panels={reg} state={state} sources={{}} actions={acts as never}
        terminalFor={() => ({ connect: () => ({ sendInput() {}, resize() {}, close() {} }) })} welcome={<p />} />
    </div>));
    return { host: got as PluginHost, dispatched };
  }
  const plugin = { name: 'Demo', dev: false };

  it('only a chat agent this window may type to, and only into an empty box; then its pane forward and the text waiting for it', () => {
    const { host: h, dispatched } = hostIn({ canSend: true });
    expect(h.prepare('n/term', 'x', plugin)).toBe('unavailable');
    expect(h.prepare('n/ended', 'x', plugin)).toBe('unavailable');
    expect(h.prepare('nobody', 'x', plugin)).toBe('unavailable');
    const off = drafts.register('n/chat', () => 'the person\'s own words');
    expect(h.prepare('n/chat', 'x', plugin)).toBe('busy');
    off();
    expect(dispatched).toEqual([]);
    expect(h.prepare('n/chat', 'Run the tests', plugin)).toBeUndefined();
    expect(dispatched).toEqual([{ type: 'split', pane: 'p1', direction: 'row', panel: 'agent', bind: { agent: 'n/chat' } }]);
    expect(drafts.take('n/chat')).toMatchObject({ text: 'Run the tests', plugin });
  });

  it('a window that cannot type (a viewer\'s) prepares nothing', () => {
    const { host: h } = hostIn({ canSend: false });
    expect(h.prepare('n/chat', 'x', plugin)).toBe('unavailable');
    expect(drafts.take('n/chat')).toBeUndefined();
  });
});
