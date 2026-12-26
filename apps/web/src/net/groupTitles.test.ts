import { describe, expect, it } from 'vitest';
import { kindColours, parseGroupTitles, titleLook } from './groupTitles';

describe('group titles', () => {
  it('are as always until a look is chosen, and with a value nobody can read', () => {
    for (const text of [undefined, null, '', '{', 'null', '[]', '{"v":2,"all":"tint"}', '{"v":1,"all":"neon"}']) {
      expect(parseGroupTitles(text), String(text)).toEqual({ v: 1, all: 'classic', byGroup: {}, kindColours: {}, stateColours: {} });
    }
  });
  it('keep one look for all and a grouping\'s own, and drop what they do not know', () => {
    const titles = parseGroupTitles(JSON.stringify({ v: 1, all: 'tint', byGroup: { state: 'classic', kind: 'solid', project: 'neon', room: 'card' },
      kindColours: { codex: 'mint', claude: 'amber', gemini: '#1f8fff', shell: '#FFF' }, stateColours: { idle: '#808080', working: 'red' } }));
    expect(titles).toEqual({ v: 1, all: 'tint', byGroup: { state: 'classic', kind: 'solid' }, kindColours: { codex: 'mint', gemini: '#1f8fff' }, stateColours: { idle: '#808080' } });
    expect((['machine', 'project', 'kind', 'state'] as const).map(by => titleLook(titles, by))).toEqual(['tint', 'tint', 'solid', 'classic']);
  });
  it('give each kind a colour of its own, the chosen one first', () => {
    const titles = parseGroupTitles('{"v":1,"kindColours":{"codex":"mint"}}');
    const colours = kindColours(['claude', 'codex', 'gemini', 'shell', ''], titles);
    expect(colours.get('codex')).toBe('mint');
    expect(colours.size).toBe(4);
    expect(new Set(colours.values()).size).toBe(4);
  });
});
