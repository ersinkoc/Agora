import { describe, expect, it } from 'vitest';
import table from '../../../../manifests/agents/icons.json';
import { builtInIcons, kindIcon, tableIcon } from './kindIcons';
import { registryIcon, registryInfo } from './registryCatalog';

describe('kind marks', () => {
  it('gives the bundled kinds the registry icon of their tool', () => {
    expect(kindIcon('claude-code')).toBe(registryIcon('claude-acp'));
    expect(kindIcon('codex')).toBe(registryIcon('codex-acp'));
    expect(kindIcon('opencode-acp')).toBe(registryIcon('opencode'));
    expect(kindIcon('claude-code')).toBeTruthy();
  });

  it('gives WrongStack its own five-block mark (its team\'s square mask), from its own repository, and Antigravity over ACP the Gemini mark', () => {
    const five = 'M0 23.529h11.294v11.294H0zM13.176 29.176h11.294v11.294h-11.294zM26.353 23.529h11.294v11.294h-11.294zM39.529 23.529h11.294v11.294h-11.294zM52.706 23.529h11.294v11.294h-11.294z';
    for (const k of ['wrongstack', 'wrongstack-acp']) {
      const url = kindIcon(k) ?? '';
      expect(url, k).toBe(tableIcon('wrongstack'));
      // A small drawing is built in as a data URL, a larger one as a file: either way it is the five blocks.
      expect(url.startsWith('data:') ? decodeURIComponent(url) : url).toMatch(url.startsWith('data:') ? five : /wrongstack[^/]*\.svg$/);
    }
    expect(kindIcon('antigravity-acp')).toBe(registryIcon('gemini'));
    expect((table as { sources?: Record<string, string> }).sources?.wrongstack).toMatch(/github\.com\/WrongStack\/WrongStack\) at commit cd3646874, sent by its team 2026-12-19 \(MIT, Copyright/);
  });

  it('draws every icon of its own in one colour, plain SVG only, and names where each one came from', () => {
    const files = import.meta.glob('../../../../manifests/agents/icons/*.svg', { eager: true, query: '?raw', import: 'default' }) as Record<string, string>;
    const sources = (table as { sources?: Record<string, string> }).sources ?? {};
    expect(Object.keys(files).length).toBeGreaterThan(0);
    for (const [path, svg] of Object.entries(files)) {
      const id = path.replace(/^.*\/(.*)\.svg$/, '$1');
      expect(sources[id], id).toBeTruthy();
      expect(registryIcon(id), `${id} shadows a registry icon`).toBeUndefined();
      expect(svg.length).toBeLessThanOrEqual(16 * 1024);
      const tags = [...svg.matchAll(/<([a-zA-Z][\w:-]*)/g)].map((m) => m[1]);
      for (const tag of tags) expect(['svg', 'g', 'path', 'rect', 'circle', 'ellipse', 'polygon', 'polyline', 'line']).toContain(tag);
      const fills = [...svg.matchAll(/(?:fill|stroke)="([^"]*)"/g)].map((m) => m[1]);
      for (const f of fills) expect(['currentColor', 'none']).toContain(f);
      expect(svg).not.toMatch(/href|on\w+=|style|url\(/i);
    }
  });

  it('keeps a registry kind on its own icon', () => {
    expect(kindIcon('registry-goose')).toBe(registryInfo('registry-goose')?.icon);
    expect(kindIcon('registry-goose')).toBeTruthy();
  });

  it('has no mark for a kind it does not know, so the avatar keeps its letter', () => {
    for (const k of ['shell', 'aider', '', undefined, 'Claude Code']) expect(kindIcon(k)).toBeUndefined();
  });

  it('names only icons the window has, and only plain ids', () => {
    const lines = Object.entries((table as { kinds: Record<string, string> }).kinds);
    expect(lines.length).toBeGreaterThan(0);
    for (const [kind, id] of lines) {
      expect(tableIcon(id), `${kind} → ${id}`).toBeTruthy();
      expect(kindIcon(kind)).toBe(tableIcon(id));
    }
    const bad = builtInIcons({ kinds: { 'Bad Kind': 'claude-acp', ok: '../x', gone: 'no-such-icon', fine: 'goose', n: 7 } });
    expect([...bad.keys()]).toEqual(['fine']);
    expect(builtInIcons(null).size).toBe(0);
    expect(builtInIcons({ kinds: [] }).size).toBe(0);
  });
});
