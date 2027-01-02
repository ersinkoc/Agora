// ADR-0019 Amendment C, C2 and C3 step 1 (t-5509 slice 3): the releases your Agora knows of, in the owner's window. The hub checks the
// release host itself (C1) and names the newer releases it knows of in `ReleaseList.available`; `ReleaseKeep` makes it download one
// with the same checks as `agora hub releases add`. The hub offers both only to the owner of the whole hub (`hub.releases.check.v1` in
// its `Welcome`). Pure but for the one access the window registers (`useRegisterHubRelease`) and the view it keeps.

import { useEffect, useSyncExternalStore } from 'react';
import { mayBeDone } from './errorText';
import type { CommandBody } from './live';
import { channelOf, compareVersions, versionShape } from './nodeUpdate';
import { isMachinesHash, settingsSectionOf } from './paletteExtras';
import type { agora } from '../gen/agora.js';

export const HUB_RELEASES_CHECK_CAPABILITY = 'hub.releases.check.v1';

/** How long after "Check now" the window lists again: the hub's check runs on its own, so the first answer does not wait for it. */
export const CHECK_WAIT_MS = 20_000;

/** What the window shows: the newest release kept and newer than the hub (`ready`), else the newest one it only knows of
 *  (`available`). `phase` is what this window is doing now; `failure` the locale key of its last refusal; `none` that "Check now"
 *  found nothing newer. */
export interface HubReleaseView {
  hubVersion: string;
  available?: string;
  ready?: string;
  desktopStable?: string;
  /** The hub keeps no release at all (Machines says so). */
  noneKept?: boolean;
  /** The releases it keeps, when there are any. */
  kept?: agora.v1.IReleaseEntry[];
  phase: 'idle' | 'checking' | 'keeping';
  failure?: string;
  none?: boolean;
}

/** The newest version in `entries` newer than `hubVersion`, or `undefined`. */
export function newestAbove(entries: readonly agora.v1.IReleaseEntry[], hubVersion: string): string | undefined {
  if (!versionShape(hubVersion)) return undefined;
  return entries
    .map((e) => e.version ?? '')
    .filter((v) => versionShape(v) && compareVersions(v, hubVersion) > 0)
    .sort((a, b) => compareVersions(b, a))[0];
}

/** The view a `ReleaseList` answer gives: a kept release newer than the hub is ready (it waits for the hub's own update); else the
 *  newest one only known is available. */
export function viewOf(list: agora.v1.IReleaseListResult): HubReleaseView {
  const hubVersion = list.hubVersion ?? '';
  const ready = newestAbove(list.releases ?? [], hubVersion);
  const available = newestAbove(list.available ?? [], hubVersion);
  // A preview can be the newest release in the list. Keep the highest stable separately for stable desktop apps.
  const desktopStable = newestAbove([...(list.releases ?? []), ...(list.available ?? [])]
    .filter((entry) => channelOf(entry.version ?? '') === 'stable'), '0.0.0');
  return { hubVersion, ready, available: available && (!ready || compareVersions(available, ready) > 0) ? available : undefined, desktopStable, ...(list.releases?.length ? { kept: list.releases } : { noneKept: true }), phase: 'idle' };
}

/** The locale key for a refused keep (`CommandError`'s code and parameters). */
export function keepFailureKey(error: unknown): string {
  // t-18853: nobody answered: it may be kept, or the download may still run.
  if (mayBeDone(error)) return 'release-uncertain';
  const e = error as { code?: string; params?: Record<string, string> } | undefined;
  switch (e?.code) {
    case 'node.policy_denied': return e.params?.rule === 'release_check_off' ? 'release-failed-off' : 'release-failed';
    case 'update.busy': return 'release-failed-busy';
    case 'update.feed_unreachable': return 'release-failed-unreachable';
    case 'update.not_available': return 'release-failed-gone';
    case 'update.signature':
    case 'update.manifest':
    case 'update.checksum':
    case 'update.channel': return 'release-failed-check';
    case 'update.too_large': return 'release-failed-size';
    default: return 'release-failed';
  }
}

type Command = (node: string, body: CommandBody) => Promise<agora.v1.CommandOk.$Properties>;

/** The hub's list (which also wakes its check, at most every 10 minutes) and its keep of one version. */
export interface HubReleaseAccess {
  list(): Promise<agora.v1.IReleaseListResult>;
  keep(version: string): Promise<void>;
}

