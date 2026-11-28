// The plugins' commands (ADR-0114 Amendment B, B6; docs/ux/plugins.md, "Commands and keys"): each loaded plugin the person allowed
// `commands.add` lists the commands its manifest declares, as `plugin.<plugin id>.<command id>`, under "Plugins" in the palette and
// Settings > Keyboard, named by the plugin's own text beside the Plugin marker. They have no keys of their own (the person gives them
// keys), and a command acts only while one of its plugin's panels is drawn (the frame registers its handler then, PluginFrame.tsx).
// A held plugin, one without `commands.add`, and every plugin in safe mode list none.
import { type CommandDef, pluginCommandId, setPluginCommands } from '../keys/commands';
import { type LoadedPlugin, type PluginStore, pluginStore } from './store';

export function commandDefs(plugins: readonly LoadedPlugin[]): CommandDef[] {
  const out: CommandDef[] = [];
  for (const p of plugins) {
    if (p.state !== 'ready' || !p.granted.includes('commands.add')) continue;
    const m = p.plugin.manifest;
    for (const c of m.commands) {
      out.push({
        id: pluginCommandId(m.id, c.id), label: 'plugin-marker', group: 'plugins', icon: 'puzzle', context: 'window', keys: [],
        plugin: Object.freeze({ id: m.id, name: m.name, command: c.name, dev: p.dev }),
      });
    }
  }
  return out;
}

/** Keeps the window's command list in step with the plugins loaded and granted. Returns the function that stops it. */
export function publishPluginCommands(store: Pick<PluginStore, 'state' | 'subscribe'> = pluginStore): () => void {
  const apply = () => setPluginCommands(commandDefs(store.state().plugins));
  apply();
  const off = store.subscribe(apply);
  return () => { off(); setPluginCommands([]); };
}
