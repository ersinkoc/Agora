import { describe, expect, it } from 'vitest';
import { applyBrowserGone, applyBrowserSeen, dropBrowsersOf, MAX_BROWSERS } from './browsers';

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

  it('go when their machine says so, and with their machine when it goes offline', () => {
    const list = applyBrowserSeen(applyBrowserSeen([], 'm', seen(), 1), 'm', seen({ browserId: 'b-2' }), 2);
    expect(applyBrowserGone(list, 'm', { agentId: 'a1', browserId: 'b-1' }).map((b) => b.browserId)).toEqual(['b-2']);
    // Another machine's end never takes this machine's browser.
    expect(applyBrowserGone(list, 'other', { agentId: 'a1', browserId: 'b-1' })).toHaveLength(2);
    expect(dropBrowsersOf(list, 'm')).toEqual([]);
  });

  it('are bounded', () => {
    let list = applyBrowserSeen([], 'm', seen(), 0);
    for (let i = 0; i < MAX_BROWSERS + 10; i++) list = applyBrowserSeen(list, 'm', seen({ browserId: `b-${i + 2}` }), i);
    expect(list).toHaveLength(MAX_BROWSERS);
    expect(list[list.length - 1]?.browserId).toBe(`b-${MAX_BROWSERS + 11}`);
  });
});

describe('the window\'s view', () => {
  it('keeps the browsers its machines say, drops one that ended, and forgets a machine that went offline', async () => {
    const { applyEvent, emptyView } = await import('./view');
    const v = emptyView();
    const body = (extra: Record<string, unknown> = {}) => ({ agentId: 'a1', browserId: 'b-1', kind: 1, headed: true, devtoolsPort: 0, ...extra });
    applyEvent(v, 1, { producerId: 'mac', atMs: 5, body: 'browserSeen', browserSeen: body() });
    applyEvent(v, 2, { producerId: 'mac', atMs: 6, body: 'browserSeen', browserSeen: body({ devtoolsPort: 9222 }) });
    applyEvent(v, 3, { producerId: 'mac', atMs: 7, body: 'browserSeen', browserSeen: body({ browserId: 'b-2' }) });
    applyEvent(v, 4, { producerId: 'linux', atMs: 8, body: 'browserSeen', browserSeen: body({ kind: 0 }) });
    expect(v.browsers?.map((b) => [b.agentId, b.browserId, b.devtoolsPort])).toEqual([['mac/a1', 'b-1', 9222], ['mac/a1', 'b-2', 0]]);
    applyEvent(v, 5, { producerId: 'mac', atMs: 9, body: 'browserGone', browserGone: { agentId: 'a1', browserId: 'b-1' } });
    expect(v.browsers?.map((b) => b.browserId)).toEqual(['b-2']);
    applyEvent(v, 6, { producerId: 'mac', atMs: 10, body: 'nodeOffline', nodeOffline: { nodeId: 'mac' } });
    expect(v.browsers).toEqual([]);
  });
});
