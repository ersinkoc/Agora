import { describe, expect, it } from 'vitest';
import type { Flow } from './flow';
import { needsTextEdit, connect, edgeAt, freeId, insert, moveStep, remove, setEdge, setSlots, setStep, settle, type Edited } from './flowEdit';
import { readFlow } from './flowRead';
import { LEAD_DEV_REVIEW_TOML } from './flowTemplate';

const enc = new TextEncoder();
const read = (text: string): Flow => {
  const r = readFlow(enc.encode(text));
  if (!r.ok) throw new Error(JSON.stringify(r.error));
  return r.flow;
};
const ok = (e: Edited): Flow => {
  if (!e.ok) throw new Error(`refused: ${JSON.stringify(e.error)}`);
  return e.flow;
};
const ids = (f: Flow) => f.steps.map((s) => s.id);
const at = (f: Flow, id: string) => f.steps.findIndex((s) => s.id === id);

// 0 take, 1 give-developer, 2 wait-developer, 3 tests, 4 tests-passed, 5 give-reviewer, 6 wait-reviewer, 7 review, 8 tell-leader
const TEMPLATE = read(LEAD_DEV_REVIEW_TOML);

// A branch whose two ways meet again: `yes` and `no` can change places without changing what the flow does.
const FORK = read(`format = 1
name = "fork"

[[steps]]
id = "take"
kind = "take"
next = "c"

[[steps]]
id = "c"
kind = "check"
argv = ["true"]
next = "b"

[[steps]]
id = "b"
kind = "branch"
if_true = "yes"
if_false = "no"

[[steps]]
id = "yes"
kind = "message"
to = "leader"
text = "yes"
next = "end"

[[steps]]
id = "no"
kind = "message"
to = "person"
text = "no"
next = "end"

[[steps]]
id = "end"
kind = "move"
column = "doing"
next = "take"
`);

