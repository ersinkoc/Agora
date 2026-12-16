// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { FleetUpdate } from './FleetUpdate';
import type { MachineModel } from '../net/view';
import type { UpdateActions, UpdateOffer } from '../net/nodeUpdate';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

function makeMachine(id: string, build = '0.1.0'): MachineModel {
  return {
    id,
    name: id,
    os: 'linux',
    online: true,
    agentsRunning: 0,
    lastSeenMs: 1000,
    build,
    releaseTarget: 'x86_64-unknown-linux-gnu',
    updateChannel: 'stable',
    takesUpdates: true,
  };
}

function makeOffer(version = '0.2.0'): UpdateOffer {
  return {
    version,
    channel: 'stable',
    target: 'x86_64-unknown-linux-gnu',
    manifestSha256: '0'.repeat(64),
    binarySha256: '1'.repeat(64),
    size: 1024,
  };
}

describe('FleetUpdate double-click guard (F516969)', () => {
  it('blocks duplicate start on synchronous double-click and preserves sequential order', async () => {
    const m1 = makeMachine('n1');
    const m2 = makeMachine('n2');
    const offer = makeOffer();
    const resolvers = new Map<string, () => void>();
    const updateCalls: string[] = [];
    const actions: UpdateActions = {
      releases: async () => ({ releases: [], hubVersion: '0.2.0' }),
      update: vi.fn((node: string) => {
        updateCalls.push(node);
        return new Promise<void>((resolve) => {
          resolvers.set(node, resolve);
        });
      }),
    };

    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);

    await act(async () => {
      root.render(
        <FleetUpdate
          machines={[m1, m2]}
          entries={[
            { machine: m1, offer },
            { machine: m2, offer },
          ]}
          hubVersion="0.2.0"
          actions={actions}
          onClose={() => {}}
        />,
      );
    });

    const dialog = document.body.querySelector('[role="alertdialog"]')!;
    const buttons = [...dialog.querySelectorAll('button')];
    const confirmBtn = buttons[buttons.length - 1]!;

    await act(async () => {
      confirmBtn.click();
      confirmBtn.click();
    });

    expect(updateCalls).toEqual(['n1']);

    await act(async () => {
      resolvers.get('n1')?.();
    });

    await act(async () => {
      root.render(
        <FleetUpdate
          machines={[makeMachine('n1', '0.2.0'), m2]}
          entries={[
            { machine: m1, offer },
            { machine: m2, offer },
          ]}
          hubVersion="0.2.0"
          actions={actions}
          onClose={() => {}}
        />,
      );
    });

    expect(updateCalls).toEqual(['n1', 'n2']);

    await act(async () => {
      resolvers.get('n2')?.();
    });
    await act(async () => {
      root.unmount();
    });
    host.remove();
  });
});
