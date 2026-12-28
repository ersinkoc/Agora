// @vitest-environment jsdom
import { BoardReviewSwitchContext } from './boardContexts';
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { BoardReviewSwitch } from './BoardReviewSwitch';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('BoardReviewSwitch submit guard', () => {
  afterEach(() => {
    document.body.innerHTML = '';
  });

  it('ignores duplicate confirm click while api.set is in flight', async () => {
    let resolveSet!: () => void;
    const set = vi.fn(() => new Promise<void>((r) => { resolveSet = r; }));

    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    await act(async () => {
      root.render(
        <BoardReviewSwitchContext.Provider value={{ set }}>
          <BoardReviewSwitch projectId="p1" enabled={false} />
        </BoardReviewSwitchContext.Provider>,
      );
    });

    await act(async () => {
      host.querySelector<HTMLButtonElement>('[data-board-review-switch]')!.click();
    });
    const confirmBtn = document.body.querySelector<HTMLButtonElement>('[data-review-confirm-go]')!;
    await act(async () => {
      confirmBtn.click();
      confirmBtn.click();
    });
    expect(set).toHaveBeenCalledTimes(1);

    resolveSet();
    await act(async () => { await Promise.resolve(); });
    act(() => root.unmount());
    host.remove();
  });
});
