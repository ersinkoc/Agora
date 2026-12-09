// ADR-0019 Amendment A (t-645), for screenshots (`#/machines` with `?demo-update` in the address): the demo machines run 0.3.49, take
// updates from the hub and name their release target (the first updates itself, the second is set to but does not); the demo hub keeps
// 0.3.50. Nothing is sent.
import type { UpdateActions } from './net/nodeUpdate';
import type { MachineModel } from './net/view';

export const demoUpdate = () => { try { return new URLSearchParams(location.search).has('demo-update'); } catch { return false; } };
/** ADR-0019 Amendment C, C0 (t-5509): `?demo-update=none`, a hub that keeps no release (Machines says so, and offers nothing). */
const demoNoneKept = () => { try { return new URLSearchParams(location.search).get('demo-update') === 'none'; } catch { return false; } };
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
    i += 1;
    return { ...m, build: '0.3.49', takesUpdates: true, releaseTarget: TARGETS[m.os], updateChannel: 'stable', ...auto };
  }).concat(demoLan() ? [lanMac(Date.now())] : []);
}

/** The Mac `?demo-lan` adds: it restarted into 0.3.50 and has not come back (the window's Local Network hint, t-601). */
function lanMac(now: number): MachineModel {
  const atMs = now - 150_000;
  return { id: 'studio', name: 'Studio Mac', os: 'macos', online: false, agentsRunning: 1, lastSeenMs: atMs, build: '0.3.49', takesUpdates: true,
    releaseTarget: TARGETS.macos, updateChannel: 'stable', update: { version: '0.3.50', stage: 'restarting', code: '', atMs } };
}

const enc = new TextEncoder();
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
