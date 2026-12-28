// @vitest-environment jsdom
// ADR-0125 Amendment C (t-6479): the owner's switch of a shared board's Review, on the board's settings.
import { type BoardReviewSwitchApi, BoardReviewSwitchContext } from './boardContexts';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { CommandError } from '../net/live';
import { BoardReviewSwitch } from './BoardReviewSwitch';

let host: HTMLDivElement;
let root: Root;
const mount = (api: BoardReviewSwitchApi | undefined, enabled: boolean) => {
  host = document.createElement('div'); document.body.append(host);
  root = createRoot(host);
  act(() => root.render(<BoardReviewSwitchContext.Provider value={api}><BoardReviewSwitch projectId="p" enabled={enabled} /></BoardReviewSwitchContext.Provider>));
};
const q = <E extends Element = HTMLElement>(s: string) => document.querySelector<E>(s);
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = ''; });

describe('the Review switch (t-6479)', () => {
  it('is drawn only where the hub answers it, and says what Review does now', () => {
    mount(undefined, false);
    expect(q('[data-board-review]')).toBeNull();
    act(() => root.unmount()); host.remove();
    mount({ set: vi.fn(async () => {}) }, false);
    expect(q('[data-board-review]')?.dataset.boardReview).toBe('off');
    expect(q('[data-board-review]')?.textContent).toContain('done as soon as they are reported');
    expect(q('[data-board-review-switch]')?.textContent).toBe('Turn Review on');
  });

  it('asks first, saying what changes, and only the confirm turns it on', async () => {
    const set = vi.fn(async () => {});
    mount({ set }, false);
    act(() => q<HTMLButtonElement>('[data-board-review-switch]')!.click());
    expect(q('[data-review-confirm]')?.dataset.reviewConfirm).toBe('on');
    expect(q('[data-review-confirm]')?.textContent).toContain('waits in Review until you accept it or return it');
    expect(set).not.toHaveBeenCalled();
    await act(async () => q<HTMLButtonElement>('[data-review-confirm-go]')!.click());
    expect(set).toHaveBeenCalledWith('p', true);
  });

  it('returns to the switch on cancel and to the Review setting while a change is pending', async () => {
    mount({ set: () => new Promise<void>(() => {}) }, false);
    const opener = q<HTMLButtonElement>('[data-board-review-switch]')!;
    opener.focus();
    act(() => opener.click());
    act(() => q<HTMLButtonElement>('[data-review-confirm] button')!.click());
    await vi.waitFor(() => expect(document.activeElement).toBe(opener));

    act(() => opener.click());
    act(() => q<HTMLButtonElement>('[data-review-confirm-go]')!.click());
    expect(opener.disabled).toBe(true);
    await vi.waitFor(() => expect(document.activeElement).toBe(q('[data-board-review]')));
  });

  it('turns it off, and words a refusal that names a waiting task', async () => {
    const set = vi.fn(async () => { throw new CommandError('task.review_pending', { task_id: 't-7' }); });
    mount({ set }, true);
    expect(q('[data-board-review-switch]')?.textContent).toBe('Turn Review off');
    act(() => q<HTMLButtonElement>('[data-board-review-switch]')!.click());
    expect(q('[data-review-confirm]')?.dataset.reviewConfirm).toBe('off');
    await act(async () => q<HTMLButtonElement>('[data-review-confirm-go]')!.click());
    expect(set).toHaveBeenCalledWith('p', false);
    expect(q('[role="alert"]')?.textContent).toBe('Task t-7 is still waiting in Review. Accept or return the tasks waiting there before you turn Review off.');
  });

  // t-15684: `flow.needs_review` is a new code; a window from before it reads it as it reads the one below that no window knows.
  it.each([
    ['flow.needs_review', { flow: 'triage', step: 'ask' }, 'The flow triage asks for a review (step ask). Stop it, or set it up without that step, before you turn Review off.'],
    ['flow.of_a_newer_hub', { flow: 'triage' }, 'Review could not be changed. Try again.'],
  ])('says %s in words, the general ones when it does not know it', async (code, params, words) => {
    mount({ set: vi.fn(async () => { throw new CommandError(code, params); }) }, true);
    act(() => q<HTMLButtonElement>('[data-board-review-switch]')!.click());
    await act(async () => q<HTMLButtonElement>('[data-review-confirm-go]')!.click());
    expect(q('[role="alert"]')?.textContent).toBe(words);
  });

  it('is shown but not offered while the link is not live', () => {
    mount({}, true);
    expect(q<HTMLButtonElement>('[data-board-review-switch]')!.disabled).toBe(true);
  });

  it('resets busy and error and ignores stale rejections when projectId changes', async () => {
    let rejectFirst!: (e: unknown) => void;
    const first = new Promise<void>((_, rej) => { rejectFirst = rej; });
    const set = vi.fn((p: string) => (p === 'p1' ? first : Promise.resolve()));
    host = document.createElement('div'); document.body.append(host);
    root = createRoot(host);
    act(() => root.render(<BoardReviewSwitchContext.Provider value={{ set }}><BoardReviewSwitch projectId="p1" enabled={false} /></BoardReviewSwitchContext.Provider>));
    act(() => q<HTMLButtonElement>('[data-board-review-switch]')!.click());
    act(() => q<HTMLButtonElement>('[data-review-confirm-go]')!.click());
    expect(q<HTMLButtonElement>('[data-board-review-switch]')!.disabled).toBe(true);

    act(() => root.render(<BoardReviewSwitchContext.Provider value={{ set }}><BoardReviewSwitch projectId="p2" enabled={false} /></BoardReviewSwitchContext.Provider>));
    expect(q<HTMLButtonElement>('[data-board-review-switch]')!.disabled).toBe(false);

    await act(async () => {
      rejectFirst(new Error('p1 failed'));
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(q('[role="alert"]')).toBeNull();
  });
});
