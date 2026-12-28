// @vitest-environment jsdom
import { ProjectGitHubContext } from './boardContexts';
import { describe, it, expect, vi } from 'vitest';
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { ProjectGitHub } from './ProjectGitHub';

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;

describe('ProjectGitHub disconnect guard', () => {
  it('blocks duplicate disconnect calls and resets on failure', async () => {
    let rejectFirst!: (err: unknown) => void;
    let resolveSecond!: () => void;
    let disconnectCount = 0;

    const command = vi.fn((_node: string, body: Record<string, unknown>) => {
      if ('projectGithubGet' in body) {
        return Promise.resolve({
          projectGithub: {
            nodeId: 'node-1',
            readOnly: true,
            online: true,
            summary: {
              repository: 'acme/app',
              repositoryId: 1,
              state: 1,
              checkedAtMs: Date.now(),
            },
          },
        });
      }
      if ('projectGithubDisconnect' in body) {
        disconnectCount++;
        if (disconnectCount === 1) {
          return new Promise<Record<string, unknown>>((_, rej) => { rejectFirst = rej; });
        }
        return new Promise<Record<string, unknown>>((res) => { resolveSecond = () => res({}); });
      }
      return Promise.resolve({});
    });

    const div = document.createElement('div');
    document.body.appendChild(div);
    const root = createRoot(div);

    await act(async () => {
      root.render(
        <ProjectGitHubContext.Provider value={{ command: command as never, live: true, owner: true }}>
          <ProjectGitHub projectId="p1" />
        </ProjectGitHubContext.Provider>,
      );
    });

    const disconnectBtn = div.querySelector<HTMLButtonElement>('[data-github-disconnect]')!;
    disconnectBtn.focus();
    await act(async () => { disconnectBtn.click(); });

    const confirmBtn = document.body.querySelector<HTMLButtonElement>('[data-danger] button.kit-btn--danger')!;
    await act(async () => {
      confirmBtn.click();
      confirmBtn.click();
    });
    expect(disconnectCount).toBe(1);
    expect(disconnectBtn.disabled).toBe(true);
    await vi.waitFor(() => expect(document.activeElement).toBe(div.firstElementChild));

    await act(async () => { rejectFirst(new Error('offline')); });

    await act(async () => { disconnectBtn.click(); });
    const confirmBtn2 = document.body.querySelector<HTMLButtonElement>('[data-danger] button.kit-btn--danger')!;
    await act(async () => { confirmBtn2.click(); });
    expect(disconnectCount).toBe(2);

    await act(async () => { resolveSecond(); });

    await act(async () => { root.unmount(); });
    div.remove();
  });
});
