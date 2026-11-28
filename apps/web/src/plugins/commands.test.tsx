// @vitest-environment jsdom
// A plugin's commands (ADR-0114 Amendment B, B6): listed only for a loaded plugin allowed `commands.add`, never standing in for one of
// the window's, given keys only by the person and never the palette's or "next that needs you"'s, run once for a held key, acting only
// while the plugin's panel is drawn, and giving its frame one action within two seconds without putting it in use.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { COMMANDS, allCommands, commandById, pluginCommandId, setPluginCommands } from '../keys/commands';
import { EMPTY_FILE, type KeyFile, keymap, readKeysValue } from '../keys/file';
import { createDispatcher, handlerOf, runCommand } from '../keys/registry';
import type { KeyEventLike } from '../keys/strokes';
import { commandDefs } from './commands';
import { checkPackage } from './package';
import { PluginFrame } from './PluginFrame';
import type { LoadedPlugin } from './store';
import { viewOf } from './projection';
import { ENTRY, baseManifest, bundle } from './testPackage';
import { COMMAND_TURN_MS } from './protocol';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setPluginCommands([]); });

const commands = [{ id: 'refresh', name: 'Refresh the list' }, { id: 'side', name: 'Show the side', panel: 'side' }];
async function loaded(granted: string[], state: LoadedPlugin['state'] = 'ready'): Promise<LoadedPlugin> {
  const files = { 'panel.js': ENTRY };
  const r = await checkPackage(bundle(files, { manifest: baseManifest(files, { capabilities: ['agents.read', 'pane.open', 'commands.add'], commands, panels: [{ id: 'main', kind: 'global' }, { id: 'side', kind: 'global' }] }) }), '0.3.39');
  if (!r.ok) throw new Error(r.code);
  return { plugin: r.plugin, text: '', dev: false, state, granted: granted as never };
}

describe('the commands of the plugins', () => {
  it('are listed only for a ready plugin allowed commands.add, by the plugin\'s own words, under a plugin. id', async () => {
    expect(commandDefs([await loaded(['agents.read'])])).toEqual([]);
    expect(commandDefs([await loaded(['commands.add'], 'held')])).toEqual([]);
    const defs = commandDefs([await loaded(['commands.add'])]);
    expect(defs.map((d) => d.id)).toEqual(['plugin.demo.refresh', 'plugin.demo.side']);
    expect(defs[0]).toMatchObject({ group: 'plugins', keys: [], plugin: { name: 'Demo', command: 'Refresh the list' } });
    setPluginCommands(defs);
    expect(commandById('plugin.demo.refresh')?.plugin?.command).toBe('Refresh the list');
    expect(allCommands()).toHaveLength(COMMANDS.length + 2);
    // No built-in id starts with `plugin.`, and something that is not a plugin's is never taken in.
    expect(COMMANDS.some((c) => c.id.startsWith('plugin.'))).toBe(false);
    setPluginCommands([{ ...COMMANDS[0]!, plugin: { id: 'x', name: 'x', command: 'x', dev: false } }]);
    expect(allCommands()).toHaveLength(COMMANDS.length);
  });

  it('have keys only the person gives, while the plugin is loaded, and never the palette\'s or Needs you\'s', async () => {
    const id = pluginCommandId('demo', 'refresh');
    const file: KeyFile = { entries: [{ command: id, keys: ['ctrl+alt+r'] }] };
    expect(keymap(file).some((b) => b.command === id)).toBe(false);
    setPluginCommands(commandDefs([await loaded(['commands.add'])]));
    expect(keymap(file).filter((b) => b.command === id).map((b) => b.text)).toEqual(['ctrl+alt+r']);
    // A file that gives a plugin command the palette's key or N is refused, naming it; with the palette moved, Ctrl+K is free.
    const r = readKeysValue({ version: 1, bindings: [{ command: id, keys: ['ctrl+k'] }, { command: pluginCommandId('demo', 'side'), keys: ['n'] }] });
    expect(r.ok ? [] : r.issues.map((i) => i.code)).toEqual(['plugin-key', 'plugin-key']);
    const moved = readKeysValue({ version: 1, bindings: [{ command: 'palette.open', keys: ['ctrl+p'] }, { command: id, keys: ['ctrl+k'] }] });
    expect(moved.ok).toBe(true);
    expect(readKeysValue({ version: 1, bindings: [{ command: id, keys: ['ctrl+p'] }, { command: 'palette.open', keys: ['ctrl+p'] }] }).ok).toBe(false);
    // A single key needs Ctrl, Alt or Meta (a plain key, Shift alone included, is refused); a two-key chord may be plain.
    for (const key of ['g', 'shift+g', 'f5']) expect(readKeysValue({ version: 1, bindings: [{ command: id, keys: [key] }] }).ok, key).toBe(false);
    for (const key of ['alt+g', 'meta+g', 'ctrl+shift+g', 'g h']) expect(readKeysValue({ version: 1, bindings: [{ command: id, keys: [key] }] }).ok, key).toBe(true);
    // A file stored before: the plugin command's binding that collides is not in force.
    expect(keymap({ entries: [{ command: id, keys: ['ctrl+k'] }] }).some((b) => b.command === id)).toBe(false);
  });

  it('run once for a held key', async () => {
    const id = pluginCommandId('demo', 'refresh');
    setPluginCommands(commandDefs([await loaded(['commands.add'])]));
    const file: KeyFile = { entries: [{ command: id, keys: ['ctrl+alt+r'] }, { command: 'go.home', keys: ['ctrl+alt+h'] }] };
    const ran: string[] = [];
    const d = createDispatcher({ map: () => keymap(file), mac: false, run: (c) => { ran.push(c); return true; }, available: () => true });
    const key = (k: string, repeat: boolean): KeyEventLike & { repeat: boolean } => ({ key: k, code: `Key${k.toUpperCase()}`, ctrlKey: true, altKey: true, shiftKey: false, metaKey: false, repeat });
    d.handle(key('r', false), 'other');
    d.handle(key('r', true), 'other');
    d.handle(key('r', true), 'other');
    d.handle(key('h', true), 'other');
    expect(ran).toEqual([id, 'go.home']);
    expect(keymap(EMPTY_FILE).some((b) => b.command === id)).toBe(false);
  });
});

