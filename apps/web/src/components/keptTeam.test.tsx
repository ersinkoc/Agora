// ADR-0174: a machine that keeps a newer shared team than your Agora's, on the machine's row and the project's Team tab.
import { TeamContext, type TeamSource } from './teamSource';
import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { applyEvent, fromSnapshot, machines, type BoardModel } from '../net/view';
import { teamKey, type TeamV } from '../net/team';
import { applyTeamStatementRefused, type TeamRefusals, type TeamRefusalV } from '../net/teamRefused';
import { MachineKeptTeams, TeamKeptNotices } from './KeptTeam';
import { projectNames } from '../net/chatRooms';
import { ProjectTeam } from './ProjectTeam';

const refusal = (extra: Partial<TeamRefusalV> = {}): TeamRefusalV => ({ projectId: 'github.com/acme/shop#9f1c2d', node: 'm1', kept: '9', hub: '7', sinceMs: 1, ...extra });
const text = (html: string) => html.replace(/<[^>]+>/g, ' ').replace(/[⁨⁩]/g, '').replace(/&quot;/g, '"').replace(/&#x27;/g, "'").replace(/\s+/g, ' ');

describe('ADR-0174 a machine that keeps a newer team', () => {
  it('says on the machine\'s row which project, both versions, and the command to copy', () => {
    const html = renderToStaticMarkup(<MachineKeptTeams kept={[refusal()]} machine="laptop" />);
    expect(text(html)).toContain('Keeps a newer team of github.com/acme/shop#9f1c2d (version 9) than your Agora (7)');
    expect(text(html)).toContain('stop Agora on laptop with "agora down"');
    expect(html).toContain('agora team reset-kept github.com/acme/shop#9f1c2d');
    // On one line, scrolling sideways on a narrow window rather than wrapping mid-command.
    expect(html).toContain('kit-copy__text kit-copy__text--line');
    // A machine of an earlier build did not say its own version.
    expect(text(renderToStaticMarkup(<MachineKeptTeams kept={[refusal({ kept: '0' })]} machine="laptop" />))).toContain('Keeps a newer team of github.com/acme/shop#9f1c2d than your Agora (7)');
    // By the name its agents give the project, the command still naming its id.
    const named = renderToStaticMarkup(<MachineKeptTeams kept={[refusal()]} machine="laptop" names={projectNames([{ projectId: 'github.com/Acme/Shop#9f1c2d', project: 'shop' }])} />);
    expect(text(named)).toContain('Keeps a newer team of shop (version 9)');
    expect(named).toContain('agora team reset-kept github.com/acme/shop#9f1c2d');
    expect(renderToStaticMarkup(<MachineKeptTeams kept={[]} machine="laptop" />)).toBe('');
    expect(renderToStaticMarkup(<MachineKeptTeams machine="laptop" />)).toBe('');
  });

  it('names each machine by its name on the Team tab', () => {
    const html = renderToStaticMarkup(<TeamKeptNotices refusals={[refusal(), refusal({ node: 'm2', kept: '0' })]} names={new Map([['m1', 'laptop']])} />);
    expect(text(html)).toContain('laptop keeps a newer team (version 9) than your Agora (7)');
    expect(text(html)).toContain('m2 keeps a newer team than your Agora (7)');
    expect(html.match(/data-team-kept=""/g)).toHaveLength(1);
  });

  it('shows on the shared project\'s Team tab only, whichever spelling of the project the board has', () => {
    const team: TeamV = { projectId: 'github.com/Acme/Shop.git#9f1c2d', writer: '', version: '7', members: [] };
    const refusals: TeamRefusals = new Map();
    applyTeamStatementRefused(refusals, 'hub', { projectId: 'github.com/acme/shop#9f1c2d', nodeId: 'm1', keptVersion: 9, hubVersion: 7 }, 1);
    const source: TeamSource = { teams: new Map([[teamKey(team.projectId, ''), team]]), agents: [], online: new Set(), speaks: () => true, refusals };
    const board: BoardModel = { projectId: team.projectId, project: 'shop', folders: [], tasks: [], leases: [] };
    const shared = renderToStaticMarkup(<TeamContext.Provider value={source}><ProjectTeam board={board} machines={[{ id: 'm1', name: 'laptop' }]} /></TeamContext.Provider>);
    expect(text(shared)).toContain('laptop keeps a newer team (version 9) than your Agora (7)');
    const own = renderToStaticMarkup(<TeamContext.Provider value={source}><ProjectTeam board={{ ...board, writer: { id: 'm1', name: 'laptop' } }} machines={[]} /></TeamContext.Provider>);
    expect(own).not.toContain('data-team-kept');
  });

  it('comes from the snapshot\'s shared team and the hub\'s events, onto the machine', () => {
    const v = fromSnapshot({ nodes: [{ nodeId: 'm1', hostname: 'laptop', online: true }], team: [{ projectId: 'github.com/acme/shop#9f1c2d', teamVersion: 7, refusedBy: [{ nodeId: 'm1', keptVersion: 9, hubVersion: 7, sinceMs: 5 }] }] });
    expect(machines(v)[0]?.keptTeams).toEqual([refusal({ sinceMs: 5 })]);
    applyEvent(v, 1, { producerId: 'hub', atMs: 9, body: 'teamStatementRefused', teamStatementRefused: { projectId: 'github.com/acme/shop#9f1c2d', nodeId: 'm1', keptVersion: 9, hubVersion: 7, cleared: true } });
    expect(machines(v)[0]?.keptTeams).toBeUndefined();
    // A machine cannot write it.
    applyEvent(v, 2, { producerId: 'm1', atMs: 10, body: 'teamStatementRefused', teamStatementRefused: { projectId: 'github.com/acme/shop#9f1c2d', nodeId: 'm1', keptVersion: 9, hubVersion: 7 } });
    expect(machines(v)[0]?.keptTeams).toBeUndefined();
    applyEvent(v, 3, { producerId: 'hub', atMs: 11, body: 'teamStatementRefused', teamStatementRefused: { projectId: 'github.com/acme/shop#9f1c2d', nodeId: 'm1', keptVersion: 10, hubVersion: 7 } });
    expect(machines(v)[0]?.keptTeams).toEqual([refusal({ kept: '10', sinceMs: 11 })]);
  });
});
