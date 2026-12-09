import { describe, expect, it } from 'vitest';
import type { BoardTaskModel } from '../net/view';
import type { ColumnId } from './boardColumns';
import { dropFor, type BoardMove, type BoardMoveRights } from './boardMoves';

const columns: ColumnId[] = ['backlog', 'doing', 'review', 'done'];
const rights: BoardMoveRights = { place: true, give: true, 'take-back': true, return: true, accept: true };
const cases: [BoardTaskModel['status'], (BoardMove | undefined)[]][] = [
  ['open', ['place', 'give', undefined, undefined]],
  ['claimed', ['take-back', undefined, undefined, undefined]],
  ['review', ['return', undefined, undefined, 'accept']],
  ['done', [undefined, undefined, undefined, undefined]],
];

describe('board moves on the existing columns', () => {
  it.each(cases)('offers only the available transitions from %s', (status, expected) => {
    expect(columns.map(column => dropFor(status, column, rights))).toEqual(expected);
  });

  it.each(cases)('refuses every transition from %s without rights', (status) => {
    expect(columns.every(column => dropFor(status, column, {}) === undefined)).toBe(true);
  });

  it('keeps rights independent', () => {
    expect(dropFor('review', 'done', { return: true })).toBeUndefined();
    expect(dropFor('review', 'backlog', { return: true })).toBe('return');
    expect(dropFor('open', 'backlog', { give: true })).toBeUndefined();
  });
});
