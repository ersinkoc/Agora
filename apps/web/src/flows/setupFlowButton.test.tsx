// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let dialogReads = 0;

vi.mock('./SetupFlow', () => ({
  get SetupFlowDialog() {
    dialogReads += 1;
    return function MockDialog({ flowKey, onClose }: { flowKey: string; onClose: () => void }) {
      return createElement(
        'div',
        { 'data-mock-dialog': flowKey },
        createElement('button', { 'data-close-dialog': '', onClick: onClose }, 'Close'),
      );
    };
  },
}));

import { SetupFlowButton } from './SetupFlowButton';

let host: HTMLElement;
let root: Root;

beforeEach(() => {
  setLanguage('en');
  dialogReads = 0;
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

describe('SetupFlowButton', () => {
  it('ignores double-clicks before re-render and recovers after dialog close', async () => {
    const source = { owner: () => true } as never;

    await act(async () => {
      root.render(createElement(SetupFlowButton, { source, flowKey: 'k1', label: 'Setup' }));
    });

    const btn = host.querySelector('[data-flow-setup-open]') as HTMLButtonElement;

    await act(async () => {
      btn.click();
      btn.click();
    });

    expect(dialogReads).toBe(1);
    expect(host.querySelector('[data-mock-dialog="k1"]')).not.toBeNull();

    await act(async () => {
      (host.querySelector('[data-close-dialog]') as HTMLButtonElement).click();
    });
    expect(host.querySelector('[data-mock-dialog="k1"]')).toBeNull();

    await act(async () => {
      btn.click();
    });
    expect(dialogReads).toBe(2);
    expect(host.querySelector('[data-mock-dialog="k1"]')).not.toBeNull();
  });

  it('closes an open SetupFlowDialog when flowKey changes', async () => {
    const source = { owner: () => true } as never;

    await act(async () => {
      root.render(createElement(SetupFlowButton, { source, flowKey: 'k1', label: 'Setup' }));
    });

    await act(async () => {
      (host.querySelector('[data-flow-setup-open]') as HTMLButtonElement).click();
    });
    expect(host.querySelector('[data-mock-dialog="k1"]')).not.toBeNull();

    await act(async () => {
      root.render(createElement(SetupFlowButton, { source, flowKey: 'k2', label: 'Setup' }));
    });
    expect(host.querySelector('[data-mock-dialog]')).toBeNull();
  });
});
