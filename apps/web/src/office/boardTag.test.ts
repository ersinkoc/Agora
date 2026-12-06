import { describe, expect, it } from 'vitest';
import type { BoardTaskModel } from '../net/view';
import { boardCounts, boardWords } from './boardTag';

const task = (id: string, status: BoardTaskModel['status']) => ({ id, status, title: id } as BoardTaskModel);

describe('the floor\'s board tag (t-3326, gap 20)', () => {
  it('counts each column the wall draws, in the board\'s order', () => {
    const tasks = [task('a', 'done'), task('b', 'open'), task('c', 'open'), task('d', 'claimed'), task('e', 'open')];
    expect(boardCounts(tasks)).toEqual([['open', 3], ['claimed', 1], ['review', 0], ['done', 1]]);
  });
  it('names only the columns that hold a task, in the board\'s order', () => {
    expect(boardWords([['open', 3], ['claimed', 2], ['review', 0], ['done', 1]])).toEqual([['open', 3], ['claimed', 2], ['done', 1]]);
    expect(boardWords([['open', 0], ['claimed', 0], ['review', 4], ['done', 0]])).toEqual([['review', 4]]);
    expect(boardWords(boardCounts([]))).toEqual([]);
  });
});
