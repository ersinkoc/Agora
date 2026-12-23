import { describe, expect, it } from 'vitest';
import { fromSnapshot, tiles } from './view';

// t-13780 (F519130): the hub's snapshot names only open terminals, so after a reload an ended terminal agent has none. It was drawn as an
// empty chat ("Nothing said yet. Tell it what to do below.") with its output gone.
const snap = (agents: object[], terminals: object[] = []) => fromSnapshot({ agents, terminals } as Parameters<typeof fromSnapshot>[0]);
const tile = (v: ReturnType<typeof fromSnapshot>, id: string, runs?: (node: string, kind: string) => 'terminal' | 'chat' | 'adapter' | undefined) =>
  tiles(v, undefined, undefined, runs).find((a) => a.id.endsWith(id));

describe('an ended agent after a reload (F519130)', () => {
  it('an ended Shell whose terminal is gone stays a terminal, and is marked as ended for its history', () => {
    const a = tile(snap([{ agentId: 'agent-1', nodeId: 'n1', kind: 'shell', running: false }]), 'agent-1');
    expect(a?.terminal).toBe(true);
    expect(a?.terminalEnded).toBe(true);
    expect(a?.surfaceUnknown).toBeUndefined();
  });

  it("a terminal kind as its machine reports it stays a terminal; a chat kind stays a chat", () => {
    const v = snap([{ agentId: 'agent-1', nodeId: 'n1', kind: 'claude', running: false }, { agentId: 'agent-2', nodeId: 'n1', kind: 'gemini-acp', running: false }]);
    const runs = (_node: string, kind: string) => (kind === 'claude' ? 'terminal' as const : 'chat' as const);
    expect(tile(v, 'agent-1', runs)?.terminal).toBe(true);
    expect(tile(v, 'agent-2', runs)?.terminal).toBe(false);
    // An ended chat agent keeps its conversation: never marked as an ended terminal.
    expect(tile(v, 'agent-2', runs)?.terminalEnded).toBeUndefined();
  });

  it('an ended agent the window cannot tell is never an empty chat: unknown, drawn with its history', () => {
    const a = tile(snap([{ agentId: 'agent-1', nodeId: 'n1', kind: 'mystery', running: false }]), 'agent-1');
    expect(a?.terminal).toBe(true);
    expect(a?.surfaceUnknown).toBe(true);
    expect(a?.terminalEnded).toBe(true);
  });

  it('a chat session (modes or models) makes an ended agent a chat', () => {
    const a = tile(snap([{ agentId: 'agent-1', nodeId: 'n1', kind: 'mystery', running: false, modes: [{ id: 'm', name: 'Mode' }] }]), 'agent-1');
    expect(a?.terminal).toBe(false);
  });

  it('as before: a running agent with an open terminal is a terminal; one without is a chat; neither is marked ended', () => {
    const v = snap([{ agentId: 'agent-1', nodeId: 'n1', kind: 'claude', running: true }, { agentId: 'agent-2', nodeId: 'n1', kind: 'claude', running: true }],
      [{ terminalId: 't1', nodeId: 'n1', agentId: 'agent-1' }]);
    expect(tile(v, 'agent-1')).toMatchObject({ terminal: true });
    expect(tile(v, 'agent-1')?.terminalEnded).toBeUndefined();
    expect(tile(v, 'agent-2')?.terminal).toBe(false);
  });
});
