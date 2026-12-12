// ADR-0175 decision 6 (t-6332 slice C): how mail reaches a running agent, as its machine says it (`AgentSnapshot.mesh_reach`,
// `AgentReachChanged`). Words only; kept for a running agent of the machine that says it, cleared with its process; `none` shows
// "Can't receive mail" on its tile and pane, and Team names each live member's reach.
import { describe, expect, it } from 'vitest';
import { noMailWhy, reachWords, showsNoMail } from '../components/NoMailChip';
import { applyEvent, emptyView, fromSnapshot, reachOf, tiles } from './view';

const tile = (v: ReturnType<typeof emptyView>) => tiles(v).find((x) => x.id === 'n/a');
const reach = (agentId: string, r: string, reason = '') => ({ body: 'agentReachChanged' as const, agentReachChanged: { agentId, reach: r, reason } });

describe('an agent\'s reach', () => {
  it('is words only, at most 32 bytes of [a-z_] each', () => {
    expect(reachOf('none', 'no_mesh_tool')).toEqual({ reach: 'none', reason: 'no_mesh_tool' });
    expect(reachOf('wake', '')).toEqual({ reach: 'wake', reason: '' });
    for (const [r, why] of [['', 'no_mesh_tool'], ["Can't", ''], ['none', 'no mesh tool'], ['a'.repeat(33), ''], [undefined, undefined]] as const)
      expect(reachOf(r, why)).toBeUndefined();
  });

  it('comes from the machine that runs it, while it runs, and goes with its process', () => {
    const v = emptyView();
    applyEvent(v, 1, { producerId: 'n', body: 'agentStarted', agentStarted: { agentId: 'a', nodeId: 'n', kind: 'k' } });
    applyEvent(v, 2, { producerId: 'n', ...reach('a', 'none', 'no_mesh_tool') });
    expect(tile(v)?.meshReach).toEqual({ reach: 'none', reason: 'no_mesh_tool' });
    // Another machine cannot say it.
    applyEvent(v, 3, { producerId: 'm', ...reach('n/a', 'wake') });
    expect(tile(v)?.meshReach?.reach).toBe('none');
    applyEvent(v, 4, { producerId: 'n', ...reach('a', 'NONE') });
    expect(tile(v)?.meshReach).toBeUndefined();
    applyEvent(v, 5, { producerId: 'n', ...reach('a', 'waiting') });
    applyEvent(v, 6, { producerId: 'n', body: 'agentExited', agentExited: { agentId: 'a', exitCode: 0 } });
    expect(tile(v)?.meshReach).toBeUndefined();
    applyEvent(v, 7, { producerId: 'n', ...reach('a', 'none') });
    expect(tile(v)?.meshReach).toBeUndefined();

    const s = fromSnapshot({ pos: 5, nodes: [{ nodeId: 'n', hostname: 'laptop', online: true }],
      agents: [{ agentId: 'n/a', nodeId: 'n', kind: 'k', running: true, meshReach: 'none', meshReachReason: 'no_mesh_tool' }] });
    expect(tile(s)?.meshReach).toEqual({ reach: 'none', reason: 'no_mesh_tool' });
    const ended = fromSnapshot({ pos: 5, nodes: [{ nodeId: 'n', hostname: 'laptop', online: true }],
      agents: [{ agentId: 'n/a', nodeId: 'n', kind: 'k', running: false, meshReach: 'none' }] });
    expect(tile(ended)?.meshReach).toBeUndefined();
  });

  it('shows "Can\'t receive mail" only for none, with why', () => {
    expect(showsNoMail({ meshReach: { reach: 'none', reason: 'no_mesh_tool' } })).toBe(true);
    expect(showsNoMail({ meshReach: { reach: 'none', reason: '' }, closed: true })).toBe(false);
    expect(showsNoMail({ meshReach: { reach: 'wake', reason: '' } })).toBe(false);
    expect(showsNoMail({})).toBe(false);
    expect(noMailWhy({ meshReach: { reach: 'none', reason: 'no_mesh_tool' } })).toMatch(/mail tool/);
    expect(noMailWhy({ meshReach: { reach: 'none', reason: 'no_ready_rule' } })).toMatch(/Nothing on its machine/);
  });

  it('is named in Team for each known word, and nothing for another', () => {
    expect(reachWords({ state: 'idle', meshReach: { reach: 'waiting', reason: '' } })).toBe('Waiting for mail');
    expect(reachWords({ state: 'working', meshReach: { reach: 'wake', reason: '' } })).toBe('Woken by mail');
    expect(reachWords({ state: 'working', meshReach: { reach: 'unread', reason: '' } })).toBe('Reads mail when it looks');
    expect(reachWords({ state: 'working', meshReach: { reach: 'none', reason: 'no_mesh_tool' } })).toBe("Can't receive mail");
    expect(reachWords({ state: 'idle', meshReach: { reach: 'later', reason: '' } })).toBeUndefined();
    expect(reachWords(undefined)).toBeUndefined();
  });

  it('says it waits for mail only while the agent stands at the end of its turn, never beside Working or Needs you', () => {
    const waiting = { reach: 'waiting', reason: '' };
    expect(reachWords({ state: 'finished', meshReach: waiting })).toBe('Waiting for mail');
    for (const state of ['working', 'needs-you', 'unknown'] as const) expect(reachWords({ state, meshReach: waiting })).toBeUndefined();
  });
});
