// ADR-0156 slice 2 (t-2155): the hub's answer as the window reads it: no word it does not know is taken for a good one, and the tone
// says danger only for a route used up or nearly so.
import { describe, expect, it, vi } from 'vitest';
import { quotaViewAccess, quotaViewOf, routeStateKey, routeTone, type RouteState } from './quotaView';

const route = (over: Partial<RouteState> = {}): RouteState => ({
  route: 'team-max', kind: 'claude-code', grouped: true, state: 'fresh', level: 'ok', reason: '', machine: 'laptop', window: 'five_hour',
  observedAt: 1, resetsAt: 2, ready: true, ...over,
});

describe('a project\'s plan limits view (ADR-0156 slice 2)', () => {
  it('reads the hub\'s answer, and a state word it does not know is unknown', () => {
    const v = quotaViewOf({
      share: true, nowMs: 50,
      routes: [{ route: 'team-max', kind: 'claude-code', grouped: true, state: 'fresh', level: 'low', nodeId: 'laptop', window: 'five_hour', observedAtMs: 40, resetsAtMs: 90, ready: true },
        { route: 'solo', state: 'exploded' }],
      notShared: ['desk'],
      allowed: [{ route: 'team-max', kind: 'claude-code', wouldStartOn: ['laptop', 'mini'] }],
      agents: [{ agentId: 'laptop/agent-1', nodeId: 'laptop', kind: 'claude-code', route: 'team-max', give: 'ok' }],
    });
    expect(v.share).toBe(true);
    expect(v.now).toBe(50);
    expect(v.routes[0]).toMatchObject({ route: 'team-max', level: 'low', machine: 'laptop', observedAt: 40, resetsAt: 90, ready: true });
    expect(v.routes[1]?.state).toBe('unknown');
    expect(v.allowed[0]?.startOn).toEqual(['laptop', 'mini']);
    expect(v.agents[0]).toMatchObject({ agentId: 'laptop/agent-1', give: 'ok' });
    expect(quotaViewOf(undefined)).toMatchObject({ share: false, routes: [], agents: [] });
  });

  it('says danger only for a route used up, amber for one from 80 percent, and names each state', () => {
    expect(routeTone(route({ state: 'exhausted' }))).toBe('danger');
    expect(routeTone(route({ level: 'critical' }))).toBe('needs'); // nearly used up: amber, as the chip, the rings and Usage
    expect(routeTone(route({ level: 'low' }))).toBe('needs');
    for (const r of [route(), route({ state: 'reset' }), route({ state: 'unknown', reason: 'aged' })]) {
      expect(routeTone(r)).toBe('plain');
    }
    expect(routeStateKey(route())).toBe('quota-view-state-ok');
    expect(routeStateKey(route({ level: 'critical' }))).toBe('quota-view-state-critical');
    expect(routeStateKey(route({ ready: false }))).toBe('quota-view-state-uncoupled');
    expect(routeStateKey(route({ state: 'unknown', reason: 'never_observed' }))).toBe('quota-view-state-never');
    expect(routeStateKey(route({ state: 'unknown', reason: 'aged' }))).toBe('quota-view-state-aged');
  });

  it('asks the hub for the project and refuses an answer of another kind', async () => {
    const command = vi.fn(async () => ({ projectQuotaView: { projectId: 'p1', share: false, nowMs: 5 } }));
    const access = quotaViewAccess(command);
    expect((await access.view('p1')).share).toBe(false);
    expect(command).toHaveBeenCalledWith('', { projectQuotaViewGet: { projectId: 'p1' } });
    command.mockResolvedValueOnce({} as never);
    await expect(access.view('p1')).rejects.toMatchObject({ code: 'protocol.invalid_message' });
  });
});
