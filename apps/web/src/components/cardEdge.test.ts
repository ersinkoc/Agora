import { describe, expect, it } from 'vitest';
import { cardEdge } from './CardFace';
import { designFile, fills, frames, parseDesignFile, presets } from './cardLayouts';

// docs/ux/agent-cards.md, the colour rule: amber is Needs you's and rose is the danger tone, so an agent of either colour keeps the neutral border.
describe('a card takes its agent colour', () => {
  const edge = (accent?: string) => (cardEdge(accent) as Record<string, string>)['--agent-edge'];
  it('on its frame and fill for every colour but amber and rose', () => {
    for (const name of ['teal', 'violet', 'slate', 'sky', 'mint']) expect(edge(`var(--agent-${name})`)).toBe(`var(--agent-${name})`);
  });
  it('and keeps the neutral border for amber, rose and no colour', () => {
    for (const accent of ['var(--agent-amber)', 'var(--agent-rose)', undefined, '']) expect(edge(accent)).toBe('var(--border)');
  });
  it('offers aura and ring frames and an agent fill, and a design can use them', () => {
    expect(frames).toEqual(expect.arrayContaining(['aura', 'ring']));
    expect(fills).toContain('agent-colour');
    const designs = [{ id: 'a', name: 'Aura', layout: { ...presets.minimal!, frame: 'aura' as const, fill: 'agent-colour' as const } }, { id: 'r', name: 'Ring', layout: { ...presets.minimal!, frame: 'ring' as const } }];
    expect(parseDesignFile(designFile(designs))?.map(d => [d.layout.frame, d.layout.fill])).toEqual([['aura', 'agent-colour'], ['ring', 'base']]);
  });
});
