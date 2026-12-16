// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { SetupFlowDialog } from './SetupFlow';
import { fixedFlowSource } from './flowDemo';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('SetupFlowDialog review switch guard (F516968)', () => {
  it('blocks synchronous double-click on ReviewConfirm and allows retry after rejection', async () => {
    let rejectSwitch!: (err: unknown) => void;
    const toggle = vi.fn(() => new Promise<void>((_, rej) => { rejectSwitch = rej; }));
    const base = fixedFlowSource('p', new Date(2026, 11, 11, 14, 0).getTime());
    const source = {
      ...base,
      review: () => false,
      reviewSwitch: () => toggle,
    };

    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);

    await act(async () => {
      root.render(createElement(SetupFlowDialog, {
        source,
        flowKey: 'p',
        current: source.flow('p'),
        onClose: () => {},
      }));
    });

    const openBtn = document.querySelector<HTMLButtonElement>('[data-flow-review-on]')!;
    await act(async () => {
      openBtn.click();
    });

    const getConfirmBtn = () => {
      const dlgs = Array.from(document.querySelectorAll('[role="dialog"]'));
      const dlg = dlgs[dlgs.length - 1];
      const btns = dlg ? Array.from(dlg.querySelectorAll('button')) : [];
      return btns[btns.length - 1] as HTMLButtonElement;
    };

    await act(async () => {
      const btn = getConfirmBtn();
      btn.click();
      btn.click();
    });

    expect(toggle).toHaveBeenCalledTimes(1);
    expect(openBtn.disabled).toBe(true);

    await act(async () => {
      rejectSwitch(new Error('failed'));
    });

    expect(openBtn.disabled).toBe(false);
    await act(async () => {
      openBtn.click();
    });
    await act(async () => {
      getConfirmBtn().click();
    });
    expect(toggle).toHaveBeenCalledTimes(2);

    await act(async () => {
      rejectSwitch(new Error('failed'));
    });
    await act(async () => {
      root.unmount();
    });
    host.remove();
    document.body.innerHTML = '';
  });
});
