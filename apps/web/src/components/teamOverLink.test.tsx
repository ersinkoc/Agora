// @vitest-environment jsdom
// F518996: the Team tab and an open Start an agent with a role over a dropped link (net/overLink.ts, the team source's away form).
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { useHeldOverLink } from '../net/overLink';
import { teamKey, type TeamV } from '../net/team';
import { teamRefusal } from '../net/teamActions';
import type { BoardModel } from '../net/view';
import { BoardView } from './BoardView';
import { GiveContext, type GiveApi, type StartForTask } from './GiveTask';
import { TeamContext, awayTeamSource, type TeamSource } from './ProjectTeam';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const board: BoardModel = { projectId: 'p', project: 'proj', folders: [], tasks: [], leases: [] };
const team: TeamV = { projectId: 'p', writer: '', version: '4', members: [] };
const starter: StartForTask = {
  projects: [{ node: 'm1', projectId: 'p', label: 'proj', path: '/w/proj' }],
  machines: [{ id: 'm1', name: 'm1', online: true } as StartForTask['machines'][number]],
  loadKinds: async () => [], inspect: async (_n, path) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false }),
  launch: async () => ({ agentId: 'agent-7' }),
};
const source = (agents: AgentTileModel[] = [], send = true): TeamSource => ({ teams: new Map([[teamKey('p', ''), team]]), agents, online: new Set(['m1']),
  speaks: () => true, ...(send ? { send: async () => {} } : {}) });
const give = { agents: [], machines: [], send: async () => ({ ok: true, queued: false }), start: starter } as unknown as GiveApi;
function Win({ live, hub, linkLive }: { live: TeamSource | undefined; hub: object | undefined; linkLive: boolean }) {
  const held = useHeldOverLink(live, hub, linkLive, true, awayTeamSource);
  return <GiveContext.Provider value={give}><TeamContext.Provider value={held}><BoardView board={board} onClose={() => {}} /></TeamContext.Provider></GiveContext.Provider>;
}
let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });
const render = (live: TeamSource | undefined, hub: object | undefined, linkLive = live !== undefined) => act(() => root.render(<Win live={live} hub={hub} linkLive={linkLive} />));
const q = <E extends Element = HTMLElement>(s: string) => document.querySelector<E>(s);
const brief = () => q<HTMLTextAreaElement>('[data-team-dialog="start"] textarea');
async function openAndType(s: TeamSource, hub: object) {
  render(s, hub);
  await act(async () => q('[data-project-tab="team"]')!.click());
  await act(async () => q('[data-team-start-open]')!.click());
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(brief(), 'Own the release notes.');
    brief()!.dispatchEvent(new Event('input', { bubbles: true }));
  });
}

describe('Start an agent with a role over a dropped link (F518996)', () => {
  it('keeps the brief while the link is away, Continue off and saying why, and goes on when it is back', async () => {
    const hub = {};
    await openAndType(source(), hub);
    render(undefined, hub);
    expect(brief()?.value).toBe('Own the release notes.');
    expect(q<HTMLButtonElement>('[data-team-start-continue]')!.disabled).toBe(true);
    expect(q('[data-team-start-away]')?.textContent).toBe(t('link-offline'));
    expect(q('[data-team-away]')).not.toBeNull();
    render(source(), hub);
    expect(brief()?.value).toBe('Own the release notes.');
    expect(q<HTMLButtonElement>('[data-team-start-continue]')!.disabled).toBe(false);
  });

  it('keeps the brief when the agents changed while away: the source of the return decides', async () => {
    const hub = {};
    await openAndType(source(), hub);
    render(undefined, hub);
    const other = { id: 'm1/agent-9', name: 'new', accent: '#888', kind: 'claude', machine: 'm1', machineId: 'm1', workspace: '', state: 'idle', preview: '', projectId: 'p' } as AgentTileModel;
    render(source([other]), hub);
    expect(brief()?.value).toBe('Own the release notes.');
  });

  it('closes when the right to start is gone with the link live, and shows nothing of another session or after a Lock', async () => {
    const hub = {};
    await openAndType(source(), hub);
    render(source([], false), hub);
    expect(q('[data-team-dialog="start"]')).toBeNull();
    await openAndType(source(), hub);
    render(undefined, {}, false);
    expect(q('[data-team-dialog="start"]')).toBeNull();
    render(undefined, undefined, false);
    expect(q('[data-team-dialog="start"]')).toBeNull();
  });

  it('says a change refused while away, or one whose answer was lost, in their own words', () => {
    expect(teamRefusal({ code: 'link.away' })).toBe('link-offline');
    expect(teamRefusal({ code: 'node.offline', unanswered: true })).toBe('team-answer-lost');
    expect(teamRefusal({ code: 'node.offline' })).not.toBe('team-answer-lost');
  });
});
