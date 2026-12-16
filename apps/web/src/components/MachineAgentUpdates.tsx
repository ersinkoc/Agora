import { useEffect, useRef, useState } from 'react';
import type { agora } from '../gen/agora';
import { t } from '../i18n';
import { isRegistryKind, plainText } from '../net/agentKinds';
import { canSelfUpdate } from '../net/agentSelfUpdate';
import type { FleetMachine } from '../net/agentSelfUpdateAll';
import type { MachineModel } from '../net/view';
import { AgentVersionEvidence, SelfUpdateList, type SelfUpdateKind, type SelfUpdates } from './AgentSelfUpdate';
import { SelfUpdateAllDialog } from './AgentSelfUpdateAll';
import { Icon } from './Icon';
import { Button } from './kit';

// ADR-0166 item 6, t-5518 step 2: an agent's own updater is run from its machine's page (#/machines/<id>), where the machine is, not
// from Settings; Settings → Agents links there. What a machine has is asked when its view opens (or when "Update all agents" is pressed), never in
// the background.

/** A kind as a machine lists it (`AgentKind`): `program` is what it runs (empty from an older machine), `level` its integration level. */
export interface MachineKind { kind: string; name: string; installed?: boolean; program?: string; level?: number;
  /** ADR-0166 Amendment A: the machine would plan the kind's own update, and a check of it (both false from an older machine). */
  selfUpdate?: boolean; updateCheck?: boolean }

/** What asks a machine for its agents, and runs their own updaters. */
export interface AgentUpdates {
  loadKinds: (node: string) => Promise<readonly MachineKind[]>;
  loadVersions?: (node: string) => Promise<agora.v1.IAgentVersionsResult | null | undefined>;
  selfUpdates?: SelfUpdates;
}

/** `IntegrationLevel.L1_MANIFEST`: a terminal kind, the one whose `[process] launch` names the program its `[update]` runs. */
const L1_MANIFEST = 2;
const programKey = (row: MachineKind) => row.program && !isRegistryKind(row.kind) ? `program\n${row.program}` : `kind\n${row.kind}`;

/** The agents installed on a machine that run their own updater: not the plain terminal, not the public list's untested ones; one row
 *  per kind, by name. t-6441: kinds that run one program (a terminal kind and its chat kind, such as WrongStack's `wrongstack` and
 *  `wrongstack-acp`) are one row, since one update replaces the program under both. That row's updater is the terminal kind: the
 *  machine takes the program its `[update]` runs from `[process] launch`, which a chat kind has not, so the chat kind's own plan is
 *  always refused. A machine that names no program keeps one row per kind.
 *  ADR-0166 Amendment A: once a machine says which kinds it would update (`selfUpdate` on any of them), a row shows only where one of
 *  its kinds says it, that kind is its updater, and Check shows only where that kind says `updateCheck`. A machine that says it of
 *  none (an older one) keeps the rule above, with Check on every row. */
export function updateKinds(list: readonly MachineKind[]): SelfUpdateKind[] {
  const says = list.some((k) => k.selfUpdate);
  const seen = new Set<string>();
  const rows = new Map<string, { kind: MachineKind; names: string[] }>();
  for (const k of list) {
    if (!k.installed || !k.kind || k.kind === 'shell' || isRegistryKind(k.kind) || seen.has(k.kind)) continue;
    seen.add(k.kind);
    const key = programKey(k);
    const row = rows.get(key);
    if (!row) { rows.set(key, { kind: k, names: [k.name] }); continue; }
    if (!row.names.includes(k.name)) row.names.push(k.name);
    if (says ? k.selfUpdate && !row.kind.selfUpdate : k.level === L1_MANIFEST && row.kind.level !== L1_MANIFEST) row.kind = k;
  }
  return [...rows.values()]
    .filter(({ kind }) => !says || kind.selfUpdate)
    .map(({ kind, names }) => ({ kind: kind.kind, name: names.map((n) => plainText(n || kind.kind, 40)).join(' · '), ...(says ? { check: !!kind.updateCheck } : {}) }))
    .sort((a, b) => plainText(a.name || a.kind).localeCompare(plainText(b.name || b.kind)) || a.kind.localeCompare(b.kind));
}

/** A machine's page: its agents' Check and Update, and "Update all" (the list Settings → Agents had). Nothing when the machine does
 *  not run agents' own updaters. */
