import { useEffect, useState } from 'react';
import { t } from '../i18n';
import { isRegistryKind, plainText } from '../net/agentKinds';
import { canSelfUpdate } from '../net/agentSelfUpdate';
import type { FleetMachine } from '../net/agentSelfUpdateAll';
import type { MachineModel } from '../net/view';
import { SelfUpdateList, type SelfUpdateKind, type SelfUpdates } from './AgentSelfUpdate';
import { SelfUpdateAllDialog } from './AgentSelfUpdateAll';
import { Icon } from './Icon';
import { Button } from './kit';

// ADR-0166 item 6, t-5518 step 2: an agent's own updater is run from its machine's page (#/machines/<id>), where the machine is, not
// from Settings; Settings → Agents links there. What a machine has is asked when its view opens (or when "Update all agents" is pressed), never in
// the background.

/** What asks a machine for its agents, and runs their own updaters. */
export interface AgentUpdates {
  loadKinds: (node: string) => Promise<readonly { kind: string; name: string; installed?: boolean }[]>;
  selfUpdates: SelfUpdates;
}

/** The agents installed on a machine that run their own updater: not the plain terminal, not the public list's untested ones; one row
 *  per kind, by name. */
export function updateKinds(list: readonly { kind: string; name: string; installed?: boolean }[]): SelfUpdateKind[] {
  const seen = new Set<string>();
  return list
    .filter((k) => k.installed && k.kind && k.kind !== 'shell' && !isRegistryKind(k.kind) && !seen.has(k.kind) && (seen.add(k.kind), true))
    .map((k) => ({ kind: k.kind, name: k.name }))
    .sort((a, b) => plainText(a.name || a.kind).localeCompare(plainText(b.name || b.kind)) || a.kind.localeCompare(b.kind));
}

/** A machine's page: its agents' Check and Update, and "Update all" (the list Settings → Agents had). Nothing when the machine does
 *  not run agents' own updaters. */
export function MachineAgentUpdates({ machine, updates }: { machine: MachineModel; updates: AgentUpdates }) {
  const [kinds, setKinds] = useState<SelfUpdateKind[] | 'loading' | 'failed'>('loading');
  const able = canSelfUpdate(machine);
  const { loadKinds } = updates;
  useEffect(() => {
    if (!able) return undefined;
    let live = true;
    setKinds('loading');
    loadKinds(machine.id).then((list) => { if (live) setKinds(updateKinds(list)); }, () => { if (live) setKinds('failed'); });
    return () => { live = false; };
  }, [able, machine.id, loadKinds]);
  if (!able) return null;
  const { selfUpdates } = updates;
  return (
    <div className="kit-card grid gap-2 p-4" data-machine-agent-updates={machine.id}>
      {kinds === 'loading' ? <p className="muted m-0 text-sm" role="status">{t('agents-loading')}</p>
        : kinds === 'failed' ? <p className="muted m-0 text-sm" role="status">{t('machine-agent-updates-failed')}</p>
        : kinds.length === 0 ? <p className="muted m-0 text-sm">{t('machine-agent-updates-none')}</p>
        : <SelfUpdateList machine={machine} kinds={kinds} actions={selfUpdates.actions} log={selfUpdates.log} finished={selfUpdates.finished ?? []} />}
    </div>
  );
}

/** "Update all agents" on every machine that runs agents' own updaters, when there are two or more. Pressed, it asks each one what it
 *  has (a machine that does not answer is left out), then opens the dialog that shows every plan before anything runs. */
export function UpdateAllAgentsButton({ machines, updates }: { machines: readonly MachineModel[]; updates: AgentUpdates }) {
  const [fleet, setFleet] = useState<FleetMachine[] | 'asking'>();
  const able = machines.filter(canSelfUpdate);
  if (able.length < 2) return null;
  const open = async () => {
    setFleet('asking');
    const got = await Promise.all(able.map(async (m): Promise<FleetMachine | undefined> => {
      try {
        return { id: m.id, name: m.name, kinds: updateKinds(await updates.loadKinds(m.id)) };
      } catch {
        return undefined;
      }
    }));
    setFleet(got.filter((m): m is FleetMachine => !!m && m.kinds.length > 0));
  };
  return (
    <>
      <Button disabled={fleet === 'asking'} onClick={() => void open()} data-update-all-agents>
        <Icon name="download" className="size-3.5" />{t('self-update-all')}
      </Button>
      {Array.isArray(fleet) && fleet.length > 0 && <SelfUpdateAllDialog machines={fleet} actions={updates.selfUpdates.actions}
        finished={updates.selfUpdates.finished ?? []} onClose={() => setFleet(undefined)} />}
      {/* No machine answered with an agent it can update: said, so the press is never silent. */}
      {Array.isArray(fleet) && fleet.length === 0 && <span className="muted text-sm" role="status">{t('machine-agent-updates-none-anywhere')}</span>}
    </>
  );
}
