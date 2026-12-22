// @vitest-environment jsdom
// F518535: an agent whose machine is not connected is not shown with its last state as if it were now: its row, its card, its tile and
// the counts above them take "Machine away" from the agent itself.
import { beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { emptyView, tiles, type View } from '../net/view';
import { cardValue, type Facts } from './CardFace';
import { shownState } from './StateBadge';

beforeEach(() => setLanguage('en'));

const view = (online: boolean, running = true): View => {
  const v = emptyView();
  v.nodes.set('n1', { id: 'n1', hostname: 'laptop', online, capabilities: [] } as never);
  v.agents.set('n1/a', { nodeId: 'n1', kind: 'claude', state: 2, running, worktreeId: '', sinceMs: 1 } as never);
  return v;
};
const one = (v: View) => tiles(v)[0] as AgentTileModel;

describe('an agent whose machine is away', () => {
  it('knows it while it runs, and is itself again once the machine is there', () => {
    expect(one(view(true)).away).toBeUndefined();
    expect(shownState(one(view(true))).word).toBeUndefined();
    expect(one(view(false)).away).toBe(true);
    expect(shownState(one(view(false)))).toEqual({ state: 'unknown', word: 'Machine away', short: 'Machine away' });
    // It ended before: that is a fact, wherever its machine is.
    expect(one(view(false, false)).away).toBeUndefined();
  });

  it('says so on a designed card, without an age and without what it was doing', () => {
    const facts = (away: boolean) => ({ agent: { ...one(view(true)), state: 'working', since: 1, activity: { label: 'Reading' }, ...(away ? { away } : {}) }, now: 60_000 } as unknown as Facts);
    expect(cardValue('state', facts(false))).toBe('Working');
    expect(cardValue('time', facts(false))).toBeTruthy();
    expect(cardValue('state', facts(true))).toBe('Machine away');
    expect(cardValue('time', facts(true))).toBeUndefined();
  });
});