export function MachineAgentUpdates({ machine, updates }: { machine: MachineModel; updates: AgentUpdates }) {
  const [kinds, setKinds] = useState<readonly MachineKind[] | 'loading' | 'failed'>('loading');
  const [reply, setReply] = useState<agora.v1.IAgentVersionsResult | 'loading' | undefined>('loading');
  const [reload, setReload] = useState(0);
  const { loadKinds, loadVersions, selfUpdates } = updates;
  const able = !!selfUpdates && canSelfUpdate(machine);
  const show = able || !!loadVersions;
  let lastRun: string | undefined;
  for (const run of selfUpdates?.finished ?? []) if (run.node === machine.id) lastRun = run.updateId;
  useEffect(() => {
    if (!show) return undefined;
    let live = true;
    setKinds('loading');
    loadKinds(machine.id).then((list) => { if (live) setKinds(list); }, () => { if (live) setKinds('failed'); });
    return () => { live = false; };
  }, [show, machine.id, loadKinds]);
  useEffect(() => {
    if (!loadVersions) return undefined;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    setReply('loading');
    const read = async (retries: number) => {
      try {
        const answer = await loadVersions(machine.id);
        if (!active) return;
        setReply(answer?.refreshing && retries === 0 ? {} : answer ?? undefined);
        // The first read may start a bounded probe on the machine. Poll only while it is in flight.
        if (answer?.refreshing && retries > 0) timer = setTimeout(() => void read(retries - 1), 1000);
      } catch {
        // Older nodes refuse the query. Leave the version evidence unknown.
        if (active) setReply(undefined);
      }
    };
    void read(10);
    return () => { active = false; clearTimeout(timer); };
  }, [loadVersions, machine.id, lastRun, reload]);
  if (!show) return null;
  const report = reply === 'loading' ? undefined : reply;
  const versions = loadVersions ? new Map<string, agora.v1.IAgentVersionInfo>() : undefined;
  if (!report?.refreshing) for (const row of report?.versions ?? []) if (row.kind) versions?.set(row.kind, row);
  const listed = typeof kinds === 'string' ? [] : kinds;
  const updating = able ? updateKinds(listed) : [];
  const activeKinds = new Set(updating.map((row) => row.kind));
  const activePrograms = new Set(listed.filter((row) => activeKinds.has(row.kind)).map(programKey));
  const other = new Map<string, MachineKind>();
  if (versions) for (const row of listed) {
    const key = programKey(row);
    if (!row.installed || !row.kind || row.kind === 'shell' || isRegistryKind(row.kind) || activePrograms.has(key)) continue;
    const first = other.get(key);
    if (!first || (!versions.get(first.kind)?.detectedVersion && versions.get(row.kind)?.detectedVersion)) other.set(key, row);
  }
  // A row with no action and nothing the machine knows of it (no version, no check, no update) says nothing, so it is not listed.
  const shown = [...other.values()].filter((row) => { const info = versions?.get(row.kind); return !!(info?.detectedVersion || info?.lastCheck || info?.lastUpdate); });
  return (
    <div className="kit-card grid gap-2 p-4" data-machine-agent-updates={machine.id}>
      {kinds === 'loading' ? <p className="muted m-0 text-sm" role="status">{t('agents-loading')}</p>
        : kinds === 'failed' ? <p className="muted m-0 text-sm" role="status">{t('machine-agent-updates-failed')}</p>
        : <>
          {updating.length > 0 && selfUpdates && <SelfUpdateList key={machine.id} machine={machine} kinds={updating} actions={selfUpdates.actions}
            log={selfUpdates.log} finished={selfUpdates.finished ?? []} versions={versions}
            reloadVersions={report ? () => setReload((value) => value + 1) : undefined}
            refreshing={!!loadVersions && (reply === 'loading' || !!report?.refreshing)} />}
          {shown.length > 0 && <ul className="m-0 grid list-none gap-2 p-0">
            {shown.map((row) => <li key={row.kind} className="install-row"><div className="min-w-0 break-words font-medium">
              {plainText(row.name || row.kind, 40)}<AgentVersionEvidence version={versions?.get(row.kind)} />
            </div></li>)}
          </ul>}
          {!updating.length && !shown.length && <p className="muted m-0 text-sm">{t('machine-agent-updates-none')}</p>}
        </>}
    </div>
  );
}

/** "Update all agents" on every machine that runs agents' own updaters, when there are two or more. Pressed, it asks each one what it
 *  has (a machine that does not answer is left out), then opens the dialog that shows every plan before anything runs. */
export function UpdateAllAgentsButton({ machines, updates }: { machines: readonly MachineModel[]; updates: AgentUpdates }) {
  const [fleet, setFleet] = useState<FleetMachine[] | 'asking'>();
  const askingRef = useRef(false);
  const openGen = useRef(0);
  const able = machines.filter(canSelfUpdate);
  const canOpen = able.length >= 2 && !!updates.selfUpdates;
  useEffect(() => {
    openGen.current++;
    askingRef.current = false;
    setFleet((prev) => (prev === 'asking' ? undefined : prev));
    return () => { openGen.current++; askingRef.current = false; };
  }, [canOpen]);
  const selfUpdates = updates.selfUpdates;
  if (!canOpen || !selfUpdates) return null;
  const open = async () => {
    if (askingRef.current) return;
    askingRef.current = true;
    const gen = ++openGen.current;
    setFleet('asking');
    try {
      const got = await Promise.all(able.map(async (m): Promise<FleetMachine | undefined> => {
        try {
          return { id: m.id, name: m.name, kinds: updateKinds(await updates.loadKinds(m.id)) };
        } catch {
          return undefined;
        }
      }));
      if (openGen.current !== gen) return;
      setFleet(got.filter((m): m is FleetMachine => !!m && m.kinds.length > 0));
    } finally {
      if (openGen.current === gen) askingRef.current = false;
    }
  };
  return (
    <>
      <Button disabled={fleet === 'asking'} onClick={() => void open()} data-update-all-agents>
        <Icon name="download" className="size-3.5" />{t('self-update-all')}
      </Button>
      {Array.isArray(fleet) && fleet.length > 0 && <SelfUpdateAllDialog machines={fleet} actions={selfUpdates.actions}
        finished={selfUpdates.finished ?? []} onClose={() => setFleet(undefined)} />}
      {/* No machine answered with an agent it can update: said, so the press is never silent. */}
      {Array.isArray(fleet) && fleet.length === 0 && <span className="muted text-sm" role="status">{t('machine-agent-updates-none-anywhere')}</span>}
    </>
  );
}
