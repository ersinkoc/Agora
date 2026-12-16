// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { SessionModel } from '../model';
import { SessionBar } from './SessionBar';

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;

const session: SessionModel = {
  modes: [
    { id: 'build', name: 'Build', description: '', skipsPermissions: false },
    { id: 'plan', name: 'Plan', description: '', skipsPermissions: false },
  ],
  currentMode: 'build',
  models: [],
  currentModel: '',
  contextTokens: 0,
  contextWindow: 0,
};

afterEach(() => {
  document.body.replaceChildren();
});

describe('SessionBar choose/disabled guard', () => {
  it('resets busy and ignores stale rejections when choose drops and recovers while in flight', async () => {
    let rejectFirst!: (err: unknown) => void;
    let resolveSecond!: (v: true) => void;
    const choose1 = vi.fn().mockImplementationOnce(() => new Promise<true>((_, rej) => { rejectFirst = rej; }));
    const choose2 = vi.fn().mockImplementationOnce(() => new Promise<true>((res) => { resolveSecond = res; }));

    const div = document.createElement('div');
    document.body.appendChild(div);
    const root = createRoot(div);

    await act(async () => {
      root.render(<SessionBar part="controls" agentKey="n/a" session={session} choose={choose1} />);
    });
    await act(async () => { div.querySelector<HTMLButtonElement>('button')!.click(); });
    const planItem = [...document.body.querySelectorAll<HTMLButtonElement>('[role="menuitem"], [role="menuitemcheckbox"], [role="menuitemradio"], button')].find((b) => b.textContent?.includes('Plan'))!;
    await act(async () => { planItem.click(); });
    expect(choose1).toHaveBeenCalledTimes(1);

    await act(async () => {
      root.render(<SessionBar part="controls" agentKey="n/a" session={session} choose={undefined} />);
    });
    await act(async () => {
      root.render(<SessionBar part="controls" agentKey="n/a" session={session} choose={choose2} />);
    });

    await act(async () => { div.querySelector<HTMLButtonElement>('button')!.click(); });
    const planItemAfter = [...document.body.querySelectorAll<HTMLButtonElement>('[role="menuitem"], [role="menuitemcheckbox"], [role="menuitemradio"], button')].find((b) => b.textContent?.includes('Plan'))!;
    expect(planItemAfter.disabled).toBe(false);
    await act(async () => { planItemAfter.click(); });
    expect(choose2).toHaveBeenCalledTimes(1);

    await act(async () => { rejectFirst(new Error('offline')); });
    expect(div.querySelector('[role="alert"]')).toBeNull();

    await act(async () => { resolveSecond(true); });
    await act(async () => { root.unmount(); });
    div.remove();
  });
});
