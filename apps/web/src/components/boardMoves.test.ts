import { describe, expect, it } from 'vitest';
import type { ColumnId } from './boardColumns';
import { dropFor, type BoardMove, type BoardMoveRights } from './boardMoves';

const columns: ColumnId[] = ['backlog', 'todo', 'doing', 'review', 'blocked', 'done'];
const rights: BoardMoveRights = { place: true, give: true, 'take-back': true, return: true, accept: true, stage: true, reopen: true };
// ADR-0163's table, row by row: to Backlog, To do, Doing, Review, Blocked, Done.
const cases: [ColumnId, (BoardMove | undefined)[]][] = [
  ['backlog', ['place', 'stage', 'give', undefined, undefined, undefined]],
  ['todo', ['stage', 'place', 'give', undefined, undefined, undefined]],
  ['doing', ['take-back', 'take-back', undefined, undefined, undefined, undefined]],
  ['review', ['return', 'return', undefined, undefined, undefined, 'accept']],
  ['blocked', [undefined, 'stage', undefined, undefined, undefined, undefined]],
  ['done', ['reopen', 'reopen', undefined, undefined, undefined, undefined]],
];

describe('board moves (ADR-0163)', () => {
  it.each(cases)('offers only the table\'s moves from %s', (from, expected) => {
    expect(columns.map(column => dropFor(from, column, rights))).toEqual(expected);
  });

  it.each(cases)('refuses every move from %s without rights', (from) => {
    expect(columns.every(column => dropFor(from, column, {}) === undefined)).toBe(true);
  });

  it('keeps rights independent', () => {
    expect(dropFor('review', 'done', { return: true })).toBeUndefined();
    expect(dropFor('review', 'backlog', { return: true })).toBe('return');
    expect(dropFor('backlog', 'backlog', { give: true })).toBeUndefined();
    expect(dropFor('done', 'backlog', { reopen: true })).toBe('reopen');
  });

  it('moves a waiting task only to the stage it does not have', () => {
    expect(dropFor('blocked', 'backlog', rights, 'todo')).toBe('stage');
    expect(dropFor('blocked', 'todo', rights, 'todo')).toBeUndefined();
  });

  it('ends in To do only with the right to set the stage', () => {
    const noStage = { ...rights, stage: false };
    expect(['doing', 'review', 'done'].map(from => dropFor(from as ColumnId, 'todo', noStage))).toEqual([undefined, undefined, undefined]);
    expect(dropFor('doing', 'backlog', noStage)).toBe('take-back');
    expect(dropFor('done', 'backlog', noStage)).toBe('reopen');
  });
});
