// @vitest-environment jsdom
import { act, createElement, useContext } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { LeaderActionContext } from './CloseAgent';
import { LeaderMenu } from './LeaderMenu';
import { TeamContext, type TeamSource } from './ProjectTeam';
import type { AgentTileModel } from '../model';
import type { BoardModel } from '../net/view';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;

beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

describe('LeaderMenu', () => {
  it('blocks duplicate confirm submissions before re-render and recovers on refusal', async () => {
    const agent = {
      id: 'n1/a1',
      name: 'claude',
      kind: 'claude',
      projectId: 'p1',
      machineId: 'n1',
      closed: false,
      firstRunId: '01'.repeat(16),
      runId: new Uint8Array(16).fill(1),
    } as unknown as AgentTileModel;

    const board = {
      projectId: 'p1',
      title: 'Proj',
      tasks: [],
      columns: [],
      writer: { id: 'n1', name: 'local' },
    } as unknown as BoardModel;

    let sends = 0;
    const resolvers: Array<{ resolve: () => void; reject: (e: unknown) => void }> = [];
    const source: TeamSource = {
      agents: [agent],
      online: new Set(['n1']),
      speaks: () => true,
      teams: new Map([['p1:n1', { version: 1, members: [], stale: false } as never]]),
      send: () => {
        sends += 1;
        return new Promise<void>((resolve, reject) => { resolvers.push({ resolve, reject }); });
      },
    };

    function Trigger() {
      const getItem = useContext(LeaderActionContext);
      const item = getItem?.(agent);
      return createElement('button', {
        'data-open-leader': '',
        onClick: () => item?.run?.(),
      }, item?.label ?? 'none');
    }

    await act(async () => {
      root.render(
        createElement(
          TeamContext.Provider,
          { value: source },
          createElement(LeaderMenu, { boards: [board], children: createElement(Trigger) }),
        ),
      );
    });

    await act(async () => {
      (host.querySelector('[data-open-leader]') as HTMLButtonElement).click();
    });
    const confirmBtn = Array.from(document.body.querySelector('[role="dialog"]')?.querySelectorAll('button') ?? [])
      .find((b) => b.textContent?.includes('Make leader')) as HTMLButtonElement;

    await act(async () => {
      confirmBtn.click();
      confirmBtn.click();
    });
    expect(sends).toBe(1);

    await act(async () => {
      resolvers.splice(0).forEach((r) => r.reject(new Error('refused')));
    });

    const retryBtn = Array.from(document.body.querySelector('[role="dialog"]')?.querySelectorAll('button') ?? [])
      .find((b) => b.textContent?.includes('Make leader')) as HTMLButtonElement;
    await act(async () => { retryBtn.click(); });
    expect(sends).toBe(2);

    await act(async () => {
      resolvers.splice(0).forEach((r) => r.resolve());
    });
  });
});