// t-6175: the visual editor's operations, each read back as the node reads it.
describe('flowEdit', () => {
  it('settles a flow as the node reads it, with its canonical text', () => {
    const s = settle(TEMPLATE);
    expect(s.ok && s.flow).toEqual(TEMPLATE);
  });

  it('moves a step only where nothing it does changes', () => {
    const swapped = ok(moveStep(FORK, at(FORK, 'no'), at(FORK, 'yes')));
    expect(ids(swapped)).toEqual(['take', 'c', 'b', 'no', 'yes', 'end']);
    const b = swapped.steps[2]!;
    expect(b.kind === 'branch' && [b.ifTrue.to, b.ifFalse.to]).toEqual([4, 3]);
    expect(ok(moveStep(FORK, 1, 1))).toEqual(FORK);
    // Above the step that goes to it: that edge would become a loop. Refused with the reading's own code, on the edge it names.
    expect(moveStep(TEMPLATE, 8, 7)).toEqual({ ok: false, error: { code: 'edge', at: 'review', key: 'next' } });
    // The loop back from the branch would become a forward edge.
    expect(moveStep(TEMPLATE, at(TEMPLATE, 'give-developer'), at(TEMPLATE, 'give-reviewer'))).toMatchObject({ ok: false, error: { code: 'edge' } });
  });

  it('points an edge elsewhere, keeping its note; a loop’s cap goes when it is no longer a loop', () => {
    const branch = at(TEMPLATE, 'tests-passed');
    const forward = ok(connect(TEMPLATE, branch, 'if_false', at(TEMPLATE, 'review')));
    expect(edgeAt(forward.steps[branch]!, 'if_false')).toEqual({ to: at(TEMPLATE, 'review'), note: 'The tests failed. Their output is below.', tail: true });
    const back = ok(connect(forward, branch, 'if_false', at(TEMPLATE, 'give-developer')));
    expect(edgeAt(back.steps[branch]!, 'if_false')).toEqual({ to: 1, note: 'The tests failed. Their output is below.', tail: true });
    // A tail stays only on a branch's edge.
    const tests = at(TEMPLATE, 'tests');
    const tailed = { ...TEMPLATE, steps: TEMPLATE.steps.map((s, i) => (i === tests && s.kind === 'check' ? { ...s, next: { ...s.next, tail: true } } : s)) };
    expect(edgeAt(ok(connect(tailed, tests, 'next', at(TEMPLATE, 'tests-passed'))).steps[tests]!, 'next')).toEqual({ to: 4 });
    // A check must go on to a branch.
    expect(connect(TEMPLATE, tests, 'next', at(TEMPLATE, 'review'))).toEqual({ ok: false, error: { code: 'branch', at: 'tests', key: 'next' } });
  });

  it('adds and removes a wait’s other ways, and refuses to remove a way a step needs', () => {
    const wait = at(TEMPLATE, 'wait-developer');
    const given = ok(connect(TEMPLATE, wait, 'given_back', at(TEMPLATE, 'give-developer')));
    expect(edgeAt(given.steps[wait]!, 'given_back')).toEqual({ to: 1 });
    const capped = ok(setEdge(given, wait, 'given_back', { max: 5, note: 'Try again' }));
    expect(edgeAt(capped.steps[wait]!, 'given_back')).toEqual({ to: 1, note: 'Try again', max: 5 });
    const out = ok(connect(capped, wait, 'given_back.exhausted', at(TEMPLATE, 'tell-leader')));
    expect(edgeAt(out.steps[wait]!, 'given_back.exhausted')).toEqual({ to: 8 });
    expect(edgeAt(ok(connect(out, wait, 'given_back.exhausted', undefined)).steps[wait]!, 'given_back')).toEqual({ to: 1, note: 'Try again', max: 5 });
    expect(edgeAt(ok(connect(out, wait, 'given_back', undefined)).steps[wait]!, 'given_back')).toBeUndefined();
    expect(connect(TEMPLATE, wait, 'next', undefined)).toEqual({ ok: false, error: { code: 'missing', at: 'wait-developer', key: 'next' } });
    // The way out of a loop cannot go back.
    expect(connect(capped, wait, 'given_back.exhausted', 0 + 1)).toEqual({ ok: false, error: { code: 'edge', at: 'wait-developer', key: 'given_back.exhausted' } });
  });

  it('sets a loop’s cap and note within the format’s limits, and clears them', () => {
    const branch = at(TEMPLATE, 'tests-passed');
    expect(edgeAt(ok(setEdge(TEMPLATE, branch, 'if_false', { max: 10 })).steps[branch]!, 'if_false')?.max).toBe(10);
    expect(edgeAt(ok(setEdge(TEMPLATE, branch, 'if_false', { max: undefined, note: undefined, tail: false })).steps[branch]!, 'if_false')).toEqual({ to: 1 });
    expect(setEdge(TEMPLATE, branch, 'if_false', { max: 11 })).toEqual({ ok: false, error: { code: 'invalid', at: 'tests-passed', key: 'if_false' } });
    expect(setEdge(TEMPLATE, branch, 'if_false', { note: '' })).toEqual({ ok: false, error: { code: 'invalid', at: 'tests-passed', key: 'if_false' } });
    // A forward edge takes no cap.
    expect(setEdge(TEMPLATE, branch, 'if_true', { max: 2 })).toEqual({ ok: false, error: { code: 'edge', at: 'tests-passed', key: 'if_true' } });
  });

  it('changes a step’s own fields; edges follow a renamed step', () => {
    const renamed = ok(setStep(TEMPLATE, at(TEMPLATE, 'tests'), { id: 'run-tests' }));
    expect(ids(renamed)[3]).toBe('run-tests');
    expect(settle(renamed).ok && (settle(renamed) as { text: string }).text).toContain('next = "run-tests"');
    expect(setStep(TEMPLATE, 3, { id: 'Run tests' })).toEqual({ ok: false, error: { code: 'invalid', at: '', key: 'id' } });
    expect(setStep(TEMPLATE, 3, { id: 'review' })).toEqual({ ok: false, error: { code: 'duplicate_id', at: 'review', key: 'id' } });
    expect(setStep(TEMPLATE, 1, { slot: 'nobody' } as never)).toEqual({ ok: false, error: { code: 'unknown_slot', at: 'give-developer', key: 'slot' } });
    const cmd = ok(setStep(TEMPLATE, 3, { argv: ['npm', 'test'] } as never)).steps[3]!;
    expect(cmd.kind === 'check' && cmd.argv).toEqual(['npm', 'test']);
    // Clearing a field: an optional one goes, one with a default gets it, a needed one is refused.
    expect(ok(setStep(TEMPLATE, 0, { label: 'Ready' } as never)).steps[0]).toMatchObject({ label: 'Ready' });
    expect(ok(setStep(ok(setStep(TEMPLATE, 0, { label: 'Ready' } as never)), 0, { label: undefined } as never)).steps[0]).not.toHaveProperty('label');
    expect(ok(setStep(ok(setStep(TEMPLATE, 3, { timeoutS: 30 } as never)), 3, { timeoutS: undefined } as never)).steps[3]).toMatchObject({ timeoutS: 600 });
    expect(setStep(TEMPLATE, 1, { slot: undefined } as never)).toEqual({ ok: false, error: { code: 'missing', at: 'give-developer', key: 'slot' } });
    expect(setStep(TEMPLATE, 8, { text: undefined } as never)).toEqual({ ok: false, error: { code: 'missing', at: 'tell-leader', key: 'text' } });
    // Edges are not fields: `connect` moves them.
    expect(ok(setStep(TEMPLATE, 0, { next: { to: 5 } } as never)).steps[0]).toMatchObject({ next: { to: 1 } });
    // The kind never changes this way.
    expect(ok(setStep(TEMPLATE, 3, { kind: 'move' } as never)).steps[3]!.kind).toBe('check');
    expect(ok(setSlots(TEMPLATE, ['developer', 'reviewer', 'tester'])).slots).toEqual(['developer', 'reviewer', 'tester']);
    expect(setSlots(TEMPLATE, ['developer'])).toMatchObject({ ok: false, error: { code: 'unknown_slot', at: 'give-reviewer' } });
  });

  it('inserts a step on an edge, right after its step, carrying the edge on', () => {
    const msg = ok(insert(TEMPLATE, 0, 'next', { kind: 'message', to: { leader: true }, text: 'Started' }));
    expect(ids(msg).slice(0, 3)).toEqual(['take', 'message', 'give-developer']);
    expect(edgeAt(msg.steps[1]!, 'next')).toEqual({ to: 2 });
    // On a loop: the new step takes the loop's cap and note on, the branch goes to it.
    const branch = at(TEMPLATE, 'tests-passed');
    const onLoop = ok(insert(TEMPLATE, branch, 'if_false', { kind: 'message', to: { person: true }, text: 'Failed' }));
    expect(edgeAt(onLoop.steps[branch]!, 'if_false')).toEqual({ to: branch + 1 });
    // The output tail stays with a branch's edge only.
    expect(edgeAt(onLoop.steps[branch + 1]!, 'next')).toEqual({ to: 1, note: 'The tests failed. Their output is below.', max: 3 });
    // A check comes with its branch, both ways going on where the edge went.
    const checked = ok(insert(TEMPLATE, at(TEMPLATE, 'wait-reviewer'), 'next', { kind: 'check', argv: ['make', 'lint'], dir: '.', timeoutS: 600, env: [] }));
    const c = at(checked, 'check');
    expect(ids(checked).slice(c, c + 3)).toEqual(['check', 'branch', 'review']);
    const b = checked.steps[c + 1]!;
    expect(b.kind === 'branch' && [b.ifTrue.to, b.ifFalse.to]).toEqual([c + 2, c + 2]);
    expect(freeId(TEMPLATE, 'review')).toBe('review-2');
    expect(freeId(TEMPLATE, 'move')).toBe('move');
  });

  it('removes a step, sending what went to it where it went', () => {
    const without = ok(remove(TEMPLATE, at(TEMPLATE, 'wait-reviewer')));
    expect(ids(without)).not.toContain('wait-reviewer');
    expect(edgeAt(without.steps[at(without, 'give-reviewer')]!, 'next')).toEqual({ to: at(without, 'review') });
    const first = ok(remove(TEMPLATE, 0));
    expect(ids(first)[0]).toBe('give-developer');
    expect(ok(remove({ ...TEMPLATE, steps: TEMPLATE.steps.slice(0, 1).map((s) => ({ ...s, next: { to: 0 } })) } as Flow, 0)).steps).toHaveLength(1);
    // Removing the branch a check needs is refused with the reading's reason.
    expect(remove(TEMPLATE, at(TEMPLATE, 'tests-passed'))).toMatchObject({ ok: false, error: { code: 'branch', at: 'tests' } });
    // Removing a loop's target when its onward is a take step strips max and exhausted so the flow stays valid.
    const loopFlow = read(`
format = 1
name = "loop-remove"
slots = ["dev"]
[[steps]]
id = "take"
kind = "take"
column = "todo"
next = "wait0"
[[steps]]
id = "wait0"
kind = "wait"
for = "reported"
next = "give"
given_back = "wait1"
[[steps]]
id = "give"
kind = "give"
slot = "dev"
next = "take"
[[steps]]
id = "wait1"
kind = "wait"
for = "reported"
next = "take"
given_back = { to = "give", max = 2, exhausted = "take" }
`);
    const removed = ok(remove(loopFlow, at(loopFlow, 'give')));
    const wait1 = removed.steps.find((s) => s.id === 'wait1');
    expect(wait1?.kind === 'wait' && wait1.givenBack).toEqual({ to: 0 });
  });
});

it('recognizes compact text whose visual rewrite would exceed 64 KiB before the first edit', () => {
  const compact = (count: number) => [
    'format=1', 'name="a"', '[[steps]]', 'id="t"', 'kind="take"', 'next="m0"',
    ...Array.from({ length: count }, (_, i) => [
      '[[steps]]', 'id="m' + i + '"', 'kind="message"', 'to="person"',
      'text="' + 'é'.repeat(512) + '"', 'next="' + (i + 1 === count ? 't' : 'm' + (i + 1)) + '"',
    ]).flat(), '',
  ].join('\n');
  expect(needsTextEdit(read(compact(60)))).toBe(true);
  expect(needsTextEdit(read(compact(59)))).toBe(false);
});
