import { describe, expect, it } from 'vitest';
import { applyTeamStatementRefused, keepRefusedBy, refusedByMachines, refusedOnMachine, resetKeptCommand, type TeamRefusals } from './teamRefused';

describe('a machine that refuses the hub\'s team (ADR-0174)', () => {
  it('takes the shared team\'s refusing machines from the snapshot, whole, and leaves a machine\'s own board alone', () => {
    const map: TeamRefusals = new Map();
    keepRefusedBy(map, { projectId: 'p', refusedBy: [{ nodeId: 'laptop', keptVersion: 9, hubVersion: 7, sinceMs: 100 }, { nodeId: 'old', hubVersion: 7 }] });
    expect(refusedByMachines(map, 'p')).toEqual([
      { projectId: 'p', node: 'laptop', kept: '9', hub: '7', sinceMs: 100 },
      { projectId: 'p', node: 'old', kept: '0', hub: '7', sinceMs: 0 },
    ]);
    keepRefusedBy(map, { projectId: 'q', localBoardNodeId: 'desk', refusedBy: [{ nodeId: 'x', keptVersion: 1, hubVersion: 1 }] });
    expect(map.has('q')).toBe(false);
    // A later snapshot with none clears it.
    keepRefusedBy(map, { projectId: 'p' });
    expect(map.size).toBe(0);
  });

  it('follows the hub\'s events: a refusal, the same again keeps its time, a new pair replaces it, and cleared removes it', () => {
    const map: TeamRefusals = new Map();
    applyTeamStatementRefused(map, 'hub', { projectId: 'p', nodeId: 'laptop', keptVersion: 9, hubVersion: 7 }, 100);
    applyTeamStatementRefused(map, 'hub', { projectId: 'p', nodeId: 'laptop', keptVersion: 9, hubVersion: 7 }, 200);
    expect(refusedOnMachine(map, 'laptop')).toEqual([{ projectId: 'p', node: 'laptop', kept: '9', hub: '7', sinceMs: 100 }]);
    applyTeamStatementRefused(map, 'hub', { projectId: 'p', nodeId: 'laptop', keptVersion: 9, hubVersion: 8 }, 300);
    expect(refusedOnMachine(map, 'laptop')[0]).toMatchObject({ hub: '8', sinceMs: 300 });
    // Only the hub writes it.
    applyTeamStatementRefused(map, 'laptop', { projectId: 'p', nodeId: 'laptop', cleared: true }, 400);
    expect(refusedOnMachine(map, 'laptop')).toHaveLength(1);
    applyTeamStatementRefused(map, 'hub', { projectId: 'p', nodeId: 'laptop', keptVersion: 9, hubVersion: 8, cleared: true }, 500);
    expect(refusedOnMachine(map, 'laptop')).toEqual([]);
    expect(map.size).toBe(0);
  });

  it('finds a project by any spelling the hub folds alike', () => {
    const map: TeamRefusals = new Map();
    applyTeamStatementRefused(map, 'hub', { projectId: 'github.com/acme/shop#9f1c2d', nodeId: 'n', keptVersion: 2, hubVersion: 1 }, 1);
    expect(refusedByMachines(map, 'github.com/Acme/Shop.git#9f1c2d')).toHaveLength(1);
    keepRefusedBy(map, { projectId: 'github.com/ACME/shop#9f1c2d' });
    expect(map.size).toBe(0);
  });

  it('keeps versions above 2^53 exact, and names the command with the project id as given', () => {
    const map: TeamRefusals = new Map();
    applyTeamStatementRefused(map, 'hub', { projectId: 'p', nodeId: 'n', keptVersion: { toString: () => '18446744073709551615' } as never, hubVersion: 3 }, 1);
    expect(refusedOnMachine(map, 'n')[0]?.kept).toBe('18446744073709551615');
    expect(resetKeptCommand('github.com/acme/shop')).toBe('agora team reset-kept github.com/acme/shop');
  });
});
