// t-4479 (the round 5 close audit, demo only): a task held in the demo shows its holder in the demo agent's own state, as the real view
// takes the owner's (net/view.ts), so the Board never says Working for an agent that waits for you.
import { describe, expect, it } from 'vitest';
import { demoAgents, demoBoards } from './fixtures';

describe("the demo's task holders", () => {
  it('take the state of the demo agent that holds the task', () => {
    const held = demoBoards.flatMap((b) => b.tasks).filter((x) => x.ownerId);
    expect(held.length).toBeGreaterThan(0);
    for (const x of held) expect(x.ownerState).toBe(demoAgents.find((a) => a.id === x.ownerId)?.state);
    expect(new Set(held.map((x) => x.ownerState)).size).toBeGreaterThan(1);
  });
});
