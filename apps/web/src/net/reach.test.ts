// ADR-0175 decision 6 (t-6332 slice C): how mail reaches a running agent, as its machine says it (`AgentSnapshot.mesh_reach`,
// `AgentReachChanged`). Words only; kept for a running agent of the machine that says it, cleared with its process; `none` shows
// "Can't receive mail" on its tile and pane, and Team names each live member's reach.
import { describe, expect, it } from 'vitest';
import { noMailWhy, reachWords, showsNoMail, showsWakesOnMail } from '../components/NoMailChip';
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

  // t-6402: a stopped agent its machine says mail may resume (its run ended by itself), as the hub keeps it.
  it('keeps resume for a stopped agent only after its own end, which anything else clears', () => {
    const started = { body: 'agentStarted' as const, agentStarted: { agentId: 'a', nodeId: 'n', kind: 'k' } };
    const exited = { body: 'agentExited' as const, agentExited: { agentId: 'a', exitCode: 0 } };
    const v = emptyView();
    applyEvent(v, 1, { producerId: 'n', ...started });
    // Said while it runs (before its end): not a running agent's word, and its end clears it anyway.
    applyEvent(v, 2, { producerId: 'n', ...reach('a', 'resume') });
    applyEvent(v, 3, { producerId: 'n', ...exited });
    expect(tile(v)?.meshReach).toBeUndefined();
    // After its end: kept, shown as "Wakes on mail" on the closed card.
    applyEvent(v, 4, { producerId: 'n', ...reach('a', 'resume') });
    expect(tile(v)?.meshReach).toEqual({ reach: 'resume', reason: '' });
    expect(showsWakesOnMail(tile(v)!)).toBe(true);
    // Another machine cannot clear it; any other word, a reason or none does.
    applyEvent(v, 5, { producerId: 'm', ...reach('n/a', '') });
    expect(tile(v)?.meshReach?.reach).toBe('resume');
    for (const [r, why] of [['unread', ''], ['resume', 'no_mesh_tool'], ['', '']] as const) {
      applyEvent(v, 6, { producerId: 'n', ...reach('a', 'resume') });
      applyEvent(v, 7, { producerId: 'n', ...reach('a', r, why) });
      expect(tile(v)?.meshReach, `${r} ${why}`).toBeUndefined();
    }
    // Its machine's start clears it (the machine says it again), and so does its next start.
    applyEvent(v, 8, { producerId: 'n', ...reach('a', 'resume') });
    applyEvent(v, 9, { producerId: 'n', body: 'nodeOnline', nodeOnline: { nodeId: 'n', hostname: 'laptop' } });
    expect(tile(v)?.meshReach).toBeUndefined();
    applyEvent(v, 10, { producerId: 'n', ...reach('a', 'resume') });
    expect(tile(v)?.meshReach?.reach).toBe('resume');
    applyEvent(v, 11, { producerId: 'n', ...started });
    expect(tile(v)?.meshReach).toBeUndefined();
    expect(showsWakesOnMail(tile(v)!)).toBe(false);

    // An agent its machine's start stopped (no end of its own) takes none.
    const w = emptyView();
    applyEvent(w, 1, { producerId: 'n', ...started });
    applyEvent(w, 2, { producerId: 'n', body: 'nodeOnline', nodeOnline: { nodeId: 'n', hostname: 'laptop' } });
    applyEvent(w, 3, { producerId: 'n', ...reach('a', 'resume') });
    expect(tile(w)?.meshReach).toBeUndefined();

    // From a snapshot: a stopped agent's resume, and nothing else.
    const snap = (running: boolean, r: string) => fromSnapshot({ pos: 5, nodes: [{ nodeId: 'n', hostname: 'laptop', online: true }],
      agents: [{ agentId: 'n/a', nodeId: 'n', kind: 'k', running, meshReach: r }] });
    expect(tile(snap(false, 'resume'))?.meshReach).toEqual({ reach: 'resume', reason: '' });
    expect(showsWakesOnMail(tile(snap(false, 'resume'))!)).toBe(true);
    expect(tile(snap(false, 'wake'))?.meshReach).toBeUndefined();
    expect(showsWakesOnMail({ meshReach: { reach: 'resume', reason: '' } })).toBe(false);
  });
});
