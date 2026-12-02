import { describe, expect, it } from 'vitest';
import { alreadyThere, fits, fleetOrder, follow, stopAfter, wentBack, type FleetStep } from './fleetUpdate';
import type { UpdateOffer } from './nodeUpdate';
import type { MachineModel } from './view';

// ADR-0019 Amendment A decision 8 (t-645 step 3): the plain part of a whole-fleet update.
const offer: UpdateOffer = { version: '0.3.50', channel: 'stable', target: 't', manifestSha256: 'c'.repeat(64), binarySha256: 'd'.repeat(64), size: 3 };
const m = (id: string, over: Partial<MachineModel> = {}): MachineModel => ({
  id, name: id, os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0, build: '0.3.49', takesUpdates: true, releaseTarget: 't',
  updateChannel: 'stable', ...over,
});
const step = (over: Partial<FleetStep> = {}): FleetStep => ({ machine: m('a'), offer, state: 'updating', since: 5, ...over });

describe('a whole-fleet update', () => {
  it('asks a machine only while it still fits its offer, and skips one already on it', () => {
    expect(fits(m('a'), offer)).toBe(true);
    for (const over of [{ online: false }, { takesUpdates: false }, { build: '0.3.50' }, { build: '0.3.51' }]) expect(fits(m('a', over), offer)).toBe(false);
    expect(fits(undefined, offer)).toBe(false);
    expect(alreadyThere(m('a', { build: '0.3.50' }), offer)).toBe(true);
    expect(alreadyThere(m('a', { build: '0.3.51' }), offer)).toBe(true);
    expect(alreadyThere(m('a'), offer)).toBe(false);
    expect(alreadyThere(m('a', { build: 'dev' }), offer)).toBe(false);
  });

  it('takes the hub machine last and keeps the rest in order', () => {
    const e = ['a', 'hub', 'b'].map((id) => ({ machine: m(id), offer }));
    expect(fleetOrder(e, 'hub').map((x) => x.machine.id)).toEqual(['a', 'b', 'hub']);
    expect(fleetOrder(e).map((x) => x.machine.id)).toEqual(['a', 'hub', 'b']);
  });

  it('follows only what the machine said after this send, and is done only when it is back on the new version', () => {
    const earlier = { version: '0.3.50', stage: 'put_back', code: '', atMs: 5 };
    expect(follow(step(), m('a', { update: earlier }))).toEqual(step());
    expect(follow(step(), m('a', { update: { ...earlier, stage: 'downloading', atMs: 6 } })).stage).toBe('downloading');
    // `done` said, but not back yet on the new version: still updating.
    const said = { version: '0.3.50', stage: 'done', code: '', atMs: 9 };
    expect(follow(step(), m('a', { update: said })).state).toBe('updating');
    expect(follow(step(), m('a', { update: said, build: '0.3.50', online: false })).state).toBe('updating');
    expect(follow(step(), m('a', { update: said, build: '0.3.50' })).state).toBe('done');
    // Back on the new version after it said it restarts: done, a done word is not needed (an older program never says it).
    expect(follow(step(), m('a', { build: '0.3.50', update: { ...said, stage: 'restarting' } })).state).toBe('done');
    expect(follow(step(), m('a', { update: { ...said, stage: 'refused', code: 'update.busy' } }))).toMatchObject({ state: 'failed', code: 'update.busy' });
    expect(follow(step(), m('a', { update: { ...said, stage: 'put_back' } }))).toMatchObject({ state: 'failed', code: 'put_back' });
    // Another version's word is not this one's.
    expect(follow(step(), m('a', { update: { ...said, version: '0.3.48', stage: 'refused' } })).state).toBe('updating');
  });

  it('completes after the window connected again and lost the machine\'s words: online on the new version, nothing said since', () => {
    // The window's view after a new snapshot: no word at all, then the machine's NodeOnline with the new build.
    const afterSnapshot = m('a', { online: false });
    expect(follow(step({ stage: 'restarting' }), afterSnapshot).state).toBe('updating');
    expect(follow(step({ stage: 'restarting' }), m('a', { build: '0.3.50' })).state).toBe('done');
    // Only the earlier attempt's word (before this send) is left: the same.
    expect(follow(step(), m('a', { build: '0.3.50', update: { version: '0.3.50', stage: 'put_back', code: '', atMs: 5 } })).state).toBe('done');
    // Still on the old version, or offline on the new one: not done.
    expect(follow(step(), m('a')).state).toBe('updating');
    expect(follow(step(), m('a', { build: '0.3.50', online: false })).state).toBe('updating');
    // A put-back said after this send still fails it.
    expect(follow(step(), m('a', { build: '0.3.49', update: { version: '0.3.50', stage: 'put_back', code: '', atMs: 30 } })).state).toBe('failed');
  });

  it('sees a machine counted done go back: a put-back said later, or an older version again, never only away or newer', () => {
    const done = step({ state: 'done' });
    expect(wentBack(done, m('a', { build: '0.3.50' }))).toBe(false);
    expect(wentBack(done, m('a', { build: '0.3.50', update: { version: '0.3.50', stage: 'put_back', code: '', atMs: 30 } }))).toBe(true);
    expect(wentBack(done, m('a', { build: '0.3.49' }))).toBe(true);
    expect(wentBack(done, m('a', { build: '0.3.49', online: false }))).toBe(false);
    expect(wentBack(done, m('a', { build: '0.3.51' }))).toBe(false);
    // An earlier attempt's put-back is not this one's, and a step not done is never said to go back.
    expect(wentBack(done, m('a', { build: '0.3.50', update: { version: '0.3.50', stage: 'put_back', code: '', atMs: 5 } }))).toBe(false);
    expect(wentBack(step(), m('a', { build: '0.3.49' }))).toBe(false);
  });

  it('marks the machines after a stop as never asked, and leaves the rest as they are', () => {
    const list: FleetStep[] = [step({ state: 'done' }), step({ state: 'failed' }), step({ state: 'waiting' }), step({ state: 'waiting' })];
    expect(stopAfter(list, 1).map((s) => s.state)).toEqual(['done', 'failed', 'not_sent', 'not_sent']);
  });
});
