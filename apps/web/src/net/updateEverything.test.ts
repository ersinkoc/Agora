// ADR-0019 Amendment C, C3c (t-5509): the plain part of "Update everything".
import { describe, expect, it } from 'vitest';
import { everythingHome, HUB_TIMING, hubVerdict, othersOffered } from './updateEverything';
import type { MachineModel } from './view';

const m = (id: string, over: Partial<MachineModel> = {}): MachineModel => ({
  id, name: id, os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0, build: '0.3.50', takesUpdates: true, releaseTarget: 't',
  updateChannel: 'stable', ...over,
});
const entry = (version: string, targets = ['t']) => ({
  version, channel: 'stable', manifest: new TextEncoder().encode(`{"version":"${version}"}`),
  targets: targets.map((target) => ({ target, file: 'agora', size: 3, sha256: 'a'.repeat(64) })),
});

describe('update everything', () => {
  it("starts from the hub's own machine only while it is online and takes updates", () => {
    expect(everythingHome([m('a'), m('h', { hubLocal: true })])?.id).toBe('h');
    expect(everythingHome([m('a'), m('h')], 'h')?.id).toBe('h');
    expect(everythingHome([m('a'), m('h', { hubLocal: true, online: false })])).toBeUndefined();
    expect(everythingHome([m('h', { hubLocal: true, takesUpdates: false })])).toBeUndefined();
    expect(everythingHome([m('a')])).toBeUndefined();
  });

  it('reads an older version as put back only after a drop or once the wait is surely over', () => {
    expect(hubVerdict('0.3.51', '0.3.51', false, 0)).toBe('done');
    expect(hubVerdict('0.3.51', '0.3.52', false, 0)).toBe('done');
    // The old program can still answer while it exits.
    expect(hubVerdict('0.3.51', '0.3.50', false, 1_000)).toBe('wait');
    expect(hubVerdict('0.3.51', '0.3.50', true, 1_000)).toBe('put_back');
    expect(hubVerdict('0.3.51', '0.3.50', false, HUB_TIMING.verdictMs)).toBe('put_back');
    // No answer at all: wait, then give up.
    expect(hubVerdict('0.3.51', undefined, true, HUB_TIMING.verdictMs)).toBe('wait');
    expect(hubVerdict('0.3.51', undefined, true, HUB_TIMING.giveUpMs)).toBe('gone');
    expect(hubVerdict('0.3.51', '', false, HUB_TIMING.giveUpMs)).toBe('gone');
  });

  it("offers the other machines the newest release they fit, never the hub's own nor one newer than the hub", async () => {
    const machines = [m('h', { hubLocal: true }), m('a'), m('b', { releaseTarget: 'other' }), m('c', { online: false }), m('d', { build: '0.3.52' })];
    const got = await othersOffered(machines, [entry('0.3.51'), entry('0.3.52')], '0.3.51', 'h');
    expect(got.map((e) => [e.machine.id, e.offer.version])).toEqual([['a', '0.3.51']]);
  });
});
