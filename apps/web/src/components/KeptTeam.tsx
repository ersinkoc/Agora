// ADR-0174: a machine that keeps a newer team of a shared project than your Agora states acts on its own copy until your Agora's version
// passes it, or until its owner runs `agora team reset-kept` there. The owner's full window says so on the machine's row (one line per
// project) and on the project's Team tab (one line per machine), with the command to copy. Nobody else's window receives it.
import { t } from '../i18n';
import { isolated } from './pairChoice';
import { resetKeptCommand, type TeamRefusalV } from '../net/teamRefused';
import { roomKey } from '../net/chatRooms';
import { Callout, CopyChip } from './kit';

function KeptTeam({ r, title, machine }: { r: TeamRefusalV; title: string; machine: string }) {
  return <Callout tone="info" icon="warn" title={title}>
    <p className="m-0">{t('team-kept-why', { machine })}</p>
    <CopyChip text={resetKeptCommand(r.projectId)} oneLine />
  </Callout>;
}

const unknown = (r: TeamRefusalV) => r.kept === '0';

/** On a machine's row: each shared project whose team it keeps newer than your Agora's, by the name its agents give it (`projectNames`,
 *  keyed by `roomKey`), else its id. The command names the id. */
export function MachineKeptTeams({ kept, machine, names }: { kept?: readonly TeamRefusalV[]; machine: string; names?: ReadonlyMap<string, string> }) {
  if (!kept?.length) return null;
  return <div className="grid min-w-0 gap-2" data-kept-teams="">
    {kept.map((r) => {
      const project = isolated(names?.get(roomKey(r.projectId)) ?? r.projectId);
      const title = unknown(r) ? t('machine-kept-team-unknown', { project, hub: r.hub }) : t('machine-kept-team', { project, kept: r.kept, hub: r.hub });
      return <KeptTeam key={r.projectId} r={r} title={title} machine={isolated(machine)} />;
    })}
  </div>;
}

/** On a shared project's Team tab: each machine that keeps a newer team of it than your Agora's. `names` gives a machine's name by id. */
export function TeamKeptNotices({ refusals, names }: { refusals: readonly TeamRefusalV[]; names: ReadonlyMap<string, string> }) {
  if (refusals.length === 0) return null;
  return <div className="grid min-w-0 gap-2" data-team-kept="">
    {refusals.map((r) => {
      const machine = isolated(names.get(r.node) ?? r.node);
      const title = unknown(r) ? t('team-kept-newer-unknown', { machine, hub: r.hub }) : t('team-kept-newer', { machine, kept: r.kept, hub: r.hub });
      return <KeptTeam key={r.node} r={r} title={title} machine={machine} />;
    })}
  </div>;
}
