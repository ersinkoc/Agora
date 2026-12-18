// t-2126 (ADR-0155 point 11): the Agora guide as a shared skill.
import { describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import { GUIDE_NAME, TAKES_NO_SKILLS, agentsWithoutGuide, guideItem, guideState, headerDescription } from './guide';
import { refusalWords, type SharedItem } from './share';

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

  it('names a project\'s agents whose kind takes no shared skills, and says why in words on their shared chip (t-2983)', () => {
    const a = (id: string, projectId: string, code?: string, name = GUIDE_NAME) => ({ id, projectId, ...(code ? { notGivenItems: [{ name, code }] } : {}) });
    const agents = [a('1', 'p', TAKES_NO_SKILLS), a('2', 'p'), a('3', 'q', TAKES_NO_SKILLS), a('4', 'p', 'skills_not_loaded'), a('5', 'p', TAKES_NO_SKILLS, 'review')];
    expect(agentsWithoutGuide(agents, 'p').map((x) => x.id)).toEqual(['1']);
    const words = refusalWords({ node: '', code: 'share.refused', reason: TAKES_NO_SKILLS });
    expect(words.key).toBe('shared-refused-kind-takes-no-skills');
    for (const lang of ['en', 'tr']) {
      setLanguage(lang);
      expect(t(words.key), lang).not.toBe(words.key);
    }
    setLanguage('en');
  });

  it('matches agentsWithoutGuide when agent.projectId differs by case or .git suffix', () => {
    const item = { name: GUIDE_NAME, code: TAKES_NO_SKILLS };
    expect(agentsWithoutGuide([{ projectId: 'github.com/Org/Repo.git#1', notGivenItems: [item] }], 'github.com/org/repo#1')).toHaveLength(1);
  });
});
