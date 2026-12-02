import { describe, expect, it } from 'vitest';
import { applyEvent, fromSnapshot, machines } from './view';

// ADR-0019 Amendment A (t-645): what the window knows of a machine to offer it an update, and how an update goes.
describe('a machine that takes updates', () => {
  const caps = [...Array.from({ length: 20 }, (_, i) => `cap.${i}`), 'node.update.v1'];
  it('reads its release target, channel and node.update.v1 from the snapshot (past the first 16 capabilities too)', () => {
    const view = fromSnapshot({
      nodes: [{ nodeId: 'mac', hostname: 'mac', os: 'macos', online: true, build: '0.3.49', releaseTarget: 'aarch64-apple-darwin', updateChannel: 'stable',
        capabilities: { names: caps } }],
    });
    const [m] = machines(view);
    expect(m).toMatchObject({ releaseTarget: 'aarch64-apple-darwin', updateChannel: 'stable', takesUpdates: true, build: '0.3.49' });
  });

  it('keeps the latest progress of its update, also across its restart, and a new start names its fields again', () => {
    const view = fromSnapshot({ nodes: [{ nodeId: 'mac', hostname: 'mac', os: 'macos', online: true, build: '0.3.49' }] });
    applyEvent(view, 1, { producerId: 'mac', atMs: 5, body: 'nodeUpdateProgress', nodeUpdateProgress: { nodeId: 'mac', version: '0.3.50', stage: 'restarting', atMs: 5 } });
    applyEvent(view, 2, { producerId: 'mac', atMs: 6, body: 'nodeUpdateProgress', nodeUpdateProgress: { nodeId: 'mac', version: '0.3.50', stage: 'nonsense', atMs: 6 } });
    expect(machines(view)[0]!.update).toEqual({ version: '0.3.50', stage: 'restarting', code: '', atMs: 5 });
    applyEvent(view, 3, { producerId: 'mac', atMs: 7, body: 'nodeOnline',
      nodeOnline: { nodeId: 'mac', hostname: 'mac', os: 'macos', build: '0.3.50', releaseTarget: 'aarch64-apple-darwin', updateChannel: 'preview' } });
    const [m] = machines(view);
    expect(m).toMatchObject({ build: '0.3.50', updateChannel: 'preview', update: { version: '0.3.50', stage: 'restarting' } });
  });
});

// agora-ac's review of 139db193f: what a window knows of the link follows the link, also across the node's own restart.
describe('updates follow the link', () => {
  it('keeps node.update.v1 when the restarted node says it started after the hub word on its new link, and forgets it with that link', () => {
    const view = fromSnapshot({ nodes: [{ nodeId: 'mac', hostname: 'mac', os: 'macos', online: false, build: '0.3.49' }] });
    applyEvent(view, 1, { producerId: 'hub', atMs: 1, body: 'nodeLink', nodeLink: { nodeId: 'mac', up: true, generation: 2, reason: 1, lastHeardMs: 1 } });
    applyEvent(view, 2, { producerId: 'hub', atMs: 2, body: 'nodeCapabilitiesChanged', nodeCapabilitiesChanged: { nodeId: 'mac', generation: 2, capabilities: { names: ['node.update.v1'] } } });
    applyEvent(view, 3, { producerId: 'mac', atMs: 3, body: 'nodeOnline',
      nodeOnline: { nodeId: 'mac', hostname: 'mac', os: 'macos', build: '0.3.50', releaseTarget: 'aarch64-apple-darwin', updateChannel: 'stable' } });
    expect(machines(view)[0]).toMatchObject({ takesUpdates: true, build: '0.3.50' });
    applyEvent(view, 4, { producerId: 'hub', atMs: 4, body: 'nodeLink', nodeLink: { nodeId: 'mac', up: false, generation: 2, reason: 2, lastHeardMs: 4 } });
    expect(machines(view)[0]!.takesUpdates).toBeUndefined();
  });
});

// ADR-0019 Amendment A decision 9: the machine that runs from the hub's own home, as the hub marks it in a snapshot.
describe("the hub's own machine", () => {
  it('is read from the snapshot only, and stays through its own start and its link going down and up', () => {
    const view = fromSnapshot({ nodes: [
      { nodeId: 'blackview', hostname: 'blackview', os: 'linux', online: true, build: '0.3.49', hubLocal: true },
      { nodeId: 'vps', hostname: 'vps', os: 'linux', online: true, build: '0.3.49' },
    ] });
    const marks = () => machines(view).map((m) => [m.id, !!m.hubLocal]);
    expect(marks()).toEqual([['blackview', true], ['vps', false]]);
    applyEvent(view, 1, { producerId: 'hub', atMs: 1, body: 'nodeLink', nodeLink: { nodeId: 'blackview', up: false, generation: 2, reason: 2, lastHeardMs: 1 } });
    applyEvent(view, 2, { producerId: 'hub', atMs: 2, body: 'nodeLink', nodeLink: { nodeId: 'blackview', up: true, generation: 3, reason: 1, lastHeardMs: 2 } });
    applyEvent(view, 3, { producerId: 'blackview', atMs: 3, body: 'nodeOnline', nodeOnline: { nodeId: 'blackview', hostname: 'blackview', os: 'linux', build: '0.3.50' } });
    // A node's own start never marks it.
    applyEvent(view, 4, { producerId: 'vps', atMs: 4, body: 'nodeOnline', nodeOnline: { nodeId: 'vps', hostname: 'vps', os: 'linux', build: '0.3.50' } });
    expect(marks()).toEqual([['blackview', true], ['vps', false]]);
  });
});
