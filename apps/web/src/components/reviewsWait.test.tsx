// @vitest-environment jsdom
// t-17060: a report that waits for the person ends "All calm" in the side panel, with one line that leads to it.
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { BoardReviewContext } from './BoardReview';
import { Details } from './Inspector';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLElement;
afterEach(() => { host.remove(); setLanguage('en'); });
const task = (id: string) => ({ id: `p/${id}`, taskId: id, title: id, status: 'review', review: { state: 'pending', revision: 1 } }) as unknown as BoardTaskModel;
const board = (over: Partial<BoardModel> = {}): BoardModel => ({ projectId: 'p', project: 'shop', folders: [], leases: [], tasks: [task('t-1'), task('t-2')], ...over });
const show = (boards: BoardModel[], o: { mayDecide?: boolean; calm?: string } = {}) => {
  host = document.createElement('div'); document.body.append(host);
  act(() => createRoot(host).render(<BoardReviewContext.Provider value={{ read: async () => ({}), ...(o.mayDecide === false ? {} : { decide: async () => {} }) }}>
    <Details sayReviews tab="needs" attention={[]} approvals={[]} changed={[]} boards={boards} messages={[]} onOpen={() => {}} {...(o.calm ? { calm: o.calm } : {})} /></BoardReviewContext.Provider>));
  return host.textContent;
};

describe('a review that waits, in the side panel', () => {
  it('keeps the last actionable count without a decision link while disconnected, then clears it on a fresh board', () => {
    host = document.createElement('div'); document.body.append(host);
    const root = createRoot(host);
    const draw = (stale: boolean, boards: BoardModel[]) => act(() => root.render(
      <BoardReviewContext.Provider value={stale ? undefined : { read: async () => ({}), decide: async () => {} }}>
        <Details sayReviews stale={stale} tab="needs" attention={[]} approvals={[]} changed={[]} boards={boards} messages={[]} onOpen={() => {}} />
      </BoardReviewContext.Provider>));
    draw(false, [board()]);
    draw(true, [board({ frozen: true })]);
    expect(host.textContent).toContain(t('fleet-offline-title'));
    expect(host.textContent).toContain('2');
    expect(host.textContent).not.toContain(t('attention-empty'));
    expect(host.querySelector('a[data-reviews-wait]')).toBeNull();
    draw(false, []);
    expect(host.textContent).toBe(t('attention-empty'));
    draw(true, []);
    expect(host.textContent).toContain(t('fleet-offline-title'));
    expect(host.textContent).not.toContain('2');
    act(() => root.unmount());
  });

  it('is one line that leads to the first, instead of the calm words', () => {
    expect(show([board()])).toBe('2 reviews wait for you');
    expect(host.querySelector('[data-reviews-wait]')?.getAttribute('href')).toBe('#/home/review/p%2Ft-1');
    host.remove(); setLanguage('tr');
    expect(show([board({ tasks: [task('t-1')] })])).toBe('Bir inceleme sizi bekliyor');
  });
  it('is not said where nothing waits, where this window may not decide, or beside Home, which lists them itself', () => {
    expect(show([board({ tasks: [] })])).toBe('All calm. Nothing needs you.');
    host.remove();
    expect(show([board()], { mayDecide: false })).toBe('All calm. Nothing needs you.');
    host.remove();
    expect(show([board({ frozen: true })])).toBe('All calm. Nothing needs you.');
    host.remove();
    expect(show([board()], { calm: 'Nothing else' })).toBe('Nothing else');
  });
});
