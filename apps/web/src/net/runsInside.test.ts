// ADR-0094 step 4: "Claude Code in Shell". The window keeps what its machine found running inside a Shell (`AgentRunsInside`, the
// snapshot's `runs_inside`) while the Shell runs, as the hub does, and names it by the machine's own name for that kind when it has it.
import { describe, expect, it } from 'vitest';
import { applyEvent, emptyView, fromSnapshot, insideKind, kindWords, tiles } from './view';

const started = (v: ReturnType<typeof emptyView>, pos: number) => applyEvent(v, pos, { producerId: 'n', body: 'agentStarted', agentStarted: { agentId: 'a', nodeId: 'n', kind: 'shell' } });

describe('what runs inside a Shell', () => {
  it('is kept while the Shell runs, as a plain kind id, and cleared with its process', () => {
    const v = emptyView();
    started(v, 1);
    let pos = 2;
    const inside = (kind: string) => applyEvent(v, pos++, { producerId: 'n', body: 'agentRunsInside', agentRunsInside: { agentId: 'a', kind } });
    expect(tiles(v)[0]).toMatchObject({ kind: 'shell' });
    expect(tiles(v)[0]?.hostKind).toBeUndefined();
    inside('claude-code');
    expect(tiles(v)[0]?.runsInside).toEqual({ kind: 'claude-code', name: 'Claude Code' });
    // Shown as that agent while it runs: its kind and a name made from it, in the Shell's own colour; the Shell's kind is kept apart.
    const shown = tiles(v)[0];
    expect(shown?.kind).toBe('claude-code');
    expect(shown?.hostKind).toBe('shell');
    expect(shown?.name.startsWith('claude-code · ')).toBe(true);
    // Not a plain kind id: left out, the mark stays.
    for (const bad of ['Claude', 'claude code', 'x\u001b[31m', 'k'.repeat(65)]) {
      inside(bad);
      expect(tiles(v)[0]?.runsInside?.kind, bad).toBe('claude-code');
    }
    inside(''); // the program ended
    expect(tiles(v)[0]?.runsInside).toBeUndefined();
    expect(tiles(v)[0]).toMatchObject({ kind: 'shell' });
    expect(tiles(v)[0]?.name.startsWith('shell · ')).toBe(true);
    inside('codex');
    started(v, pos++); // a new process starts with none
    expect(tiles(v)[0]?.runsInside).toBeUndefined();
    inside('codex');
    applyEvent(v, pos++, { producerId: 'n', body: 'agentExited', agentExited: { agentId: 'a', exitCode: 0 } });
    expect(tiles(v)[0]?.runsInside).toBeUndefined();
    inside('codex'); // an ended Shell runs nothing
    expect(tiles(v)[0]?.runsInside).toBeUndefined();
    started(v, pos++);
    inside('codex');
    applyEvent(v, pos++, { producerId: 'n', body: 'nodeOnline', nodeOnline: { nodeId: 'n' } });
    expect(tiles(v)[0]?.runsInside).toBeUndefined();
  });

  it('comes from a snapshot for a running Shell only, and takes the machine’s name for the kind when the window has it', () => {
    const s = fromSnapshot({ agents: [
      { agentId: 'n/a', nodeId: 'n', kind: 'shell', running: true, runsInside: 'claude-code' },
      { agentId: 'n/b', nodeId: 'n', kind: 'shell', running: false, runsInside: 'codex' },
      { agentId: 'n/c', nodeId: 'n', kind: 'shell', running: true, runsInside: 'Not A Kind' },
    ] });
    const byId = new Map(tiles(s, (node, kind) => (node === 'n' && kind === 'claude-code' ? 'Claude Code (beta)' : undefined)).map((t) => [t.id, t]));
    expect(byId.get('n/a')?.runsInside).toEqual({ kind: 'claude-code', name: 'Claude Code (beta)' });
    expect(byId.get('n/b')?.runsInside).toBeUndefined();
    expect(byId.get('n/c')?.runsInside).toBeUndefined();
  });

  // F518971: it read "Idle" as a new run and "Unknown" once its machine restarted and said the state it does not know.
  it('leaves a plain Shell without a known state idle, before and after its machine restarted', () => {
    const agent = (agentId: string, more: object) => ({ agentId, nodeId: 'n', kind: 'shell', running: true, state: 0, ...more });
    const s = fromSnapshot({ agents: [agent('n/a', {}), agent('n/b', { runsInside: 'codex' }), agent('n/c', { kind: 'codex' }), agent('n/d', { state: 1 }), agent('n/e', { running: false })] });
    expect(Object.fromEntries(tiles(s).map((x) => [x.id, x.state]))).toEqual({ 'n/a': 'idle', 'n/b': 'unknown', 'n/c': 'unknown', 'n/d': 'working', 'n/e': 'finished' });
  });

  it('checks kind ids and words them', () => {
    expect(insideKind('registry-qwen-code')).toBe(true);
    expect(insideKind('')).toBe(false);
    expect(insideKind('a/b')).toBe(false);
    expect(kindWords('claude-code')).toBe('Claude Code');
    expect(kindWords('opencode_acp')).toBe('Opencode Acp');
    expect(kindWords('codex')).toBe('Codex');
  });
});
