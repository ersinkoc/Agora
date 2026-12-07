// t-3741: a person's Team chat message is the hub's record (`PersonMessagePosted`), one row from the person to an agent or to everyone in
// the project, live and from the snapshot alike. Another producer's copy of that event is not believed.
import { describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { applyEvent, fromSnapshot, messageFor, recentMessages, TEAM_CHANNEL } from './view';

const v1 = agora.v1;
const agents = [{ agentId: 'a/x', nodeId: 'a', kind: 'claude', running: true }];
const person = (over: Partial<agora.v1.PersonMessagePosted.$Properties> = {}) =>
  ({ messageId: 'tc-1', projectId: 'p1', personId: 'u-2', personName: 'Deniz', toAgentId: '', body: 'stand-up at ten', deliveredTo: 2, ...over });

describe('a person\'s message in Team chat (t-3741)', () => {
  it('shows a channel post from the hub once, from the person, to everyone', () => {
    const v = fromSnapshot({ pos: 1, agents });
    applyEvent(v, 2, v1.Event.create({ producerId: 'hub', seq: 2, atMs: 2000, personMessagePosted: person() }));
    applyEvent(v, 3, v1.Event.create({ producerId: 'hub', seq: 3, atMs: 2000, personMessagePosted: person() }));
    const rows = recentMessages(v);
    expect(rows).toHaveLength(1);
    expect(rows[0]).toMatchObject({ from: 'Deniz', to: TEAM_CHANNEL, body: 'stand-up at ten', atMs: 2000, crossMachine: false,
      person: { messageId: 'tc-1', personId: 'u-2', name: 'Deniz', delivered: 2 } });
    expect(rows[0]?.toId).toBeUndefined();
    expect(rows[0]?.fromId).toBeUndefined();
  });

  it('is for each agent of its project this window lists, as an agent\'s unread chip counts it, and names the project', () => {
    const v = fromSnapshot({
      pos: 1,
      workspaces: [{ workspaceId: 'a/w1', nodeId: 'a', projectId: 'github.com/o/shop#1', path: '/repos/shop', gitRoot: '/repos/shop' },
        { workspaceId: 'a/w2', nodeId: 'a', projectId: 'other', path: '/repos/blog', gitRoot: '/repos/blog' }],
      agents: [{ agentId: 'a/x', nodeId: 'a', kind: 'claude', running: true }, { agentId: 'a/y', nodeId: 'a', kind: 'claude', running: true }],
      agentWorkspaces: [{ agentId: 'a/x', workspaceId: 'a/w1' }, { agentId: 'a/y', workspaceId: 'a/w2' }],
    });
    // The hub records the folded id; the machine's may keep its case.
    applyEvent(v, 2, v1.Event.create({ producerId: 'hub', seq: 2, atMs: 2000, personMessagePosted: person({ projectId: 'github.com/O/Shop.git#1' }) }));
    const [row] = recentMessages(v);
    expect([messageFor(row!, 'a/x'), messageFor(row!, 'a/y')]).toEqual([true, false]);
    expect(row?.person?.project).toBe('shop');
  });

  it('names the agent a direct post went to, and keeps its id for the agent\'s own view', () => {
    const v = fromSnapshot({ pos: 1, agents });
    applyEvent(v, 2, v1.Event.create({ producerId: 'hub', seq: 2, atMs: 2000, personMessagePosted: person({ toAgentId: 'a/x', deliveredTo: 0 }) }));
    const [row] = recentMessages(v);
    expect(row).toMatchObject({ toId: 'a/x', person: { delivered: 0 } });
    expect(row?.to).not.toBe(TEAM_CHANNEL);
  });

  it('does not believe the event from a machine', () => {
    const v = fromSnapshot({ pos: 1, agents });
    applyEvent(v, 2, v1.Event.create({ producerId: 'a', seq: 2, atMs: 2000, personMessagePosted: person() }));
    expect(recentMessages(v)).toEqual([]);
  });

  it('folds the snapshot\'s recent person messages, and the live copy of one adds nothing', () => {
    const v = fromSnapshot({ pos: 9, agents, recentMessages: [
      { pos: 4, event: { producerId: 'hub', seq: 4, atMs: 1004, personMessagePosted: person() } },
      { pos: 5, event: { producerId: 'a', seq: 5, atMs: 1005, personMessagePosted: person({ messageId: 'tc-forged' }) } },
    ] });
    applyEvent(v, 10, v1.Event.create({ producerId: 'hub', seq: 10, atMs: 1010, personMessagePosted: person() }));
    expect(recentMessages(v).map((m) => m.person?.messageId)).toEqual(['tc-1']);
  });
});
