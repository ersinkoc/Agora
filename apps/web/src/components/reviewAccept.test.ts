import { describe, expect, it } from 'vitest';
import type { BoardTaskModel } from '../net/view';
import { acceptInTurn, choiceOf, outcomeOfError, standing, type AcceptOutcome, type ReviewChoice } from './reviewAccept';

const card = (id: string, revision: number, over: Partial<BoardTaskModel> = {}): BoardTaskModel => ({
  id, taskId: id, title: `Task ${id}`, status: 'review', owner: 'agent-1', review: { revision, reportRevision: revision, state: 'pending' }, ...over,
});

describe('choosing reports to accept together (t-10701)', () => {
  it('chooses only a recorded report that waits, at the revision it has now', () => {
    expect(choiceOf(card('t-1', 3))).toMatchObject({ id: 't-1', taskId: 't-1', revision: 3 });
    expect(choiceOf(card('t-2', 3, { status: 'claimed' }))).toBeUndefined();
    expect(choiceOf(card('t-3', 3, { review: { revision: 3, state: 'accepted' } }))).toBeUndefined();
    expect(choiceOf(card('local:t-4', 3))).toBeUndefined();
    expect(choiceOf(card('t-5', 3, { taskId: undefined }))).toBeUndefined();
  });

  it('tells a newer report and a card out of Review from one still waiting', () => {
    const chosen = choiceOf(card('t-1', 3)) as ReviewChoice;
    expect(standing(chosen, [card('t-1', 3)])).toBe('pending');
    expect(standing(chosen, [card('t-1', 4)])).toBe('stale');
    expect(standing(chosen, [card('t-1', 3, { status: 'done', review: { revision: 3, state: 'accepted' } })])).toBe('gone');
    expect(standing(chosen, [])).toBe('gone');
  });

  it('reads a refusal by its code only', () => {
    expect(outcomeOfError({ code: 'task.review_stale' })).toBe('stale');
    expect(outcomeOfError({ code: 'task.not_found' })).toBe('gone');
    expect(outcomeOfError({ code: 'approval.grant_required' })).toBe('grant');
    expect(outcomeOfError({ code: 'auth.forbidden' })).toBe('refused');
    expect(outcomeOfError({ code: 'task.blocked' })).toBe('blocked');
    expect(outcomeOfError(new Error('socket closed'))).toBe('failed');
    expect(outcomeOfError(null)).toBe('failed');
  });

  it('sends one decision at a time at the chosen revision, skipping a report that changed, and goes on past a refusal', async () => {
    const board = [card('a', 1), card('b', 1), card('c', 1), card('d', 1)];
    const chosen = board.map(task => choiceOf(task) as ReviewChoice);
    board[1] = card('b', 2); // a newer report came in after b was chosen
    const sent: string[] = [];
    let inFlight = 0;
    const steps: [string, AcceptOutcome][] = [];
    await acceptInTurn(chosen, {
      send: async choice => {
        expect(inFlight).toBe(0);
        inFlight++;
        sent.push(`${choice.taskId}@${String(choice.revision)}`);
        await Promise.resolve();
        inFlight--;
        if (choice.taskId === 'c') throw Object.assign(new Error('x'), { code: 'task.review_stale' });
      },
      tasks: () => board,
      stopped: () => false,
      step: (id, outcome) => steps.push([id, outcome]),
    });
    expect(sent).toEqual(['a@1', 'c@1', 'd@1']);
    expect(steps).toEqual([['a', 'accepted'], ['b', 'stale'], ['c', 'stale'], ['d', 'accepted']]);
  });

  it('tries a card that builds on another of the batch again once that one is accepted (ADR-0195), and stops when a pass gains nothing', async () => {
    // c builds on b, b on a, chosen in the wrong order; x builds on a task outside the batch and is never accepted.
    const board = [card('c', 1), card('b', 1), card('a', 1), card('x', 1)];
    const chosen = board.map(task => choiceOf(task) as ReviewChoice);
    const needs: Record<string, string> = { c: 'b', b: 'a', x: 'outside' };
    const done = new Set<string>();
    const sent: string[] = [];
    const steps: [string, AcceptOutcome][] = [];
    await acceptInTurn(chosen, {
      send: async choice => {
        sent.push(choice.taskId);
        const need = needs[choice.taskId];
        if (need && !done.has(need)) throw Object.assign(new Error('x'), { code: 'task.blocked' });
        done.add(choice.taskId);
      },
      tasks: () => board,
      stopped: () => false,
      step: (id, outcome) => steps.push([id, outcome]),
    });
    expect(sent).toEqual(['c', 'b', 'a', 'x', 'c', 'b', 'x', 'c', 'x', 'x']);
    const last = new Map(steps);
    expect([...last]).toEqual([['c', 'accepted'], ['b', 'accepted'], ['a', 'accepted'], ['x', 'blocked']]);
  });

  it('stops between cards when asked, and at a machine\'s grant question', async () => {
    const board = [card('a', 1), card('b', 1), card('c', 1)];
    const chosen = board.map(task => choiceOf(task) as ReviewChoice);
    let stop = false;
    const steps: string[] = [];
    await acceptInTurn(chosen, { send: async () => { stop = true; }, tasks: () => board, stopped: () => stop, step: id => steps.push(id) });
    expect(steps).toEqual(['a']);

    const grant: [string, AcceptOutcome][] = [];
    await acceptInTurn(chosen, {
      send: async choice => { if (choice.taskId === 'b') throw { code: 'approval.grant_required' }; },
      tasks: () => board, stopped: () => false, step: (id, outcome) => grant.push([id, outcome]),
    });
    expect(grant).toEqual([['a', 'accepted'], ['b', 'grant']]);
  });
});
