// ADR-0019 Amendment C (t-5509 slice 3): what the owner's window makes of the hub's list, its refusals, "Check now" and "Get it".
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { agora } from '../gen/agora.js';
import {
  CHECK_WAIT_MS, checkNow, hubReleaseAccess, hubReleaseView, releaseShownInline, keepFailureKey, keepRelease, newestAbove, setHubRelease, subscribeHubRelease,
  viewOf, type HubReleaseAccess, type HubReleaseView,
} from './hubRelease';

const entry = (version: string): agora.v1.IReleaseEntry => ({ version, channel: version.includes('-') ? 'preview' : 'stable' });

afterEach(() => { setHubRelease(undefined); vi.useRealTimers(); });

describe('the hub list in the window', () => {
  it('takes the newest version above the hub and nothing that is not a version', () => {
    expect(newestAbove([entry('0.3.67'), entry('0.3.70'), entry('nope'), entry('0.3.60')], '0.3.66')).toBe('0.3.70');
    expect(newestAbove([entry('0.3.66'), entry('0.3.60')], '0.3.66')).toBeUndefined();
    expect(newestAbove([entry('0.3.70')], '')).toBeUndefined();
  });

  it('shows a kept release newer than the hub as ready, else the newest known one as available', () => {
    expect(viewOf({ hubVersion: '0.3.66', releases: [entry('0.3.66')], available: [entry('0.3.67')] }))
      .toEqual({ hubVersion: '0.3.66', ready: undefined, available: '0.3.67', desktopStable: '0.3.67', kept: [entry('0.3.66')], phase: 'idle' });
    // Kept and waiting for the hub's own update: ready, and the same or an older known one is not offered again.
    expect(viewOf({ hubVersion: '0.3.66', releases: [entry('0.3.67')], available: [entry('0.3.67')] }))
      .toEqual({ hubVersion: '0.3.66', ready: '0.3.67', available: undefined, desktopStable: '0.3.67', kept: [entry('0.3.67')], phase: 'idle' });
    // A newer one known after that: both.
    expect(viewOf({ hubVersion: '0.3.66', releases: [entry('0.3.67')], available: [entry('0.3.68')] }))
      .toEqual({ hubVersion: '0.3.66', ready: '0.3.67', available: '0.3.68', desktopStable: '0.3.68', kept: [entry('0.3.67')], phase: 'idle' });
    expect(viewOf({ hubVersion: '0.3.66' })).toEqual({ hubVersion: '0.3.66', ready: undefined, available: undefined, desktopStable: undefined, noneKept: true, phase: 'idle' });
  });

  it('says each refusal in its own words', () => {
    expect(keepFailureKey({ code: 'node.policy_denied', params: { rule: 'release_check_off' } })).toBe('release-failed-off');
    expect(keepFailureKey({ code: 'node.policy_denied', params: { rule: 'other' } })).toBe('release-failed');
    expect(keepFailureKey({ code: 'update.busy' })).toBe('release-failed-busy');
    expect(keepFailureKey({ code: 'update.feed_unreachable', params: { status: 'unreachable' } })).toBe('release-failed-unreachable');
    expect(keepFailureKey({ code: 'update.not_available' })).toBe('release-failed-gone');
    expect(keepFailureKey({ code: 'update.too_large' })).toBe('release-failed-size');
    expect(keepFailureKey({ code: 'update.checksum' })).toBe('release-failed-check');
    expect(keepFailureKey({ code: 'update.signature' })).toBe('release-failed-check');
    expect(keepFailureKey({ code: 'internal' })).toBe('release-failed');
    expect(keepFailureKey(undefined)).toBe('release-failed');
    // t-18853: an answer that was lost says nothing about the download; a command that never left was not done.
    for (const e of [{ code: 'node.timeout', params: {} }, { code: 'hub.unreachable' }, { code: 'node.offline', params: {}, unanswered: true }]) expect(keepFailureKey(e)).toBe('release-uncertain');
    expect(keepFailureKey({ code: 'node.offline', params: {}, unanswered: false })).toBe('release-failed');
  });

  it('shows no toast where the line is drawn inline: Machines and Settings › About and updates', () => {
    for (const h of ['#/machines', '#/machines/b', '#/device/about', '#/settings/about', '#/gallery/settings/about']) expect(releaseShownInline(h), h).toBe(true);
    for (const h of ['#/', '#/device', '#/device/agents', '#/board']) expect(releaseShownInline(h), h).toBe(false);
  });

  it('asks the hub for the whole list and to keep one version', async () => {
    const sent: unknown[] = [];
    const a = hubReleaseAccess(async (node, body) => {
      sent.push([node, body]);
      return 'releaseList' in body ? { releaseList: { hubVersion: '0.3.66' } } : { releaseKeep: { release: entry('0.3.67') } };
    });
    expect((await a.list()).hubVersion).toBe('0.3.66');
    await a.keep('0.3.67');
    expect(sent).toEqual([['', { releaseList: { channel: '' } }], ['', { releaseKeep: { version: '0.3.67' } }]]);
  });
});

