import { describe, expect, it } from 'vitest';
import type { ColumnId } from './boardColumns';
import { dropFor, type BoardMove, type BoardMoveRights } from './boardMoves';

const columns: ColumnId[] = ['backlog', 'todo', 'doing', 'review', 'blocked', 'done'];
const rights: BoardMoveRights = { place: true, give: true, 'take-back': true, return: true, accept: true, stage: true, reopen: true, 'mark-done': true, 'send-to-review': true };
// ADR-0163's table, row by row: to Backlog, To do, Doing, Review, Blocked, Done.
const cases: [ColumnId, (BoardMove | undefined)[]][] = [
  ['backlog', ['place', 'stage', 'give', 'send-to-review', undefined, 'mark-done']],
  ['todo', ['stage', 'place', 'give', 'send-to-review', undefined, 'mark-done']],
  ['doing', ['take-back', 'take-back', undefined, 'send-to-review', undefined, 'mark-done']],
  ['review', ['return', 'return', undefined, undefined, undefined, 'accept']],
  ['blocked', [undefined, 'stage', undefined, 'send-to-review', undefined, 'mark-done']],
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

  it('marks done or sends to review only with those rights, and from Review only Accept makes a task done (Amendment A)', () => {
    expect(dropFor('doing', 'done', { 'mark-done': true })).toBe('mark-done');
    expect(dropFor('doing', 'review', { 'mark-done': true })).toBeUndefined();
    expect(dropFor('todo', 'review', { 'send-to-review': true })).toBe('send-to-review');
    expect(dropFor('review', 'done', { 'mark-done': true })).toBeUndefined();
    expect(dropFor('done', 'review', rights)).toBeUndefined();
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
