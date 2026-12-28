// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { CHARACTER_IDS, CHARACTERS, characterForKind } from './catalog';
import { loadCharacters } from './load';

const PREFIX = 'data:image/svg+xml;charset=utf-8,';
const source = (svg: string) => {
  expect(svg.startsWith(PREFIX)).toBe(true);
  return decodeURIComponent(svg.slice(PREFIX.length));
};

describe('agent character data', () => {
  it.each([
    ['registry-gemini', 'goggles', '🥽'],
    ['gemini', 'goggles', '🥽'],
    ['gemini-cli', 'goggles', '🥽'],
    ['registry-cursor', 'compass', '🧭'],
    ['registry-github-copilot', 'parachute', '🪂'],
    ['registry-github-copilot-cli', 'parachute', '🪂'],
    ['registry-goose', 'toolbox', '🧰'],
    ['goose', 'toolbox', '🧰'],
    ['registry-qwen-code', 'planter', '🪴'],
    ['registry-kimi', 'crescent', '🌙'],
    ['registry-kimi-code', 'crescent', '🌙'],
    ['codex', 'visor', '🤖'], ['codex-acp', 'visor', '🤖'],
    ['registry-codex-acp', 'visor', '🤖'], ['registry-claude-acp', 'pilot', '🦊'], ['registry-opencode', 'console', '🧩'],
    ['claude', 'pilot', '🦊'], ['claude-code', 'pilot', '🦊'], ['claude-acp', 'pilot', '🦊'],
    ['wrongstack', 'scout', '👾'], ['wrongstack-acp', 'scout', '👾'],
    ['antigravity', 'orb', '🛸'], ['antigravity-acp', 'orb', '🛸'],
    ['opencode', 'console', '🧩'], ['opencode-acp', 'console', '🧩'],
  ])('maps the reviewed kind %s to its family and Unicode fallback', (kind, id, emoji) => {
    expect(characterForKind(kind)).toBe(CHARACTERS[id as keyof typeof CHARACTERS]);
    expect(characterForKind(kind).emoji).toBe(emoji);
  });


  it.each([
    ['registry-amp-acp', '📣'],
    ['registry-auggie', '🦾'],
    ['registry-autohand', '🧤'],
    ['registry-bob', '🧢'],
    ['registry-cline', '🧵'],
    ['registry-codebuddy-code', '🤝'],
    ['registry-cortex-code', '🧠'],
    ['registry-corust-agent', '🔩'],
    ['registry-crow-cli', '🪁'],
    ['registry-devin', '🛹'],
    ['registry-dimcode', '💡'],
    ['registry-dirac', '🎹'],
    ['registry-factory-droid', '🏭'],
    ['registry-glm-acp-agent', '📐'],
    ['registry-grok-build', '🪀'],
    ['registry-harn', '🪢'],
    ['registry-junie', '🌻'],
    ['registry-kilo', '🏺'],
    ['registry-kimchi', '🥬'],
    ['registry-kiro', '🔔'],
    ['registry-minimax-code', '🪆'],
    ['registry-mistral-vibe', '🎷'],
    ['registry-muse-code', '🎨'],
    ['registry-nova', '🔭'],
    ['registry-pi-acp', '🥧'],
    ['registry-poolside', '🏊'],
    ['registry-qoder', '🔑'],
    ['registry-sigit', '📎'],
    ['registry-stakpak', '🎒'],
  ])('gives reviewed registry kind %s a distinct emoji on the shared Spark drawing', (kind, emoji) => {
    const result = characterForKind(kind);
    expect(result.id).toBe('spark');
    expect(result.svg).toBe(CHARACTERS.spark.svg);
    expect(result.emoji).toBe(emoji);
    expect(Object.isFrozen(result)).toBe(true);
    expect(result).toBe(characterForKind(kind));
  });

  it('shares reviewed product variants, keeps unknowns generic and has unique family emoji', () => {
    expect(characterForKind('registry-github-copilot')).toBe(characterForKind('registry-github-copilot-cli'));
    expect(characterForKind('registry-kimi')).toBe(characterForKind('registry-kimi-code'));
    expect(characterForKind('registry-gemini')).toBe(characterForKind('gemini-cli'));
    expect(characterForKind('registry-goose')).toBe(characterForKind('goose'));
    expect(characterForKind('registry-new-agent')).toBe(CHARACTERS.spark);
    const emojiOnly = ['registry-amp-acp', 'registry-auggie', 'registry-autohand', 'registry-bob', 'registry-cline', 'registry-codebuddy-code', 'registry-cortex-code', 'registry-corust-agent', 'registry-crow-cli', 'registry-devin', 'registry-dimcode', 'registry-dirac', 'registry-factory-droid', 'registry-glm-acp-agent', 'registry-grok-build', 'registry-harn', 'registry-junie', 'registry-kilo', 'registry-kimchi', 'registry-kiro', 'registry-minimax-code', 'registry-mistral-vibe', 'registry-muse-code', 'registry-nova', 'registry-pi-acp', 'registry-poolside', 'registry-qoder', 'registry-sigit', 'registry-stakpak'];
    const emojis = [...CHARACTER_IDS.map(id => CHARACTERS[id].emoji), ...emojiOnly.map(kind => characterForKind(kind).emoji)];
    expect(new Set(emojis).size).toBe(emojis.length);
  });

  it.each([undefined, null, '', 'new-custom-agent', 'Codex', ' codex ', 'constructor', '__proto__', 'toString', 'hasOwnProperty'])
  ('uses Spark for an unknown or inherited-property-like kind %s', (kind) => {
    expect(characterForKind(kind)).toBe(CHARACTERS.spark);
    expect(characterForKind(kind).emoji).toBe('🔷');
  });

  it('keeps one immutable object per family for repeated avatar renders', () => {
    expect(Object.isFrozen(CHARACTER_IDS)).toBe(true);
    expect(Object.isFrozen(CHARACTERS)).toBe(true);
    expect(Object.keys(CHARACTERS)).toEqual([...CHARACTER_IDS]);
    expect(new Set(CHARACTER_IDS).size).toBe(12);
    expect(new Set(CHARACTER_IDS.map((id) => CHARACTERS[id].svg)).size).toBe(12);
    for (const id of CHARACTER_IDS) {
      expect(Object.isFrozen(CHARACTERS[id])).toBe(true);
      expect(CHARACTERS[id].id).toBe(id);
    }
    expect(characterForKind('codex')).toBe(characterForKind('codex-acp'));
  });

  it.each(CHARACTER_IDS)('%s is a small self-contained SVG with no executable or external content', (id) => {
    const svg = source(CHARACTERS[id].svg);
    expect(new TextEncoder().encode(svg).length).toBeLessThan(1024);
    const doc = new DOMParser().parseFromString(svg, 'image/svg+xml');
    expect(doc.querySelector('parsererror')).toBeNull();
    expect(doc.documentElement.tagName).toBe('svg');
    expect(doc.documentElement.namespaceURI).toBe('http://www.w3.org/2000/svg');
    expect(doc.documentElement.getAttribute('viewBox')).toBe('0 0 64 64');
    const elements = new Set(['svg', 'g', 'path', 'rect', 'circle']);
    const attributes = new Set(['xmlns', 'viewBox', 'fill', 'fill-rule', 'stroke', 'stroke-width', 'stroke-linecap', 'd', 'x', 'y', 'width', 'height', 'rx', 'cx', 'cy', 'r']);
    for (const el of doc.querySelectorAll('*')) {
      expect(elements.has(el.tagName), el.tagName).toBe(true);
      for (const attr of Array.from(el.attributes)) {
        expect(attributes.has(attr.name), attr.name).toBe(true);
        if (attr.name === 'xmlns') expect(attr.value).toBe('http://www.w3.org/2000/svg');
        else expect(attr.value).not.toMatch(/url\s*\(|(?:https?|data|javascript):|@import/i);
      }
    }
    // No IDs to collide when 30 avatars appear; no style/animate/filter/image/font or state colour.
    expect(doc.querySelectorAll('[id]').length).toBe(0);
    expect(svg).not.toMatch(/#[\da-f]{3,8}\b|\b(?:amber|working|blocked|finished|failed|animation)\b/i);
    // An even-odd face opening leaves the eyes readable through an alpha mask, without baking in a theme or colour.
    expect(doc.querySelector('path[fill-rule="evenodd"]')).not.toBeNull();
    for (const el of doc.querySelectorAll('[fill],[stroke]')) {
      for (const attr of ['fill', 'stroke']) {
        if (el.hasAttribute(attr)) expect(['none', 'currentColor']).toContain(el.getAttribute(attr));
      }
    }
  });

  it('loads the same catalog namespace on demand without touching settings or rendering a component', async () => {
    const a = await loadCharacters();
    const b = await loadCharacters();
    expect(a).toBe(b);
    expect(a.characterForKind('codex')).toBe(CHARACTERS.visor);
    expect(a.CHARACTER_IDS).toEqual(CHARACTER_IDS);
  });
});