/** A hub whose list is `lists` in turn (the last one again after that) and whose keep answers `keep`. */
function fakeHub(lists: agora.v1.IReleaseListResult[], keep: () => Promise<void> = async () => undefined) {
  let n = 0;
  const access: HubReleaseAccess = {
    list: vi.fn(async (): Promise<agora.v1.IReleaseListResult> => lists[Math.min(n++, lists.length - 1)] ?? {}),
    keep: vi.fn(keep),
  };
  return access;
}

const idle = (over: Partial<HubReleaseView>): HubReleaseView => ({ hubVersion: '0.3.66', phase: 'idle', ...over });

describe('"Get it" and "Check now"', () => {
  it('keeps the release, then lists again and shows it ready', async () => {
    const hub = fakeHub([{ hubVersion: '0.3.66', releases: [entry('0.3.67')] }]);
    setHubRelease(hub, idle({ available: '0.3.67' }));
    const seen: HubReleaseView[] = [];
    const stop = subscribeHubRelease(() => { const v = hubReleaseView(); if (v) seen.push(v); });
    await keepRelease('0.3.67');
    stop();
    expect(hub.keep).toHaveBeenCalledWith('0.3.67');
    expect(seen[0]).toMatchObject({ phase: 'keeping', available: '0.3.67' });
    expect(seen.at(-1)).toMatchObject({ phase: 'idle', ready: '0.3.67', available: undefined, failure: undefined });
  });

  it('keeps a refusal in sight after the new list', async () => {
    const hub = fakeHub([{ hubVersion: '0.3.66', available: [entry('0.3.67')] }], async () => { throw { code: 'update.busy' }; });
    setHubRelease(hub, idle({ available: '0.3.67' }));
    await keepRelease('0.3.67');
    expect(hubReleaseView()).toMatchObject({ phase: 'idle', available: '0.3.67', failure: 'release-failed-busy' });
  });

  it('checks now: "Checking…" until it lists again, then says when nothing newer was found', async () => {
    vi.useFakeTimers();
    const hub = fakeHub([{ hubVersion: '0.3.66' }]);
    setHubRelease(hub, idle({}));
    checkNow();
    await vi.advanceTimersByTimeAsync(0);
    expect(hubReleaseView()).toMatchObject({ phase: 'checking' });
    // A second press while it checks asks nothing more.
    checkNow();
    expect(hub.list).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(CHECK_WAIT_MS);
    expect(hub.list).toHaveBeenCalledTimes(2);
    expect(hubReleaseView()).toMatchObject({ phase: 'idle', none: true });
  });

  it('drops an answer that comes after the access was taken away', async () => {
    let release: (() => void) | undefined;
    const hub = fakeHub([{ hubVersion: '0.3.66', releases: [entry('0.3.67')] }], () => new Promise<void>((r) => { release = r; }));
    setHubRelease(hub, idle({ available: '0.3.67' }));
    const keeping = keepRelease('0.3.67');
    setHubRelease(undefined);
    release?.();
    await keeping;
    expect(hubReleaseView()).toBeUndefined();
    expect(hub.list).not.toHaveBeenCalled();
  });

  it('cancels checkNow recheck timer and ignores stale list responses once keepRelease starts', async () => {
    vi.useFakeTimers();
    let resolveList!: (v: agora.v1.IReleaseListResult) => void;
    let resolveKeep!: () => void;
    let listCalls = 0;
    let kept = false;
    const hub: HubReleaseAccess = {
      list: vi.fn(() => {
        listCalls += 1;
        if (listCalls === 1) return new Promise<agora.v1.IReleaseListResult>((r) => { resolveList = r; });
        return Promise.resolve({ hubVersion: '0.3.66', releases: kept ? [entry('0.3.67')] : [] });
      }),
      keep: vi.fn(() => new Promise<void>((r) => { resolveKeep = () => { kept = true; r(); }; })),
    };

    setHubRelease(hub, idle({ available: '0.3.67' }));
    checkNow();
    const keeping = keepRelease('0.3.67');
    expect(hubReleaseView()?.phase).toBe('keeping');

    resolveList({ hubVersion: '0.3.66', available: [entry('0.3.67')] });
    await Promise.resolve();
    await Promise.resolve();
    expect(hubReleaseView()?.phase).toBe('keeping');

    await vi.advanceTimersByTimeAsync(CHECK_WAIT_MS);
    expect(hubReleaseView()?.phase).toBe('keeping');
    expect(hub.list).toHaveBeenCalledTimes(1);

    resolveKeep();
    await keeping;
    expect(hubReleaseView()).toMatchObject({ phase: 'idle', ready: '0.3.67' });
  });
});
