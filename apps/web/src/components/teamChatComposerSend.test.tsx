// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('TeamChatComposer submit guard', () => {
  afterEach(() => {
    vi.resetModules();
    vi.restoreAllMocks();
    document.body.innerHTML = '';
  });

  it('ignores duplicate submit while access.post is in flight', async () => {
    let resolvePost!: (v: { delivered: number }) => void;
    const post = vi.fn(() => new Promise<{ delivered: number }>((r) => { resolvePost = r; }));
    vi.doMock('../net/teamChatPost', async () => {
      const actual = await vi.importActual<typeof import('../net/teamChatPost')>('../net/teamChatPost');
      return { ...actual, useTeamChatPostAccess: () => ({ post }) };
    });
    vi.doMock('./useAgentRole', () => ({ useAgentRoles: () => new Map() }));

    const { TeamChatComposer } = await import('./TeamChatComposer');
    const fleet = [{ id: 'a1', name: 'Agent 1', projectId: 'proj1', project: 'proj1', state: 'working', closed: false }] as never;
    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    await act(async () => { root.render(<TeamChatComposer fleet={fleet} />); });

    const textarea = host.querySelector('textarea')!;
    const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!;
    await act(async () => {
      setter.call(textarea, 'hello');
      textarea.dispatchEvent(new Event('input', { bubbles: true }));
    });
    const form = host.querySelector('form')!;
    await act(async () => {
      form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
      form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    });
    expect(post).toHaveBeenCalledTimes(1);

    resolvePost({ delivered: 1 });
    await act(async () => { await Promise.resolve(); });
    act(() => root.unmount());
    host.remove();
  });
});
