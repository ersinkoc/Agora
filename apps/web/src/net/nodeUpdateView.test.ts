import { describe, expect, it } from 'vitest';
import { applyEvent, fromSnapshot, machines } from './view';
import { LOCAL_NETWORK_HINT_AFTER_MS, localNetworkHint } from './nodeUpdate';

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

  it('a Mac that came back with its old version is not called kept off the local network when it leaves later (t-601)', () => {
    const view = fromSnapshot({ nodes: [{ nodeId: 'mac', hostname: 'mac', os: 'macos', online: true, build: '0.3.49' }] });
    const link = (pos: number, up: boolean) => applyEvent(view, pos, { producerId: 'hub', atMs: pos, body: 'nodeLink', nodeLink: { nodeId: 'mac', up, generation: pos, reason: 1, lastHeardMs: pos } });
    const says = () => localNetworkHint(machines(view)[0]!, 5 + LOCAL_NETWORK_HINT_AFTER_MS);
    link(1, true);
    applyEvent(view, 5, { producerId: 'mac', atMs: 5, body: 'nodeUpdateProgress', nodeUpdateProgress: { nodeId: 'mac', version: '0.3.50', stage: 'restarting', atMs: 5 } });
    link(6, false);
    expect(says()).toBe(true);
    link(7, true);
    applyEvent(view, 8, { producerId: 'mac', atMs: 8, body: 'nodeOnline', nodeOnline: { nodeId: 'mac', hostname: 'mac', os: 'macos', build: '0.3.49' } });
    link(9, false);
    expect(machines(view)[0]!.online).toBe(false);
    expect(says()).toBe(false);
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

// t-645 step 4: whether a machine updates itself, and its updates by itself.
describe('a machine that updates itself', () => {
  it('reads update.auto and why it does nothing from the snapshot and its start, known words only, and marks updates by itself', () => {
    const view = fromSnapshot({ nodes: [
      { nodeId: 'a', hostname: 'a', os: 'linux', online: true, build: '0.3.50', updateAuto: 'stable' },
      { nodeId: 'b', hostname: 'b', os: 'linux', online: true, build: '0.3.50', updateAuto: 'preview', updateAutoOff: 'channel' },
      { nodeId: 'c', hostname: 'c', os: 'linux', online: true, build: '0.3.50', updateAuto: 'always', updateAutoOff: 'because' },
    ] });
    const words = () => machines(view).map((m) => [m.id, m.updateAuto, m.updateAutoOff]);
    expect(words()).toEqual([['a', 'stable', undefined], ['b', 'preview', 'channel'], ['c', undefined, undefined]]);
    applyEvent(view, 1, { producerId: 'a', atMs: 1, body: 'nodeOnline', nodeOnline: { nodeId: 'a', hostname: 'a', os: 'linux', build: '0.3.51', updateAuto: 'stable', updateAutoOff: 'supervisor' } });
    applyEvent(view, 2, { producerId: 'b', atMs: 2, body: 'nodeOnline', nodeOnline: { nodeId: 'b', hostname: 'b', os: 'linux', build: '0.3.51' } });
    expect(words()).toEqual([['a', 'stable', 'supervisor'], ['b', undefined, undefined], ['c', undefined, undefined]]);
    applyEvent(view, 3, { producerId: 'a', atMs: 3, body: 'nodeUpdateProgress', nodeUpdateProgress: { nodeId: 'a', version: '0.3.52', stage: 'done', atMs: 3, byPolicy: true } });
    applyEvent(view, 4, { producerId: 'b', atMs: 4, body: 'nodeUpdateProgress', nodeUpdateProgress: { nodeId: 'b', version: '0.3.52', stage: 'done', atMs: 4 } });
    expect(machines(view).map((m) => m.update?.byPolicy)).toEqual([true, undefined, undefined]);
  });
});
