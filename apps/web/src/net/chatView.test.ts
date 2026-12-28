import { describe, expect, it } from 'vitest';
import type { ChatLine } from './chat';
import { asksUnderHeader, atOf, foldReads, planBars, groupTurns, initial, pairDiffs, pathParts, planProgress, stepColour } from './chatView';
import { transcript } from './transcript';
import { preciseDuration } from './time';

const line = (id: number, kind: ChatLine['kind'], role: ChatLine['role'] = 'agent', atMs = 0): ChatLine => ({ id, atMs, role, kind, text: kind === 'tool' ? '{"tool":"execute","arguments":{}}' : 'x', path: '' });

describe('turns', () => {
  it('puts an agent\'s replies, steps, plan, diff and notice in one turn, and ends it at a person', () => {
    const lines = [line(1, 'text', 'user', 1000), line(2, 'text'), line(3, 'tool'), line(4, 'plan'), line(5, 'diff'), line(6, 'notice'), line(7, 'text', 'user'), line(8, 'text')];
    const rows = groupTurns(transcript(lines));
    expect(rows.map((r) => r.kind)).toEqual(['date', 'user', 'turn', 'user', 'turn']);
    const first = rows[2];
    expect(first?.kind === 'turn' && first.items.map((i) => i.kind)).toEqual(['reply', 'steps', 'plan', 'diff', 'notice']);
  });
  it('ends a turn at a new day', () => {
    const day = 86_400_000;
    const rows = groupTurns(transcript([line(1, 'text', 'agent', 1_700_000_000_000), line(2, 'text', 'agent', 1_700_000_000_000 + 2 * day)]));
    expect(rows.map((r) => r.kind)).toEqual(['date', 'turn', 'date', 'turn']);
  });
  it('dates the turn by its first entry that has a time', () => {
    const turn = groupTurns(transcript([line(1, 'text', 'agent', 5000), line(2, 'tool', 'agent', 6000)])).find((r) => r.kind === 'turn');
    expect(turn?.kind === 'turn' && turn.atMs).toBe(5000);
    expect(atOf({ kind: 'reply', id: 'r', text: '', atMs: 7 })).toBe(7);
    expect(atOf({ kind: 'steps', id: 's', lines: [line(1, 'tool'), line(2, 'tool', 'agent', 9)] })).toBe(9);
    expect(groupTurns([{ kind: 'steps', id: 's', lines: [line(1, 'tool')] }, { kind: 'reply', id: 'r', text: '', atMs: 4 }]).map((r) => r.kind === 'turn' && r.atMs)).toEqual([4]);
  });
});

describe('step colour (ADR-0138)', () => {
  it('names the kind: reads and fetches blue, searches violet, changes amber, commands green, the rest grey', () => {
    expect(['read', 'fetch', 'search', 'edit', 'delete', 'move', 'run', 'think', 'other'].map((a) => stepColour(a as Parameters<typeof stepColour>[0])))
      .toEqual(['read', 'read', 'search', 'edit', 'edit', 'edit', 'run', 'plain', 'plain']);
  });
  it("is the red for a call that failed, whatever its kind, and the kind's for every other status", () => {
    expect(stepColour('read', 'failed')).toBe('failed');
    expect(stepColour('think', 'failed')).toBe('failed');
    expect(stepColour('run', 'in_progress')).toBe('run');
    expect(stepColour('edit', 'completed')).toBe('edit');
  });
});

describe('folded reads (ADR-0138)', () => {
  type S = { id: number; action: 'read' | 'edit' | 'run'; line: { status?: 'completed' | 'failed' | 'in_progress' | 'pending' }; diff?: unknown };
  const s = (id: number, action: S['action'], status?: S['line']['status'], diff?: unknown): S => ({ id, action, line: { status }, diff });
  const shape = (items: S[]) => foldReads(items).map((r) => (r.kind === 'one' ? r.item.id : r.items.map((i) => i.id)));
  it('folds two or more finished reads in a row, keeps a single read and everything else as it is', () => {
    expect(shape([s(1, 'read', 'completed'), s(2, 'read', 'completed'), s(3, 'read', 'completed'), s(4, 'edit', 'completed'), s(5, 'read', 'completed'), s(6, 'run')])).toEqual([[1, 2, 3], 4, 5, 6]);
  });
  it('folds reads from a node that sends no status', () => {
    expect(shape([s(1, 'read'), s(2, 'read')])).toEqual([[1, 2]]);
  });
  it('never hides a read that failed, runs, waits or carries a diff: it breaks the run and keeps its row', () => {
    expect(shape([s(1, 'read', 'completed'), s(2, 'read', 'failed'), s(3, 'read', 'completed')])).toEqual([1, 2, 3]);
    expect(shape([s(1, 'read', 'completed'), s(2, 'read', 'completed'), s(3, 'read', 'in_progress'), s(4, 'read', 'pending')])).toEqual([[1, 2], 3, 4]);
    expect(shape([s(1, 'read', 'completed'), s(2, 'read', 'completed', {}), s(3, 'read', 'completed')])).toEqual([1, 2, 3]);
  });
  it('keeps the calls in order and loses none', () => {
    const items = [s(1, 'read'), s(2, 'read'), s(3, 'run'), s(4, 'read'), s(5, 'read'), s(6, 'read', 'failed')];
    expect(foldReads(items).flatMap((r) => (r.kind === 'one' ? [r.item] : r.items))).toEqual(items);
  });
});

