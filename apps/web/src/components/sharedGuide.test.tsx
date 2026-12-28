// @vitest-environment jsdom
// t-2126 (ADR-0155 point 11): the Agora guide is offered in Settings → Shared with agents and in a project's Team tab, and is shared only
// through the ordinary signed publish, with this release's text.
import { TeamContext, type TeamSource } from './teamSource';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { guideItem } from '../net/guide';
import type { ShareItemDef, ShareScopeDef, SharedItem, SharedSource } from '../net/share';
import { teamKey } from '../net/team';
import type { BoardModel } from '../net/view';
import { ProjectTeam } from './ProjectTeam';
import { SharedSettings } from './SharedSettings';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const guide = (over: Partial<SharedItem> = {}): SharedItem => ({ ...guideItem(), hash: 'g', issuedMs: 500, signer: 'web-1', scope: { projectId: '', kinds: [] }, refused: [], ...over } as SharedItem);
const older = (scope = '') => guide({ scope: { projectId: scope, kinds: [] }, skill: { description: 'older', files: [{ path: 'SKILL.md', content: '---\nname: agora-mesh\ndescription: "older"\n---\n\nold' }] } });

function fake(items: SharedItem[], refuse = false) {
  const published: { item: ShareItemDef; scope: ShareScopeDef; after?: number }[] = [];
  const source: SharedSource = {
    list: vi.fn(async () => items),
    publish: vi.fn(async (item, scope, after) => { published.push({ item, scope, after }); return refuse ? { ok: false as const, code: 'approval.signature_invalid' } : { ok: true as const }; }),
    remove: vi.fn(async () => ({ ok: true as const })),
  };
  return { source, published };
}

let root: Root;
let host: HTMLDivElement;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });
const click = async (el: Element | null | undefined) => { expect(el).toBeTruthy(); await act(async () => { (el as HTMLElement).click(); }); };

describe('the Agora guide in Settings → Shared with agents', () => {
  const settings = async (source: SharedSource, canSign = true) => {
    await act(async () => { root.render(<SharedSettings source={source} canSign={canSign} machineName={(id) => id} projects={[]} />); });
  };

  it('is offered when not shared, and shared for every project with this release\'s text', async () => {
    const { source, published } = fake([]);
    await settings(source);
    expect(host.querySelector('[data-shared-guide]')?.getAttribute('data-shared-guide')).toBe('none');
    await click(host.querySelector('[data-shared-guide-share]'));
    expect(published).toEqual([{ item: guideItem(), scope: { projectId: '', kinds: [] }, after: undefined }]);
  });

  it('is offered again for an older text, keeping where it was shared; not at all when current or without a device key', async () => {
    const { source, published } = fake([older('p1')]);
    await settings(source);
    expect(host.querySelector('[data-shared-guide]')?.getAttribute('data-shared-guide')).toBe('other');
    await click(host.querySelector('[data-shared-guide-share]'));
    expect(published).toEqual([{ item: guideItem(), scope: { projectId: 'p1', kinds: [] }, after: 500 }]);
    await settings(fake([guide()]).source);
    expect(host.querySelector('[data-shared-guide]')).toBeNull();
    await settings(fake([]).source, false);
    expect(host.querySelector('[data-shared-guide]')).toBeNull();
  });
});

describe('the Agora guide in Team', () => {
  const board: BoardModel = { projectId: 'p', project: 'proj', folders: [], tasks: [], leases: [] };
  const team = async (shared: SharedSource | undefined, owner = true, agents: TeamSource['agents'] = []) => {
    const source: TeamSource = { teams: new Map([[teamKey('p', ''), { projectId: 'p', writer: '', version: '1', members: [] }]]), agents, online: new Set(),
      speaks: () => true, ...(owner ? { send: async () => {} } : {}), ...(shared ? { shared } : {}) };
    await act(async () => { root.render(<TeamContext.Provider value={source}><ProjectTeam board={board} machines={[]} /></TeamContext.Provider>); });
  };
  const state = () => host.querySelector('[data-team-guide]')?.getAttribute('data-team-guide');

  it('says whether this project\'s agents get it, and shares it for every project when they do not', async () => {
    const none = fake([]);
    await team(none.source);
    expect(state()).toBe('none');
    await click(host.querySelector('[data-team-guide-share]'));
    expect(none.published.map((p) => p.scope)).toEqual([{ projectId: '', kinds: [] }]);
    expect(none.source.list).toHaveBeenCalledTimes(2);

    await team(fake([guide()]).source);
    expect([state(), host.querySelector('[data-team-guide-share]')]).toEqual(['current', null]);
    await team(fake([guide({ scope: { projectId: 'p', kinds: [] } })]).source);
    expect(state()).toBe('current');

    // Shared with another project only: offered again, for every project.
    const elsewhere = fake([guide({ scope: { projectId: 'q', kinds: [] } })]);
    await team(elsewhere.source);
    expect(state()).toBe('elsewhere');
    await click(host.querySelector('[data-team-guide-share]'));
    expect(elsewhere.published.map((p) => [p.scope.projectId, p.after])).toEqual([['', 500]]);
  });

  it('updates an older text where it was shared, says a refusal in words, and is not shown to a member', async () => {
    const old = fake([older('p')], true);
    await team(old.source);
    expect(state()).toBe('other');
    await click(host.querySelector('[data-team-guide-share]'));
    expect(old.published.map((p) => p.scope.projectId)).toEqual(['p']);
    expect(host.querySelector('[data-team-guide] [role=alert]')?.textContent).toBeTruthy();
    await team(fake([]).source, false);
    expect(state()).toBeUndefined();
    await team(undefined);
    expect(state()).toBeUndefined();
  });

  it('names the agents whose kind takes no shared skills, with the line for the project\'s instruction file (t-2983)', async () => {
    const agent = (id: string, projectId: string, notGivenItems?: { name: string; code: string }[]) =>
      ({ id, name: `wrongstack · ${id}`, projectId, state: 'idle', ...(notGivenItems ? { notGivenItems } : {}) }) as unknown as NonNullable<TeamSource['agents']>[number];
    const agents = [
      agent('a1', 'p', [{ name: 'agora-mesh', code: 'kind_takes_no_skills' }]),
      agent('a2', 'q', [{ name: 'agora-mesh', code: 'kind_takes_no_skills' }]),
      agent('a3', 'p', [{ name: 'review', code: 'kind_takes_no_skills' }]),
      agent('a4', 'p', [{ name: 'agora-mesh', code: 'skills_not_loaded' }]),
      agent('a5', 'p'),
    ];
    const notes = () => host.querySelector('[data-team-guide-no-skills]')?.textContent ?? '';
    for (const lang of ['en', 'tr']) {
      setLanguage(lang);
      await team(fake([guide()]).source, true, agents);
      expect(notes(), lang).toContain('wrongstack · a1');
      for (const other of ['a2', 'a3', 'a4', 'a5']) expect(notes(), lang).not.toContain(`· ${other}`);
      expect(notes(), lang).toContain('agora manual mesh');
      expect(notes(), lang).toContain('AGENTS.md');
    }
    setLanguage('en');
    await team(fake([guide()]).source, true, [agents[4]!]);
    expect(host.querySelector('[data-team-guide-no-skills]')).toBeNull();
  });
});
