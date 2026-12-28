// @vitest-environment jsdom
import { TeamContext, type TeamSource } from './teamSource';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { agora } from '../gen/agora.js';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { CommandBody } from '../net/live';
import { runHex, teamKey, type TeamV } from '../net/team';
import type { BoardModel } from '../net/view';
import { CloseAgentMenu } from './CloseAgent';
import { LeaderMenu, leaderChoices } from './LeaderMenu';
import { GuideSection, ProjectTeam } from './ProjectTeam';
import { guideItem } from '../net/guide';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const run = (byte: number) => new Uint8Array(16).fill(byte);
const hex = (byte: number) => runHex(run(byte))!;
const board: BoardModel = { projectId: 'p', project: 'proj', folders: [], tasks: [], leases: [] };
const agent = (id: string, first: number, live: number): AgentTileModel => ({ id: `m1/${id}`, name: `${id} name`, accent: '#888', kind: 'claude', machine: 'm1', machineId: 'm1',
  workspace: '', state: 'idle', preview: '', projectId: 'p', firstRunId: hex(first), runId: run(live) });
const team: TeamV = { projectId: 'p', writer: '', version: '9007199254740993', members: [
  { identity: { node: 'm1', agent: 'agent-1', firstRun: hex(1) }, role: 'leader', boundRun: hex(11) },
  { identity: { node: 'm1', agent: 'agent-2', firstRun: hex(2) }, role: 'reviewer', boundRun: hex(12) },
] };
const agents = [agent('agent-1', 1, 11), agent('agent-2', 2, 12), agent('agent-5', 5, 15)];

