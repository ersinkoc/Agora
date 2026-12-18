// @vitest-environment jsdom
import { act, useRef } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it, vi } from 'vitest';
import { useKnownFolderForget, type ForgetFolder } from './KnownFolderForget';

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;

function Harness({ forgetFolder, gone = true }: { forgetFolder: ForgetFolder | undefined; gone?: boolean }) {
  const fallback = useRef<HTMLButtonElement>(null);
  const f = useKnownFolderForget(forgetFolder, () => fallback.current);
  return <div>
    {f.shown('n1', '/a') ? f.button('n1', { path: '/a', label: 'a' }, gone, false) : null}
    <button ref={fallback} data-folder-fallback="">Choose a folder</button>
    {f.error}
    {f.dialog}
  </div>;
}

describe('useKnownFolderForget', () => {
  it('uses the parent control when the folder is forgotten and its opener disappears', async () => {
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    try {
      await act(async () => root.render(<Harness forgetFolder={async () => undefined} gone={false} />));
      const opener = host.querySelector<HTMLButtonElement>('button[aria-label]')!;
      opener.focus();
      act(() => opener.click());
      await act(async () => document.querySelector<HTMLButtonElement>('[data-danger] .kit-btn--danger')!.click());
      expect(opener.isConnected).toBe(false);
      await vi.waitFor(() => expect(document.activeElement).toBe(host.querySelector('[data-folder-fallback]')));
    } finally {
      act(() => root.unmount());
      host.remove();
    }
  });

  it('resets busy and ignores stale rejections when forgetFolder drops and recovers while in flight', async () => {
    let rejectFirst!: (err: unknown) => void;
    let resolveSecond!: (v: string | undefined) => void;
    const fn1: ForgetFolder = vi.fn().mockImplementationOnce(() => new Promise<string | undefined>((_, rej) => { rejectFirst = rej; }));
    const fn2: ForgetFolder = vi.fn().mockImplementationOnce(() => new Promise<string | undefined>((res) => { resolveSecond = res; }));

    const div = document.createElement('div');
    document.body.appendChild(div);
    const root = createRoot(div);

    await act(async () => { root.render(<Harness forgetFolder={fn1} />); });
    await act(async () => { div.querySelector<HTMLButtonElement>('button')!.click(); });
    expect(fn1).toHaveBeenCalledTimes(1);

    await act(async () => { root.render(<Harness forgetFolder={undefined} />); });
    await act(async () => { root.render(<Harness forgetFolder={fn2} />); });
    const btnAfter = div.querySelector<HTMLButtonElement>('button')!;
    expect(btnAfter.disabled).toBe(false);

    await act(async () => { rejectFirst(new Error('offline')); });
    expect(div.querySelector('[role="alert"]')).toBeNull();

    await act(async () => { btnAfter.click(); });
    expect(fn2).toHaveBeenCalledTimes(1);

    await act(async () => { resolveSecond(undefined); });
    await act(async () => { root.unmount(); });
    div.remove();
  });
});