describe('path parts', () => {
  it('splits a folder from a file name on either slash', () => {
    expect(pathParts('packages/core/src/store.ts')).toEqual({ dir: 'packages/core/src/', base: 'store.ts' });
    expect(pathParts('C:\\work\\a.rs')).toEqual({ dir: 'C:\\work\\', base: 'a.rs' });
    expect(pathParts('README.md')).toEqual({ dir: '', base: 'README.md' });
  });
});

describe('plan progress', () => {
  it('is absent while no step has a status (today\'s data), never zero of N', () => {
    expect(planProgress([undefined, undefined])).toBeUndefined();
    expect(planProgress([])).toBeUndefined();
  });
  it('counts completed steps once statuses exist', () => {
    expect(planProgress(['completed', 'completed', 'in_progress', 'pending'])).toEqual({ done: 2, total: 4, percent: 50 });
  });
});

describe('an edit and its diff', () => {
  const edit = (id: number, path: string): ChatLine => ({ id, atMs: 0, role: 'agent', kind: 'tool', text: JSON.stringify({ tool: 'Edit', arguments: { file_path: path, old_string: 'a', new_string: 'b' } }), path: '' });
  const diff = (id: number, path: string): ChatLine => ({ id, atMs: 0, role: 'agent', kind: 'diff', text: '@@ -1 +1 @@\n-a\n+b\n', path });
  const turn = (lines: ChatLine[]) => groupTurns(transcript(lines)).flatMap((r) => (r.kind === 'turn' ? r.items : []));
  it('opens the diff inside the step of the same file, even when the step names an absolute path', () => {
    const { items, attached } = pairDiffs(turn([edit(1, '/home/a/src/x.rs'), edit(2, 'src/y.rs'), diff(3, 'src/x.rs')]));
    expect(items.map((i) => i.kind)).toEqual(['steps']);
    expect(attached.get(1)?.id).toBe(3);
    expect(attached.has(2)).toBe(false);
  });
  it('leaves a diff nobody asked for as its own item, and never gives one step two diffs', () => {
    const { items, attached } = pairDiffs(turn([edit(1, 'src/x.rs'), diff(2, 'src/z.rs'), diff(3, 'src/x.rs'), diff(4, 'src/x.rs')]));
    expect(items.filter((i) => i.kind === 'diff')).toHaveLength(2);
    expect(attached.get(1)?.id).toBe(3);
  });
});

describe('pairing in order and by path', () => {
  const edit = (id: number, path: string): ChatLine => ({ id, atMs: 0, role: 'agent', kind: 'tool', text: JSON.stringify({ tool: 'Edit', arguments: { file_path: path, old_string: 'a', new_string: 'b' } }), path: '' });
  const diff = (id: number, path: string): ChatLine => ({ id, atMs: 0, role: 'agent', kind: 'diff', text: '@@ -1 +1 @@\n-a\n+b\n', path });
  const turn = (lines: ChatLine[]) => groupTurns(transcript(lines)).flatMap((r) => (r.kind === 'turn' ? r.items : []));
  it('gives two edits of one file their diffs in order', () => {
    const { attached } = pairDiffs(turn([edit(1, 'a.ts'), edit(2, 'a.ts'), diff(3, 'a.ts'), diff(4, 'a.ts')]));
    expect(attached.get(1)?.id).toBe(3);
    expect(attached.get(2)?.id).toBe(4);
  });
  it('matches a bare name only to that exact path', () => {
    expect(pairDiffs(turn([edit(1, 'x.rs'), diff(2, 'other/dir/x.rs')])).attached.size).toBe(0);
    expect(pairDiffs(turn([edit(1, 'other/dir/x.rs'), diff(2, 'x.rs')])).attached.size).toBe(0);
    expect(pairDiffs(turn([edit(1, 'x.rs'), diff(2, 'x.rs')])).attached.size).toBe(1);
    expect(pairDiffs(turn([edit(1, '/home/a/src/x.rs'), diff(2, 'src/x.rs')])).attached.size).toBe(1);
  });
});

describe('where a request is drawn', () => {
  it('pins it above a live chat agent\'s composer and under the header for every other agent, closed chat agents included', () => {
    expect(asksUnderHeader({ terminal: false })).toBe(false);
    expect(asksUnderHeader({ terminal: false, closed: true })).toBe(true);
    expect(asksUnderHeader({})).toBe(true);
    expect(asksUnderHeader({ terminal: true, closed: true })).toBe(true);
  });
});

describe('small helpers', () => {
  it('takes the first letter of a name for the avatar', () => {
    expect(initial('claude · amber')).toBe('C');
    expect(initial('  ')).toBe('?');
  });
  it('writes a short duration with one decimal under ten seconds', () => {
    expect(preciseDuration(4100)).toBe('4.1 s');
    expect(preciseDuration(600)).toBe('0.6 s');
    expect(preciseDuration(0)).toBe('0.0 s');
    expect(preciseDuration(12_000)).toBe('12 s');
    expect(preciseDuration(125_000)).toBe('2 min 5 s');
  });
});

describe('the plan strip\'s bars', () => {
  it('draws a bar per step up to twelve, and a longer plan never looks begun or finished before it is', () => {
    expect(planBars(2, 4)).toEqual(['done', 'done', 'now', 'rest']);
    expect(planBars(4, 4)).toEqual(['done', 'done', 'done', 'done']);
    expect(planBars(0, 0)).toEqual([]);
    expect(planBars(1, 30)).toEqual(['now', ...Array<string>(11).fill('rest')]);
    expect(planBars(29, 30)).toEqual([...Array<string>(11).fill('done'), 'now']);
  });
});
