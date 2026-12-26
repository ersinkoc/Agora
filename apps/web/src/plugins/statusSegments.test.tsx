// @vitest-environment jsdom
// t-2322 run follow-up: three plugin segments in the status line each carry the window's own "Plugin" marker. A marker with its words
// ("Plugin · development") never shrinks, so with three segments it filled the segments' room and cut every icon and text to nothing.
// In a segment the marker is the compact one (its icon, ADR-0114 C3's "the marker always shows"); its words stay in its tooltip and in
// the segment's accessible name.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { checkPackage } from './package';
import { PluginPresentation } from './PluginPresentation';
import { pluginPresentation } from './presentation';
import type { LoadedPlugin } from './store';
import { ENTRY, baseManifest, bundle } from './testPackage';
import { readStyles } from '../design/readStyles';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

async function loaded(id: string, name: string): Promise<LoadedPlugin> {
  const files = { 'panel.js': ENTRY };
  const r = await checkPackage(bundle(files, { manifest: baseManifest(files, { id, name, capabilities: ['agents.read', 'status.show'] }) }), '0.3.39');
  if (!r.ok) throw new Error(r.code);
  return { plugin: r.plugin, text: '', dev: true, state: 'ready', granted: ['agents.read', 'status.show'] };
}

describe('plugin status segments', () => {
  it('keep their room for the icon and text: the marker is compact, its words are in the tooltip and the accessible name', async () => {
    const plugins = [await loaded('one', 'Alpha'), await loaded('two', 'Beta'), await loaded('three', 'Gamma')];
    const panes = plugins.map((p) => ({ id: `pane-${p.plugin.manifest.id}`, panel: `plugin.${p.plugin.manifest.id}.main` }));
    act(() => root.render(<PluginPresentation plugins={plugins} panes={panes} openPane={() => {}} narrow={false} />));
    for (const [i, p] of plugins.entries()) {
      act(() => { expect(pluginPresentation.acceptStatus(p.plugin.manifest.id, { text: `status ${i}`, tone: 'neutral' })).toBeUndefined(); });
    }
    const segments = [...host.querySelectorAll('[data-plugin-status]')] as HTMLElement[];
    expect(segments).toHaveLength(3);
    for (const [i, segment] of segments.entries()) {
      const mark = segment.querySelector('[data-plugin-mark]') as HTMLElement;
      // The control: the marker is still there, with an icon.
      expect(mark.querySelector('svg')).not.toBeNull();
      // The defect: its words (no room to spare) took the segment's room.
      expect(mark.textContent).toBe('');
      expect(mark.title).toBe('Plugin · development');
      expect(segment.getAttribute('aria-label')).toContain('Plugin');
      expect(segment.getAttribute('aria-label')).toContain(`status ${i}`);
      expect(segment.querySelector('bdi')?.textContent).toBe(`status ${i}`);
    }
  });

  it('take their own width from the status line, not an equal share with the line\'s spacer (a 1 1 0 share left 137 px of 1000 for three)', () => {
    const css = readStyles();
    const rule = /\.plugin-status-segments \{[^}]*\}/.exec(css)?.[0] ?? '';
    expect(rule).toContain('flex-[0_1_auto]');
    expect(rule).toContain('overflow-hidden');
  });
});
