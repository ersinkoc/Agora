// @vitest-environment jsdom
// ADR-0125 Amendment E (t-17355): Return offers a box for why, only where the board's writer keeps the words; it is optional, the words
// go with the Return only, and words the writer would refuse are said here and not sent.
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { agora } from '../gen/agora.js';
import { setLanguage, t } from '../i18n';
import type { TaskReviewModel } from '../net/view';
import { BoardReview, BoardReviewContext, returnNoteProblem } from './BoardReview';

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;

const review = { state: 'pending', revision: 1n, reportRevision: 1n } as unknown as TaskReviewModel;
const RETURN = agora.v1.TaskReviewDecision.TASK_REVIEW_DECISION_RETURN;
const ACCEPT = agora.v1.TaskReviewDecision.TASK_REVIEW_DECISION_ACCEPT;

async function shown(api: { notes?: boolean; notesLocal?: (writer: string) => boolean }, writer?: string, inline?: boolean) {
  const read = vi.fn(async () => ({ summary: 'Checked' }));
  const decide = vi.fn(async () => undefined);
  const decideLocal = vi.fn(async () => undefined);
  const div = document.createElement('div');
  document.body.appendChild(div);
  const root = createRoot(div);
  await act(async () => {
    root.render(<BoardReviewContext.Provider value={{ read, decide, readLocal: read, decideLocal, ...api }}>
      <BoardReview projectId="p" taskId="t-12" review={review} writer={writer} inline={inline} />
    </BoardReviewContext.Provider>);
  });
  await act(async () => { div.querySelector<HTMLButtonElement>('button')!.click(); });
  const button = (key: string) => [...div.querySelectorAll<HTMLButtonElement>('button')].find(b => b.textContent === t(key))!;
  const box = div.querySelector<HTMLTextAreaElement>('[data-review-note] textarea');
  const type = async (text: string) => {
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(box, text);
      box!.dispatchEvent(new Event('input', { bubbles: true }));
    });
  };
  const done = async () => { await act(async () => { root.unmount(); }); div.remove(); };
  return { div, decide, decideLocal, box, type, returnButton: button('board-review-return'), accept: button('board-review-accept'), done };
}

describe('the words with a Return (ADR-0125 Amendment E)', () => {
  beforeEach(() => setLanguage('en'));

  it('offers no box where the writer does not keep the words, and returns as before', async () => {
    const view = await shown({});
    expect(view.box).toBeNull();
    await act(async () => { view.returnButton.click(); });
    expect(view.decide).toHaveBeenCalledWith({ projectId: 'p', taskId: 't-12', reportRevision: 1n, decision: RETURN });
    await view.done();
    const machine = await shown({ notes: true, notesLocal: () => false }, 'laptop');
    expect(machine.box).toBeNull();
    await machine.done();
    // A list's row (Accept several) has none either.
    const row = await shown({ notes: true }, undefined, true);
    expect(row.box).toBeNull();
    await row.done();
  });

  it('sends the words with a Return to a machine that keeps them, and with no Accept', async () => {
    const view = await shown({ notesLocal: (writer) => writer === 'laptop' }, 'laptop');
    expect(view.box).not.toBeNull();
    expect(view.box!.value).toBe('');
    expect(view.returnButton.getAttribute('aria-describedby')).toContain(view.box!.getAttribute('aria-describedby')!);
    await view.type('  Add the test for an empty list.\n ');
    await act(async () => { view.returnButton.click(); });
    expect(view.decideLocal).toHaveBeenCalledWith('laptop',
      { projectId: 'p', taskId: 't-12', reportRevision: 1n, decision: RETURN, returnNote: 'Add the test for an empty list.' });
    await view.done();
    const accepting = await shown({ notes: true });
    await accepting.type('words');
    await act(async () => { accepting.accept.click(); });
    expect(accepting.decide).toHaveBeenCalledWith({ projectId: 'p', taskId: 't-12', reportRevision: 1n, decision: ACCEPT });
    await accepting.done();
  });

  it('says what is wrong with words the writer would refuse, and sends nothing', async () => {
    const view = await shown({ notes: true });
    await view.type('é'.repeat(513));
    const said = view.div.querySelector('[data-review-note] [role="alert"]')!;
    expect(said.textContent).toBe(t('board-review-return-note-long'));
    expect(view.returnButton.getAttribute('aria-disabled')).toBe('true');
    await act(async () => { view.returnButton.click(); });
    expect(view.decide).not.toHaveBeenCalled();
    await view.done();
    // A control character at either end, or alone, is refused too, never trimmed away (agent-205).
    for (const typed of ['\tReturn me', 'Return me\t', '\t']) {
      const edge = await shown({ notes: true });
      await edge.type(typed);
      expect(edge.div.querySelector('[data-review-note] [role="alert"]')!.textContent, JSON.stringify(typed))
        .toBe(t('board-review-return-note-control'));
      await act(async () => { edge.returnButton.click(); });
      expect(edge.decide, JSON.stringify(typed)).not.toHaveBeenCalled();
      await edge.done();
    }
    // Spaces and line breaks at the ends are no words of their own: trimmed, and a box of spaces returns with none.
    const spaces = await shown({ notes: true });
    await spaces.type('   ');
    await act(async () => { spaces.returnButton.click(); });
    expect(spaces.decide).toHaveBeenCalledWith({ projectId: 'p', taskId: 't-12', reportRevision: 1n, decision: RETURN });
    await spaces.done();
    expect(returnNoteProblem('é'.repeat(512))).toBeUndefined();
    expect(returnNoteProblem('a\tb')).toBe('control');
    expect(returnNoteProblem('two\nlines')).toBeUndefined();
  });
});