describe('a command in the frame', () => {
  async function frame() {
    const p = await loaded(['agents.read', 'pane.open', 'commands.add']);
    const calls: unknown[][] = [];
    const h = { open: (...a: unknown[]) => { calls.push(['open', ...a]); return undefined; }, focus: () => undefined, prepare: () => undefined };
    const view = viewOf({ pane: 'p1', kind: 'global', fleet: [], boards: [], now: 0 });
    act(() => root.render(<PluginFrame plugin={p.plugin} panel={p.plugin.manifest.panels[0]!} granted={p.granted} view={view} dev={false} host={h} />));
    const f = host.querySelector('iframe') as HTMLIFrameElement;
    const win = f.contentWindow as Window;
    const got: { type: string; id?: number; ok?: boolean; error?: string; command?: string }[] = [];
    (win as unknown as { postMessage: (m: unknown) => void }).postMessage = (m) => { got.push(m as never); };
    let id = 0;
    const send = (m: Record<string, unknown>) => { id++; act(() => { window.dispatchEvent(new MessageEvent('message', { source: win, data: { agora: 1, id, ...m } })); }); return got.find((g) => g.id === id); };
    return { send, got, calls, frame: f };
  }

  it('acts only while its panel is drawn, reaches the frame without putting it in use, and gives it one action within two seconds', async () => {
    let clock = 1_000_000;
    const now = vi.spyOn(Date, 'now').mockImplementation(() => clock);
    try {
      const f = await frame();
      // The panel draws `main`: `refresh` goes to it; `side` goes to the other panel, not drawn, so it does nothing.
      expect(handlerOf('plugin.demo.side')).toBeUndefined();
      expect(f.send({ type: 'open', panel: 'side', agent: null })).toMatchObject({ ok: false, error: 'no-gesture' });
      expect(runCommand('plugin.demo.refresh')).toBe(true);
      expect(f.got.filter((m) => m.type === 'command')).toEqual([{ agora: 1, type: 'command', command: 'refresh' }]);
      expect(f.frame.hasAttribute('inert')).toBe(true);
      expect(document.activeElement).not.toBe(f.frame);
      clock += 1000;
      expect(f.send({ type: 'open', panel: 'side', agent: null })).toMatchObject({ ok: true });
      clock += 100;
      expect(f.send({ type: 'open', panel: 'side', agent: null })).toMatchObject({ ok: false, error: 'no-gesture' });
      // A command's turn runs out.
      runCommand('plugin.demo.refresh');
      clock += COMMAND_TURN_MS + 1;
      expect(f.send({ type: 'open', panel: 'side', agent: null })).toMatchObject({ ok: false, error: 'no-gesture' });
      expect(f.calls).toEqual([['open', 'plugin.demo.side', undefined]]);
      // Gone with its panel.
      act(() => root.render(<></>));
      expect(handlerOf('plugin.demo.refresh')).toBeUndefined();
    } finally { now.mockRestore(); }
  });
});
