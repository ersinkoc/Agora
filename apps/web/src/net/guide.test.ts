// t-2126 (ADR-0155 point 11): the Agora guide as a shared skill.
import { describe, expect, it } from 'vitest';
import { GUIDE_NAME, guideItem, guideState, headerDescription } from './guide';
import type { SharedItem } from './share';

const shared = (over: Partial<SharedItem> = {}): SharedItem => ({ ...guideItem(), hash: 'h', scope: { projectId: '', kinds: [] }, issuedMs: 1, signer: 'd', refused: [], ...over } as SharedItem);

describe('the Agora guide', () => {
  it('is the skill this release ships, with its own header\'s name and description', () => {
    const item = guideItem();
    expect([item.name, item.kind, item.skill?.files.map((f) => f.path)]).toEqual([GUIDE_NAME, 'skill', ['SKILL.md']]);
    expect(item.skill?.files[0]?.content).toMatch(/^---\nname: agora-mesh\n/);
    expect(item.skill?.description).toMatch(/^When you run inside Agora/);
    expect(headerDescription('---\nname: x\ndescription: plain words\n---\n\nbody')).toBe('plain words');
    expect(headerDescription('no header')).toBe('');
  });

  it('is current only when shared with this release\'s text, else other or none', () => {
    expect(guideState([]).state).toBe('none');
    expect(guideState([shared({ name: 'other-skill' })]).state).toBe('none');
    expect(guideState([shared()]).state).toBe('current');
    const older = shared({ skill: { description: 'older', files: [{ path: 'SKILL.md', content: '---\nname: agora-mesh\ndescription: "older"\n---\n\nold' }] } });
    expect(guideState([older])).toEqual({ state: 'other', item: older });
    const extra = shared({ skill: { ...guideItem().skill!, files: [...guideItem().skill!.files, { path: 'notes.md', content: 'x' }] } });
    expect(guideState([extra]).state).toBe('other');
  });
});
