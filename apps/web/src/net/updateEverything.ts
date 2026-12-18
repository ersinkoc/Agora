// ADR-0019 Amendment C, C3c (t-5509): "Update everything" from the owner's window. Your Agora gets the release first (`ReleaseKeep`,
// unless it keeps it), then the machine it runs on takes it (a signed `NodeUpdate`, the one the hub lets run ahead of it), then your
// Agora restarts into it (`HubRestart`, under `agora supervise hub`), and once it answers on the new version the other machines follow
// one at a time (the whole-fleet run of decision 8, `FleetUpdate`). The window offers it only to the owner of the whole hub, from a hub
// that offers `hub.restart.v1`, with its machine online and taking updates; otherwise the release line says to run `agora update` there.
// This file is the plain part: which machine is the hub's, what the restart's outcome is, and what the other machines are offered.
import { compareVersions, offerFor, updatable, versionShape, type UpdateOffer } from './nodeUpdate';
import type { agora } from '../gen/agora.js';
import type { MachineModel } from './view';

export const HUB_RESTART_CAPABILITY = 'hub.restart.v1';

/** How the window follows the restart: how often it asks your Agora's version again, how long after the restart's answer an older
 *  version is read as put back even without a seen drop (the supervisor's 60 s and a start), and when it stops waiting at all. */
/** `machineMs` (t-10673): once your Agora answers on the new version, how long its row waits for its machine to connect again before it
 *  says, calmly, that it has not yet (default [`NODE_BACK_WITHIN_MS`]). */
export interface HubTiming { pollMs: number; verdictMs: number; giveUpMs: number; machineMs?: number }
export const HUB_TIMING: HubTiming = { pollMs: 3_000, verdictMs: 120_000, giveUpMs: 300_000 };

/** The machine "Update everything" updates first: the hub's own (`hubLocal`), online and taking updates. */
export function everythingHome(machines: readonly MachineModel[], hubMachine?: string): MachineModel | undefined {
  const home = machines.find((m) => (hubMachine ? m.id === hubMachine : m.hubLocal));
  return home && updatable(home) ? home : undefined;
}

/** What your Agora's version says after it answered the restart into `version`. On it or newer: `done`. An older one only after the
 *  link was seen to drop since the answer, or once the supervisor's wait is surely over: `put_back`; before that the old program may
 *  still be answering while it exits. Nothing new for too long: `gone`. Otherwise `wait`. */
export function hubVerdict(version: string, hubVersion: string | undefined, sawDrop: boolean, sinceAnswerMs: number, timing: HubTiming = HUB_TIMING):
  'done' | 'put_back' | 'gone' | 'wait' {
  if (hubVersion && versionShape(hubVersion) && compareVersions(hubVersion, version) >= 0) return 'done';
  if (hubVersion && versionShape(hubVersion) && (sawDrop || sinceAnswerMs >= timing.verdictMs)) return 'put_back';
  return sinceAnswerMs >= timing.giveUpMs ? 'gone' : 'wait';
}

/** The other machines' offers once your Agora runs `hubVersion`: each updatable machine but the hub's own, with the newest kept release
 *  it fits (never newer than your Agora), in the order they are listed. */
export async function othersOffered(
  machines: readonly MachineModel[],
  releases: readonly agora.v1.IReleaseEntry[],
  hubVersion: string,
  home: string,
): Promise<{ machine: MachineModel; offer: UpdateOffer }[]> {
  const out: { machine: MachineModel; offer: UpdateOffer }[] = [];
  for (const m of machines) {
    if (m.id === home || !updatable(m)) continue;
    const offer = await offerFor(releases, m.build ?? '', m.releaseTarget ?? '', m.updateChannel ?? '', hubVersion);
    if (offer) out.push({ machine: m, offer });
  }
  return out;
}