export function hubReleaseAccess(command: Command): HubReleaseAccess {
  return {
    async list() {
      const ok = await command('', { releaseList: { channel: '' } });
      if (!ok.releaseList) throw { code: 'protocol.invalid_message' };
      return ok.releaseList;
    },
    async keep(version) {
      const ok = await command('', { releaseKeep: { version } });
      if (!ok.releaseKeep) throw { code: 'protocol.invalid_message' };
    },
  };
}

// The window's one access and view, registered by the app for the owner of the whole hub; absent otherwise.
let access: HubReleaseAccess | undefined;
let view: HubReleaseView | undefined;
let generation = 0;
let recheck: ReturnType<typeof setTimeout> | undefined;
const listeners = new Set<() => void>();
const changed = () => { for (const l of [...listeners]) l(); };
const set = (next: HubReleaseView | undefined) => { view = next; changed(); };
const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };

/** Lists again and shows `failure` with the answer; a later registration (or none) drops it. `none`: say so when nothing newer is
 *  known. A list that fails leaves the view as it was. */
async function refresh({ none = false, failure, phase = 'idle' }: { none?: boolean; failure?: string; phase?: HubReleaseView['phase'] } = {}): Promise<void> {
  const a = access;
  const g = generation;
  if (!a) return;
  try {
    const next = viewOf(await a.list());
    if (g !== generation) return;
    set({ ...next, phase, failure, none: none && !next.ready && !next.available ? true : undefined });
  } catch {
    if (g === generation && view) set({ ...view, phase, failure });
  }
}

/** "Check now": lists at once (waking the hub's check), then again after [`CHECK_WAIT_MS`]. */
export function checkNow(): void {
  if (!access || !view || view.phase !== 'idle') return;
  set({ ...view, phase: 'checking', failure: undefined, none: undefined });
  void refresh({ phase: 'checking' });
  clearTimeout(recheck);
  const g = generation;
  recheck = setTimeout(() => { if (g === generation) void refresh({ none: true }); }, CHECK_WAIT_MS);
}

/** "Get it": the hub downloads and keeps `version`; the answer comes when it is kept (up to 45 minutes). */
export async function keepRelease(version: string): Promise<void> {
  const a = access;
  if (!a || !view || view.phase === 'keeping') return;
  clearTimeout(recheck);
  const g = ++generation;
  set({ ...view, phase: 'keeping', failure: undefined, none: undefined });
  let failure: string | undefined;
  try { await a.keep(version); } catch (e) { failure = keepFailureKey(e); }
  if (g === generation) await refresh({ failure });
}

export const useHubRelease = (): HubReleaseView | undefined => useSyncExternalStore(subscribe, () => view, () => view);
/** The view now, and a listener for its changes (outside React: tests). */
export const hubReleaseView = (): HubReleaseView | undefined => view;
export const subscribeHubRelease = subscribe;

/** Sets the access and the view at once (the gallery's screens and tests); `undefined` clears both. */
export function setHubRelease(a: HubReleaseAccess | undefined, v?: HubReleaseView): void {
  generation += 1;
  clearTimeout(recheck);
  access = a;
  set(a ? v : undefined);
}

/** The app's one line: registers the access while the hub offers it to this window, and lists once. */
export function useRegisterHubRelease(command: Command | undefined, offered: boolean): void {
  useEffect(() => {
    if (!command || !offered) return undefined;
    setHubRelease(hubReleaseAccess(command));
    void refresh();
    return () => setHubRelease(undefined);
  }, [command, offered]);
}

/** Machines and Settings › About and updates show the release line themselves: no toast over them (agent-224's review). */
export const releaseShownInline = (hash: string): boolean =>
  isMachinesHash(hash) || settingsSectionOf(hash) === 'about' || hash === '#/gallery/settings/about';

// The toast: once per version on this device, until "Later" (kept on this device) or "Open".
const LATER_KEY = 'agora.releaseLater';
export function laterVersion(): string | undefined {
  try { return localStorage.getItem(LATER_KEY) ?? undefined; } catch { return undefined; }
}
export function remindLater(version: string): void {
  try { localStorage.setItem(LATER_KEY, version); } catch { /* a device may refuse storage */ }
}
