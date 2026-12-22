// @vitest-environment jsdom
import { describe, it, expect, vi } from 'vitest';
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { StopFlowButton } from './FlowBoard';
import type { FlowSource, ProjectFlow } from './flowSource';

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;

describe('StopFlowButton', () => {
  it('blocks duplicate stop calls while in flight and recovers on failure', async () => {
    let rejectFirst!: (err: unknown) => void;
    let resolveSecond!: () => void;
    const stop = vi
      .fn()
      .mockImplementationOnce(() => new Promise<void>((_, rej) => { rejectFirst = rej; }))
      .mockImplementationOnce(() => new Promise<void>((res) => { resolveSecond = res; }));

    const { source, flow } = fixture(stop);

    const div = document.createElement('div');
    document.body.appendChild(div);
    const root = createRoot(div);

    await act(async () => {
      root.render(<section tabIndex={-1}><StopFlowButton source={source} flow={flow} fallbackFocus={() => div.querySelector('section')} /></section>);
    });

    const openBtn = div.querySelector<HTMLButtonElement>('[data-flow-stop="flow"]')!;
    openBtn.focus();
    await act(async () => { openBtn.click(); });

    const confirmBtn = document.body.querySelector<HTMLButtonElement>('[data-danger] button.kit-btn--danger')!;
    await act(async () => {
      confirmBtn.click();
      confirmBtn.click();
    });
    expect(stop).toHaveBeenCalledTimes(1);
    expect(openBtn.disabled).toBe(true);
    await vi.waitFor(() => expect(document.activeElement).toBe(div.querySelector('section')));

    await act(async () => { rejectFirst(new Error('offline')); });
    expect(openBtn.disabled).toBe(false);

    await act(async () => { openBtn.click(); });
    const confirmBtn2 = document.body.querySelector<HTMLButtonElement>('[data-danger] button.kit-btn--danger')!;
    await act(async () => { confirmBtn2.click(); });
    expect(stop).toHaveBeenCalledTimes(2);

    await act(async () => { resolveSecond(); });
    await act(async () => { root.unmount(); });
    div.remove();
  });

  it('resets the question and ignores a pending stop when the flow changes on the same board', async () => {
    let reject!: (err: unknown) => void;
    const stop = vi.fn(() => new Promise<void>((_, no) => { reject = no; }));
    const { source, flow } = fixture(stop);
    const div = document.createElement('div');
    document.body.appendChild(div);
    const root = createRoot(div);
    const show = (sha: string) => act(async () => {
      root.render(<StopFlowButton source={source} flow={{ ...flow, sha }} fallbackFocus={() => div} />);
    });
    const button = () => div.querySelector<HTMLButtonElement>('[data-flow-stop]')!;
    const confirm = () => document.querySelector<HTMLButtonElement>('[data-danger] button.kit-btn--danger');
    try {
      await show(flow.sha);
      await act(async () => { button().click(); });
      await act(async () => { confirm()!.click(); });
      expect(stop).toHaveBeenCalledWith(flow.key, flow.sha, undefined);
      expect(button().disabled).toBe(true);
      await show('b'.repeat(64));
      expect(button().disabled).toBe(false);
      await act(async () => { reject(new Error('offline')); });
      expect(div.querySelector('[role=alert]')).toBeNull();

      await act(async () => { button().click(); });
      expect(confirm()).not.toBeNull();
      await show(flow.sha);
      expect(confirm()).toBeNull();
    } finally {
      await act(async () => { root.unmount(); });
      div.remove();
    }
  });
});

function fixture(stop: NonNullable<FlowSource['stop']>) {
  const source: FlowSource = {
    owner: () => true,
    machines: () => [],
    stop,
    offered: () => true,
    version: 1,
    flow: () => undefined,
  };
  const flow: ProjectFlow = {
    key: 'p1',
    projectId: 'p1',
    name: 'nightly',
    sha: 'a'.repeat(64),
    state: 'enabled',
    bindings: [],
    limits: { tasks: 10, stepsPerTask: 50, checksPerHour: 20 },
    issuedAtMs: 1000,
    expiresAtMs: 5000,
    changedAtMs: 1000,
    includeSkipPermissions: false,
  };
  return { source, flow };
}
