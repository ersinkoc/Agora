import { describe, expect, it } from 'vitest';
import { applyBrowserGone, applyBrowserSeen, dropBrowsersOf, MAX_BROWSERS } from './browsers';
import { applyEvent, emptyView, fromSnapshot, type View } from './view';

const seen = (extra: Record<string, unknown> = {}) => ({ agentId: 'a1', browserId: 'b-1', kind: 'BROWSER_KIND_CHROMIUM', headed: true, devtoolsPort: 9222, ...extra });

describe('the browsers a machine says', () => {
  it('are kept by machine, agent and id, and a repeat replaces', () => {
    let list = applyBrowserSeen([], 'laptop', seen(), 10);
    expect(list).toEqual([{ node: 'laptop', agentId: 'laptop/a1', browserId: 'b-1', kind: 'chromium', headed: true, devtoolsPort: 9222, allowOrigins: '', atMs: 10 }]);
    list = applyBrowserSeen(list, 'laptop', seen({ devtoolsPort: 0, headed: false }), 20);
    expect(list).toHaveLength(1);
    expect(list[0]).toMatchObject({ devtoolsPort: 0, headed: false, atMs: 20 });
    list = applyBrowserSeen(list, 'other', seen(), 30);
    expect(list.map((b) => b.node)).toEqual(['laptop', 'other']);
  });

  it('read the kind as its name or its number, and drop what is no browser', () => {
    expect(applyBrowserSeen([], 'm', seen({ kind: 2 }), 1)[0]?.kind).toBe('firefox');
    expect(applyBrowserSeen([], 'm', seen({ kind: 'BROWSER_KIND_WEBKIT' }), 1)[0]?.kind).toBe('webkit');
    for (const bad of [seen({ kind: 'BROWSER_KIND_UNSPECIFIED' }), seen({ kind: 9 }), seen({ agentId: '' }), seen({ agentId: 'x/y' }), seen({ browserId: '' }), seen({ browserId: 'b'.repeat(65) })]) {
      expect(applyBrowserSeen([], 'm', bad, 1)).toEqual([]);
    }
    expect(applyBrowserSeen([], 'm', undefined, 1)).toEqual([]);
    // A port out of range is no port.
    expect(applyBrowserSeen([], 'm', seen({ devtoolsPort: 70000 }), 1)[0]?.devtoolsPort).toBe(0);
  });

  it('go when their machine says so, and with their machine or agent', () => {
    const list = applyBrowserSeen(applyBrowserSeen([], 'm', seen(), 1), 'm', seen({ browserId: 'b-2' }), 2);
    expect(applyBrowserGone(list, 'm', { agentId: 'a1', browserId: 'b-1' }).map((b) => b.browserId)).toEqual(['b-2']);
    // Another machine's end never takes this machine's browser.
    expect(applyBrowserGone(list, 'other', { agentId: 'a1', browserId: 'b-1' })).toHaveLength(2);
    expect(dropBrowsersOf(list, 'm')).toEqual([]);
    expect(dropBrowsersOf(list, 'm/a1')).toEqual([]);
    expect(dropBrowsersOf(list, 'm/a')).toHaveLength(2);
  });

  it('are bounded', () => {
    let list = applyBrowserSeen([], 'm', seen(), 0);
    for (let i = 0; i < MAX_BROWSERS + 10; i++) list = applyBrowserSeen(list, 'm', seen({ browserId: `b-${i + 2}` }), i);
    expect(list).toHaveLength(MAX_BROWSERS);
    expect(list[list.length - 1]?.browserId).toBe(`b-${MAX_BROWSERS + 11}`);
  });
});

describe('the window\'s view', () => {
  let at = 0;
  const ev = (v: View, producerId: string, body: string, value: Record<string, unknown>) => applyEvent(v, ++at, { producerId, atMs: at, body, [body]: value } as never);
  const seen = (v: View, id: string, extra: Record<string, unknown> = {}, node = 'n1') => ev(v, node, 'browserSeen', { agentId: 'a', browserId: id, kind: 1, headed: true, ...extra });
  const shown = (v: View) => (v.browsers ?? []).map((b) => [b.agentId, b.browserId, b.devtoolsPort]);
  const running = () => { const v = emptyView(); ev(v, 'n1', 'nodeOnline', { nodeId: 'n1' }); ev(v, 'n1', 'agentStarted', { agentId: 'a', nodeId: 'n1' }); return v; };

  // The twin of the hub's `an_agents_browsers_are_kept_while_they_and_it_run`: the machine says nothing again, so what the hub keeps
  // and what an open window shows must go at the same events.
  it('keeps the browsers of an agent exactly as long as the hub does', () => {
    at = 0;
    const v = running();
    seen(v, 'b-1'); seen(v, 'b-1', { devtoolsPort: 9222 }); seen(v, 'b-2');
    expect(shown(v)).toEqual([['n1/a', 'b-1', 9222], ['n1/a', 'b-2', 0]]);
    ev(v, 'n2', 'browserGone', { agentId: 'a', browserId: 'b-1' });
    seen(v, 'b-3', { kind: 0 });
    expect(shown(v)).toHaveLength(2);
    ev(v, 'n1', 'browserGone', { agentId: 'a', browserId: 'b-1' });
    expect(shown(v)).toEqual([['n1/a', 'b-2', 0]]);
    // A lost link is no end: the machine will not say them again when it is back.
    ev(v, 'hub', 'nodeOffline', { nodeId: 'n1' });
    expect(shown(v)).toEqual([['n1/a', 'b-2', 0]]);
    ev(v, 'n1', 'agentExited', { agentId: 'a' });
    expect(shown(v)).toEqual([]);
    for (const [body, value] of [['agentStarted', { agentId: 'a', nodeId: 'n1' }], ['agentInterrupted', { agentId: 'a' }], ['nodeOnline', { nodeId: 'n1' }]] as const) {
      const w = running();
      seen(w, 'b-1'); seen(w, 'b-1', {}, 'n2');
      ev(w, 'n1', body, value);
      expect(shown(w), body).toEqual([['n2/a', 'b-1', 0]]);
    }
  });

  it('has the browsers that ran before the window opened, oldest first and never new', () => {
    // As the hub sends it: the agent's id is hub-wide in the browser too.
    const b = (id: string, extra: Record<string, unknown> = {}) => ({ agentId: 'n1/a', browserId: id, kind: 1, headed: true, ...extra });
    const v = fromSnapshot({ pos: 5, agents: [
      { agentId: 'n1/a', nodeId: 'n1', running: true, browsers: [b('b-9', { devtoolsPort: 9222, allowOrigins: '*' }), b('b-10'), b('b-11', { kind: 0 })] },
      { agentId: 'n2/a', nodeId: 'n2', running: true, browsers: [{ ...b('b-1'), agentId: 'n2/a' }] },
      { agentId: 'n1/c', nodeId: 'n1', running: true },
    ] } as never);
    expect(v.browsers?.map((x) => [x.node, x.agentId, x.browserId, x.allowOrigins, x.atMs])).toEqual([['n1', 'n1/a', 'b-9', '*', 1], ['n1', 'n1/a', 'b-10', '', 2], ['n2', 'n2/a', 'b-1', '', 1]]);
    // Its end, said live by the machine's own id, finds it.
    at = 5;
    ev(v, 'n1', 'browserGone', { agentId: 'a', browserId: 'b-9' });
    expect(shown(v).map((x) => x[1])).toEqual(['b-10', 'b-1']);
    expect(fromSnapshot({ pos: 1, agents: [{ agentId: 'n1/a', nodeId: 'n1' }] } as never).browsers).toBeUndefined();
  });
});
