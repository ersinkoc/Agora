// ADR-0019 Amendment A (t-645), for screenshots (`#/machines` with `?demo-update` in the address): the demo machines run 0.3.49, take
// updates from the hub and name their release target (the first updates itself, the second is set to but does not); the demo hub keeps
// 0.3.50. Nothing is sent.
import type { HubReleaseAccess, HubReleaseView } from './net/hubRelease';
import type { UpdateActions } from './net/nodeUpdate';
import type { MachineModel } from './net/view';

export const demoUpdate = () => { try { return new URLSearchParams(location.search).has('demo-update'); } catch { return false; } };
/** ADR-0019 Amendment C, C0 (t-5509): `?demo-update=none`, a hub that keeps no release (Machines says so, and offers nothing). */
const demoNoneKept = () => { try { return new URLSearchParams(location.search).get('demo-update') === 'none'; } catch { return false; } };
/** ADR-0019 Amendment C, C3c (t-5509), with `?demo-release=ready|available` as well: `?demo-everything`, a hub that can restart into
 *  0.3.51 and runs on the first machine, so Machines offers "Update everything" (the machines run 0.3.50; nothing comes back updated). */
export const demoEverything = () => { try { return new URLSearchParams(location.search).has('demo-everything'); } catch { return false; } };
/** t-601, with `?demo-lan` as well: one more Mac, out of reach for two and a half minutes since its update said `restarting`. */
const demoLan = () => { try { return new URLSearchParams(location.search).has('demo-lan'); } catch { return false; } };

const TARGETS: Record<string, string> = { linux: 'x86_64-unknown-linux-gnu', macos: 'aarch64-apple-darwin', windows: 'x86_64-pc-windows-msvc' };

/** The demo machines as machines that take updates from the hub; the first updates itself (t-645 step 4), the second is set to but
 *  does not (it runs without a service that restarts into an update). */
export function withDemoUpdates(ms: readonly MachineModel[]): MachineModel[] {
  let i = 0;
  return ms.map((m) => {
    if (!m.online || !TARGETS[m.os]) return m;
    const auto = i === 0 ? { updateAuto: 'stable' } : i === 1 ? { updateAuto: 'stable', updateAutoOff: 'supervisor' } : {};
    const everything = demoEverything() ? { build: '0.3.50', ...(i === 0 ? { hubLocal: true } : {}) } : {};
    i += 1;
    return { ...m, build: '0.3.49', takesUpdates: true, releaseTarget: TARGETS[m.os], updateChannel: 'stable', ...auto, ...everything };
  }).concat(demoLan() ? [lanMac(Date.now())] : []);
}

/** The Mac `?demo-lan` adds: it restarted into 0.3.50 and has not come back (the window's Local Network hint, t-601). */
function lanMac(now: number): MachineModel {
  const atMs = now - 150_000;
  return { id: 'studio', name: 'Studio Mac', os: 'macos', online: false, agentsRunning: 1, lastSeenMs: atMs, build: '0.3.49', takesUpdates: true,
    releaseTarget: TARGETS.macos, updateChannel: 'stable', update: { version: '0.3.50', stage: 'restarting', code: '', atMs } };
}

const enc = new TextEncoder();
const demoEntry = (version: string) => ({
  version,
  channel: 'stable',
  manifest: enc.encode(`{"format":1,"version":"${version}"}\n`),
  targets: Object.values(TARGETS).map((target) => ({ target, file: `agora-${target}`, size: 31_000_000, sha256: 'a'.repeat(64) })),
});
let demoHubVersion = '0.3.50';
const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));
/** `?demo-everything`: the demo hub also keeps 0.3.51 and restarts into it. */
export const demoEverythingActions: UpdateActions = {
  releases: async () => ({ hubVersion: demoHubVersion, releases: [demoEntry('0.3.50'), demoEntry('0.3.51')] }),
  update: async () => { await pause(300); },
  keep: async () => { await pause(1000); },
  restartHub: async () => { await pause(300); demoHubVersion = '0.3.51'; return '0.3.51'; },
};
export const demoUpdateActions: UpdateActions = {
  releases: async () => (demoNoneKept() ? { hubVersion: '0.3.50', releases: [] } : {
    hubVersion: '0.3.50',
    releases: [{
      version: '0.3.50',
      channel: 'stable',
      manifest: enc.encode('{"format":1,"version":"0.3.50"}\n'),
      targets: Object.values(TARGETS).map((target) => ({ target, file: `agora-${target}`, size: 31_000_000, sha256: 'a'.repeat(64) })),
    }],
  }),
  update: async () => { await new Promise((r) => setTimeout(r, 300)); },
};

/** ADR-0019 Amendment C (t-5509 slice 3), for screenshots: `?demo-release=available|ready|keeping|off|none` gives the release notice the
 *  owner's window shows (the demo hub runs 0.3.50; 0.3.51 is known or kept). "Get it" takes a second and keeps it. Nothing is sent. */
export const demoRelease = (): string | undefined => { try { return new URLSearchParams(location.search).get('demo-release') ?? undefined; } catch { return undefined; } };

export function demoHubRelease(mode: string): { access: HubReleaseAccess; view: HubReleaseView } {
  let kept = mode === 'ready';
  const entry = { version: '0.3.51', channel: 'stable' };
  const access: HubReleaseAccess = {
    list: async () => ({ hubVersion: '0.3.50', releases: kept ? [entry] : [], available: kept || mode === 'none' ? [] : [entry] }),
    keep: async () => {
      await new Promise((r) => setTimeout(r, 1000));
      if (mode === 'off') throw { code: 'node.policy_denied', params: { rule: 'release_check_off' } };
      kept = true;
    },
  };
  const view: HubReleaseView = mode === 'ready' ? { hubVersion: '0.3.50', ready: '0.3.51', phase: 'idle' }
    : mode === 'none' ? { hubVersion: '0.3.50', phase: 'idle', none: true }
    : { hubVersion: '0.3.50', available: '0.3.51', phase: mode === 'keeping' ? 'keeping' : 'idle',
      failure: mode === 'off' ? 'release-failed-off' : undefined };
  return { access, view };
}
