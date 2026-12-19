// @vitest-environment node
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { DevicePage } from '../pages/DevicePage';

describe('Settings → Agents', () => {
  const machines = [{ id: 'laptop', name: 'laptop', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 1 }];
  it('draws its section only when the machines can be asked', () => {
    const none = renderToStaticMarkup(<DevicePage device={undefined} only="agents" machines={machines} />);
    expect(none).not.toContain('id="settings-agents"');
    const some = renderToStaticMarkup(<DevicePage device={undefined} only="agents" machines={machines} loadKinds={async () => []} />);
    expect(some).toContain('id="settings-agents"');
  });
});
