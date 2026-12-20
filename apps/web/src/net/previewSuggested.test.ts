// ADR-0088 and its Amendment B: the window keeps one card per machine and port. The node's own notice has no note; it keeps the words
// the same agent gave for the port, whichever of the two came first.
import { describe, expect, it } from 'vitest';
import { applyEvent, emptyView } from './view';

const suggest = (v: ReturnType<typeof emptyView>, pos: number, agentId: string, port: number, note: string, producerId = 'mac') =>
  applyEvent(v, pos, { producerId, atMs: pos, body: 'previewSuggested', previewSuggested: { agentId, port, note } });

describe('a preview suggestion', () => {
  it('keeps one card per machine and port, with the agent words whichever came first', () => {
    const v = emptyView();
    // The node noticed the server, then the agent said it with a note.
    suggest(v, 1, 'agent-1', 5173, '');
    suggest(v, 2, 'agent-1', 5173, 'the web app');
    expect(v.previewSuggestions).toEqual([{ node: 'mac', agentId: 'mac/agent-1', port: 5173, note: 'the web app', atMs: 2 }]);
    // The node noticed it again later (the server started again): the agent's words stay.
    suggest(v, 3, 'agent-1', 5173, '');
    expect(v.previewSuggestions).toEqual([{ node: 'mac', agentId: 'mac/agent-1', port: 5173, note: 'the web app', atMs: 3 }]);
  });

  it("never gives one agent's words to another agent's card, nor across machines", () => {
    const v = emptyView();
    suggest(v, 1, 'agent-1', 3000, 'api');
    suggest(v, 2, 'agent-2', 3000, '');
    suggest(v, 3, 'agent-1', 3000, '', 'linux');
    expect(v.previewSuggestions).toEqual([
      { node: 'mac', agentId: 'mac/agent-2', port: 3000, note: '', atMs: 2 },
      { node: 'linux', agentId: 'linux/agent-1', port: 3000, note: '', atMs: 3 },
    ]);
  });
});

describe('a withdrawn preview suggestion', () => {
  const gone = (v: ReturnType<typeof emptyView>, pos: number, agentId: string, port: number, producerId = 'mac') =>
    applyEvent(v, pos, { producerId, atMs: pos, body: 'previewSuggestionGone', previewSuggestionGone: { agentId, port } });

  it("removes the card of that machine and port, and no other machine's or port's", () => {
    const v = emptyView();
    suggest(v, 1, 'agent-1', 5173, '');
    suggest(v, 2, 'agent-1', 3000, '');
    suggest(v, 3, 'agent-1', 5173, '', 'linux');
    gone(v, 4, 'agent-1', 5173);
    expect(v.previewSuggestions?.map((x) => `${x.node}:${x.port}`)).toEqual(['mac:3000', 'linux:5173']);
  });

  it('changes nothing when no card matches, and a card that came again after stays', () => {
    const v = emptyView();
    gone(v, 1, 'agent-1', 5173);
    expect(v.previewSuggestions).toBeUndefined();
    suggest(v, 2, 'agent-1', 5173, '');
    gone(v, 3, 'agent-1', 5173);
    suggest(v, 4, 'agent-1', 5173, '');
    expect(v.previewSuggestions?.map((x) => x.port)).toEqual([5173]);
  });
});
