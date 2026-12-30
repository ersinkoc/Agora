import { expect, it } from 'vitest';
import { runPhrase, type Flow } from './flow';
import { checksByHolder } from './flowCheckHolders';
import { giveAfterAccept, moveAfterGive } from './flowPaths';
import { readFlow } from './flowRead';
import { writeFlow } from './flowWrite';

const checked = (flow: Flow): Flow => {
  const read = readFlow(new TextEncoder().encode(writeFlow(flow)));
  expect(read.ok).toBe(true);
  if (!read.ok) throw new Error(read.error.code);
  return read.flow;
};
const check = (id: string, to: number) => ({ id, kind: 'check' as const, argv: ['true'], dir: '.', timeoutS: 600, env: [], next: { to } });

it('names the holder of a wait by the paths into it, rather than a different branch’s last Give in the file', () => {
  const flow = checked({ name: 'paths', slots: ['alpha', 'beta'], steps: [
    { id: 'take', kind: 'take', column: 'todo', next: { to: 1 } },
    { id: 'alpha', kind: 'give', slot: 'alpha', next: { to: 2 } }, check('check', 3),
    { id: 'branch', kind: 'branch', ifTrue: { to: 4 }, ifFalse: { to: 5 } },
    { id: 'message', kind: 'message', to: { leader: true }, text: 'Ready', next: { to: 6 } },
    { id: 'beta', kind: 'give', slot: 'beta', next: { to: 0 } },
    { id: 'wait', kind: 'wait', on: 'reported', next: { to: 0 } },
  ] });
  expect(runPhrase(flow, { name: flow.name, sha: 'ab', stepId: 'wait', loopCount: 0, state: 'waiting' }).text).toBe('With Alpha');
  // Both branches can now reach Wait: without the executed path, neither part may be claimed as the holder.
  const beta = flow.steps[5]!;
  if (beta.kind !== 'give') throw new Error('give fixture');
  beta.next = { to: 6 };
  const joined = checked(flow);
  expect(runPhrase(joined, { name: joined.name, sha: 'ab', stepId: 'wait', loopCount: 0, state: 'waiting' }).text).toBe('Waiting');
});

it('warns about check permissions after a second Take starts a new card', () => {
  const flow = checked({ name: 'two-takes', slots: ['alpha', 'beta'], steps: [
    { id: 'take-a', kind: 'take', column: 'todo', next: { to: 1 } },
    { id: 'alpha', kind: 'give', slot: 'alpha', next: { to: 2 } }, check('check-a', 3),
    { id: 'branch-a', kind: 'branch', ifTrue: { to: 4 }, ifFalse: { to: 0 } },
    { id: 'take-b', kind: 'take', column: 'todo', label: 'b', next: { to: 5 } },
    { id: 'beta', kind: 'give', slot: 'beta', next: { to: 6 } }, check('check-b', 7),
    { id: 'branch-b', kind: 'branch', ifTrue: { to: 0 }, ifFalse: { to: 4 } },
  ] });
  expect([...checksByHolder(flow)]).toEqual([['alpha', [3]], ['beta', [7]]]);
});

// person_table.rs has this flow too: the window and the board refuse the same ones (t-17137).
it('finds a give after the Accept also where a loop drawn there is used up', () => {
  const flow = checked({ name: 'f', slots: ['d'], steps: [
    { id: 'take', kind: 'take', column: 'todo', next: { to: 1 } },
    { id: 'msg', kind: 'message', to: { leader: true }, text: 'x', next: { to: 2 } },
    { id: 'ask', kind: 'ask', on: 'review', next: { to: 1, max: 1, exhausted: { to: 3 } } },
    { id: 'give', kind: 'give', slot: 'd', next: { to: 0 } },
  ] });
  expect(giveAfterAccept(flow)).toBe(3);
});

// person_table.rs has these flows too (t-17325).
it('finds a move right behind a give, also past a message and where the way back is used up, and none behind a wait', () => {
  const take = { id: 'take', kind: 'take' as const, column: 'todo' as const, next: { to: 1 } };
  const give = (id: string, next: { to: number; max?: number; exhausted?: { to: number } }) => ({ id, kind: 'give' as const, slot: 'd', next });
  const aside = { id: 'aside', kind: 'move' as const, column: 'blocked' as const, next: { to: 0 } };
  const wait = (to: number) => ({ id: 'wait', kind: 'wait' as const, on: 'reported' as const, next: { to } });
  const say = { id: 'say', kind: 'message' as const, to: { leader: true as const }, text: 'x', next: { to: 3 } };
  const at = (...steps: Flow['steps']) => moveAfterGive(checked({ name: 'f', slots: ['d'], steps: [take, ...steps] }));
  expect(at(give('give', { to: 2 }), aside)).toBe(2);
  expect(at(give('give', { to: 2 }), say, aside)).toBe(3);
  expect(at(give('give', { to: 2 }), wait(3), give('again', { to: 1, max: 1, exhausted: { to: 4 } }), aside)).toBe(4);
  expect(at(give('give', { to: 2 }), wait(3), aside)).toBeUndefined();
});