let host: HTMLElement;
let root: Root;
let sent: { node: string; body: CommandBody }[];
beforeEach(() => {
  setLanguage('en');
  sent = [];
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

function show(extra: Partial<TeamSource> = {}, held: TeamV = team) {
  const source: TeamSource = { teams: new Map([[teamKey('p', ''), held]]), agents, online: new Set(['m1']), speaks: () => true,
    send: async (r) => { sent.push(r); }, ...extra };
  act(() => root.render(<TeamContext.Provider value={source}><ProjectTeam board={board} machines={[]} /></TeamContext.Provider>));
}
const button = (text: string) => [...document.querySelectorAll('button')].find((b) => b.textContent === text);
const click = async (el: Element | null | undefined) => { expect(el).toBeTruthy(); await act(async () => { (el as HTMLElement).click(); }); };

describe('ADR-0155 the owner changes the team', () => {
  it('waits for a team writer before requesting project specialists (t-9613)', async () => {
    const draw = async (model: BoardModel, held?: TeamV) => {
      const source: TeamSource = {
        agents, online: new Set(['m1']), speaks: () => true, specialists: true,
        teams: new Map(held ? [[teamKey('p', held.writer), held]] : []),
        send: async request => {
          sent.push(request);
          return { specialistCatalogue: { projectId: 'p' } };
        },
      };
      await act(async () => { root.render(<TeamContext.Provider value={source}>
        <ProjectTeam board={model} machines={[]} />
      </TeamContext.Provider>); });
      await act(async () => { await vi.dynamicImportSettled(); });
    };
    await draw(board);
    expect(button('Choose leader')).toBeTruthy();
    expect(sent).toEqual([]);
    await draw({ ...board, teamWriter: 'm1' });
    expect(sent).toMatchObject([{ node: 'm1', body: { specialistRequest: { read: true } } }]);
    await draw(board);
    expect(host.textContent).not.toContain('Project specialists');
    await draw({ ...board, shared: true });
    await draw(board, team);
    expect(sent.map(r => r.node)).toEqual(['m1', '', '']);
  });

  it('offers the right leader action only to an owner with a current unambiguous team', () => {
    const source: TeamSource = { teams: new Map([[teamKey('p', ''), team]]), agents, online: new Set(['m1']), speaks: () => true, send: vi.fn() };
    const choices = leaderChoices(source, [board]);
    expect(choices.get('m1/agent-1')?.label).toBe('team-remove-leader');
    expect(choices.get('m1/agent-2')?.label).toBe('team-change-leader');
    expect(leaderChoices({ ...source, teams: undefined }, [board]).get('m1/agent-5')?.label).toBe('team-make-leader');
    expect(leaderChoices({ ...source, send: undefined }, [board]).size).toBe(0);
    expect(leaderChoices({ ...source, online: new Set() }, [board]).size).toBe(0);
    expect(leaderChoices({ ...source, teams: new Map([[teamKey('p', ''), { ...team, stale: true }]]) }, [board]).size).toBe(0);
    expect(leaderChoices(source, [board, { ...board, teamWriter: 'm1' }]).get('m1/agent-1')).toBeUndefined();
    expect(source.send).not.toHaveBeenCalled();
  });

  it('confirms the menu choice, discards a stale confirmation and sends the selected run', async () => {
    const draw = (held: TeamV) => {
      const source: TeamSource = { teams: new Map([[teamKey('p', ''), held]]), agents, online: new Set(['m1']), speaks: () => true,
        send: async r => { sent.push(r); } };
      act(() => root.render(<TeamContext.Provider value={source}><LeaderMenu boards={[board]}>
        <CloseAgentMenu agent={agents[2]!} />
      </LeaderMenu></TeamContext.Provider>));
    };
    const open = async () => {
      await click(host.querySelector('button'));
      await click([...document.querySelectorAll('[role="menuitem"]')].find(el => el.textContent?.includes('Change leader')));
    };
    draw(team);
    await open();
    expect(document.querySelector('[role="dialog"]')?.textContent).toContain('agent-5 name');
    draw({ ...team, version: '9007199254740994' });
    expect(document.querySelector('[role="dialog"]')).toBeNull();
    expect(sent).toHaveLength(0);
    await open();
    await click(button('Change leader'));
    expect(sent).toHaveLength(1);
    const set = agora.v1.CommandRequest.decode(agora.v1.CommandRequest.encode(sent[0]!.body).finish()).teamRoleSet!;
    expect([String(set.expectedTeamVersion), set.agent?.agentId, runHex(set.expectedRunId)]).toEqual(['9007199254740994', 'agent-5', hex(15)]);
  });

  it('changes the leader only after choosing an agent and confirming, at the version held', async () => {
    show();
    await click(button('Change leader'));
    const make = button('Make leader');
    expect(make?.disabled).toBe(true);
    // The current leader is not offered again.
    expect(document.querySelector('[data-team-candidate="m1/agent-1"]')).toBeNull();
    await click(document.querySelector('[data-team-candidate="m1/agent-5"]'));
    expect(document.querySelector('[data-team-confirm]')?.textContent).toBe("agent-5 name becomes this project's leader. agent-1 name keeps no role.");
    expect(sent).toEqual([]);
    await click(button('Make leader'));
    expect(sent).toHaveLength(1);
    expect(sent[0]?.node).toBe('');
    const set = agora.v1.CommandRequest.decode(agora.v1.CommandRequest.encode(sent[0]!.body).finish()).teamRoleSet!;
    expect([set.projectId, String(set.expectedTeamVersion), set.agent?.agentId, runHex(set.agent?.firstRunId), runHex(set.expectedRunId), set.role])
      .toEqual(['p', '9007199254740993', 'agent-5', hex(5), hex(15), agora.v1.TeamRole.TEAM_ROLE_LEADER]);
    expect(document.querySelector('[data-team-dialog]')).toBeNull();
  });

  it('keeps the dialog open with the writer\'s refusal in words', async () => {
    show({ send: async () => { throw Object.assign(new Error(), { code: 'protocol.invalid_message', params: { field: 'team_version' } }); } });
    await click(button('Change leader'));
    await click(document.querySelector('[data-team-candidate="m1/agent-5"]'));
    await click(button('Make leader'));
    expect(document.querySelector('[data-team-dialog] [role=alert]')?.textContent).toBe('Someone changed the team first. Look at it again, then choose again.');
  });

  it('gives a role to an agent without one, tied to its current run', async () => {
    show();
    await click(button('Give a role'));
    expect(document.querySelector('[data-team-candidate="m1/agent-2"]')).toBeNull();
    await click(document.querySelector('[data-team-role="board_keeper"]'));
    await click(document.querySelector('[data-team-candidate="m1/agent-5"]'));
    await click(button('Give the role'));
    const set = sent[0]?.body.teamRoleSet;
    expect([set?.role, set?.agent?.agentId, runHex(set?.expectedRunId ?? undefined)]).toEqual([agora.v1.TeamRole.TEAM_ROLE_BOARD_KEEPER, 'agent-5', hex(15)]);
  });

  it('changes and removes a member\'s role from its row', async () => {
    show();
    const row = document.querySelector('[data-team-member="m1/agent-2"]');
    await click(row?.querySelector('[data-team-actions]'));
    await click(row?.querySelector('[data-team-action="role-developer"]'));
    expect([sent[0]?.body.teamRoleSet?.role, runHex(sent[0]?.body.teamRoleSet?.expectedRunId ?? undefined)]).toEqual([agora.v1.TeamRole.TEAM_ROLE_DEVELOPER, hex(12)]);
    await click(row?.querySelector('[data-team-actions]'));
    await click(row?.querySelector('[data-team-action="clear"]'));
    expect(sent[1]?.body.teamRoleSet?.clear).toBe(true);
  });

  it('offers a member whose agent runs again to give the role to that run', async () => {
    show({ agents: [agent('agent-1', 1, 21), agent('agent-2', 2, 12)] });
    const row = document.querySelector('[data-team-member="m1/agent-1"]');
    expect(row?.getAttribute('data-team-state')).toBe('not-running');
    // t-9208: it runs (a new run the role is not given to yet), so it does not say "not running".
    expect(row?.textContent).toContain('Leader restarted');
    expect(row?.textContent).not.toContain('not running');
    await click(row?.querySelector('[data-team-actions]'));
    await click(row?.querySelector('[data-team-action="current-run"]'));
    expect([sent[0]?.body.teamRoleSet?.role, runHex(sent[0]?.body.teamRoleSet?.expectedRunId ?? undefined)]).toEqual([agora.v1.TeamRole.TEAM_ROLE_LEADER, hex(21)]);
  });

  it('offers no change to a window that is not the owner\'s, or while the team is stale', () => {
    show({ send: undefined });
    expect(document.querySelector('[data-team-actions]')).toBeNull();
    expect(button('Change leader')).toBeUndefined();
    show({}, { ...team, members: [], stale: true });
    expect(button('Choose leader')).toBeUndefined();
    expect(button('Give a role')).toBeUndefined();
  });

  it('lists ineligible agents dimmed with their reason and a Start one here button for other-project agents', async () => {
    const mixed: AgentTileModel[] = [
      agent('agent-5', 5, 15),
      { ...agent('agent-other', 6, 16), projectId: 'other', project: 'other-repo', kind: 'codex' },
      { ...agent('agent-offline', 7, 17), machineId: 'm2', id: 'm2/agent-offline', machine: 'm2' },
      { ...agent('agent-ended', 8, 18), closed: true },
      { ...agent('agent-legacy', 9, 19), firstRunId: undefined },
      { ...agent('agent-term', 10, 20), kind: 'shell' },
    ];
    show({ agents: mixed });
    await click(button('Give a role'));
    expect(document.querySelectorAll('[data-team-candidate]')).toHaveLength(1);
    const dimmed = [...document.querySelectorAll('[data-team-ineligible]')];
    expect(dimmed).toHaveLength(5);
    const text = dimmed.map((el) => el.textContent).join('\n');
    expect(text).toContain('Works in other-repo');
    expect(text).toContain('Its machine is offline');
    expect(text).toContain('Ended');
    expect(text).toContain('Started before roles: restart it to give it a role');
    expect(text).toContain('A plain terminal');
  });

  it('ignores rapid double-click on GuideSection share and Make leader (F516928, F516929)', async () => {
    const publish = vi.fn(() => new Promise<never>(() => {}));
    act(() => root.render(<GuideSection source={{ list: async () => [], publish, remove: async () => ({ ok: true }), canSign: true } as never} projectId="p" agents={[]} />));
    await act(async () => { for (let i = 0; i < 4; i++) await Promise.resolve(); });
    const shareBtn = host.querySelector('[data-team-guide-share]') as HTMLButtonElement;
    act(() => {
      shareBtn.click();
      shareBtn.click();
    });
    expect(publish).toHaveBeenCalledTimes(1);

    const send = vi.fn(() => new Promise<void>(() => {}));
    show({ send });
    await click(button('Change leader'));
    await click(document.querySelector('[data-team-candidate="m1/agent-5"]'));
    const makeBtn = button('Make leader') as HTMLButtonElement;
    act(() => {
      makeBtn.click();
      makeBtn.click();
    });
    expect(send).toHaveBeenCalledTimes(1);
  });

  it('clears busy and ignores stale rejection when send drops while act() is in flight (F517009)', async () => {
    let rejectStale!: (e: unknown) => void;
    const staleSend = vi.fn(() => new Promise<void>((_, rej) => { rejectStale = rej; }));
    const freshSend = vi.fn(async () => {});

    show({ send: staleSend });
    await click(host.querySelector('[data-team-actions]'));
    await click(host.querySelector('[data-team-action="clear"]'));
    expect(staleSend).toHaveBeenCalledTimes(1);

    show({ send: undefined });
    show({ send: freshSend });

    await act(async () => { rejectStale(new Error('stale')); });
    expect(host.querySelector('[role="alert"]')).toBeNull();

    await click(host.querySelector('[data-team-actions]'));
    await click(host.querySelector('[data-team-action="clear"]'));
    expect(freshSend).toHaveBeenCalledTimes(1);
  });

  it('treats guide scoped to projectId differing by case or .git suffix as current, not elsewhere', async () => {
    const item = { ...guideItem(), hash: 'h', scope: { projectId: 'github.com/org/repo#1', kinds: [] }, issuedMs: 1, signer: 'd', refused: [] };
    const source = { list: async () => [item], publish: async () => ({ ok: true }), remove: async () => ({ ok: true }), canSign: true } as never;

    // Control: literal match
    await act(async () => { root.render(<GuideSection source={source} projectId="github.com/org/repo#1" agents={[]} />); });
    expect(host.querySelector('[data-team-guide]')?.getAttribute('data-team-guide')).toBe('current');

    // Bug: unfolded projectId marks guide as 'elsewhere'
    await act(async () => { root.render(<GuideSection source={source} projectId="github.com/Org/Repo.git#1" agents={[]} />); });
    expect(host.querySelector('[data-team-guide]')?.getAttribute('data-team-guide')).toBe('current');
  });
});
