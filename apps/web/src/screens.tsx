import type { AgentUpdates, MachineKind } from './components/MachineAgentUpdates';
import type { WorkspaceActions } from './components/WorkspaceCleanup';
import type { UpdateActions } from './net/nodeUpdate';
import type { SelfUpdateActions, SelfUpdates } from './components/AgentSelfUpdate';
import { actionBytes as selfUpdateActionBytes, addLine, SELF_UPDATE_CAPABILITY, type SelfUpdateAction, type SelfUpdateFinished, type SelfUpdateLine } from './net/agentSelfUpdate';
import { type HelperGrant } from './components/HelperGrants';
import { NetworkView } from './components/NetworkView';
import { usePhone } from './phone/PhoneFrame';
import { useMachineHealth } from './shell/MachineHealth';
import type { PauseActions } from './components/PauseAgents';
import { machinePartHash, machinesHash } from './net/paletteExtras';
import { MACHINE_PARTS, MACHINE_PART_KEYS, machineItem, machinesTabHash, type MachinePart, type MachinesFleetPage } from './shell/machineItem';
import { MachinesTabs } from './shell/MachinesTabs';
import { FleetJobs } from './components/DeferredMachineJobs';
import { MachinePlansPage } from './components/DeferredMachinePlans';
import { visible } from './net/hidden';
import type { PairingUi } from './components/Pairing';
import { DetailTabs, Pill } from './components/kit';
import { OsTile } from './components/machineFacts';
import { offlineWord } from './components/JoinAgain';
import type { MachineModel } from './net/view';
import { loadedDemo } from './demoData';
import { useCallback, useMemo, useState } from 'react';
import { t } from './i18n';
import { type AgentTileModel } from './model';
import { PageFrame } from './pages/PageFrame';

// The pages live in `pages/`; their old import path stays.
export { AuditPage, DevicePage } from './settings/DeferredSettings';
export type { MyDevice } from './pages/DevicePage';
export { Focus } from './pages/Focus';
export { SignInCard, SignInPage } from './pages/SignIn';

export const once = <T,>(make: () => T): (() => T) => { let made: { value: T } | undefined; return () => (made ??= { value: make() }).value; };

/** ADR-0166 in the gallery: the machine's plan for an agent's own updater (hashed here as a machine would), a run whose lines arrive one
 * by one, and its end. Nothing is sent anywhere. */
const demoUpdaters: Record<string, { program: string; from: string; to: string }> = {
  'claude-code': { program: 'claude', from: '2.1.341', to: '2.1.400' },
  codex: { program: 'codex', from: '0.9.0', to: '0.9.1' },
  antigravity: { program: 'agy', from: '1.5.24', to: '1.5.29' },
  wrongstack: { program: 'wstack', from: '1.8.7', to: '1.8.8' },
};
let demoRuns = 0;
export function useDemoSelfUpdates(): SelfUpdates {
  const [finished, setFinished] = useState<SelfUpdateFinished[]>([]);
  const [log, setLog] = useState(new Map<string, SelfUpdateLine[]>());
  const actions = useMemo<SelfUpdateActions>(() => ({
    plan: async (node, kind, check, allowWhileRunning) => {
      // t-6307: Claude Code installed with npm 12, whose update npm would make without its install script: refused, with the command.
      if (kind === 'claude-code' && !check) {
        throw { code: 'agent.update.no_updater', params: { kind, detail: 'npm_scripts', package: '@anthropic-ai/claude-code', allowed: 'canvas' } };
      }
      // t-5518 (1): each agent its own program and version; the fake chat agent has no updater of its own.
      const demo = demoUpdaters[kind];
      if (!demo) throw { code: 'agent.update.no_updater', params: { kind } };
      const program = demo.program;
      const action: SelfUpdateAction = {
        nodeId: node, kind, check, executable: `/home/you/.local/bin/${program}`, argv: check ? [program, 'update', '--check'] : [program, 'update'],
        fromVersion: demo.from, allowWhileRunning,
      };
      return { action, running: kind === 'codex' ? ['agent-4'] : [], hash: new Uint8Array(await crypto.subtle.digest('SHA-256', selfUpdateActionBytes(action) as BufferSource)) };
    },
    start: async (node, plan) => {
      const updateId = `su-${Date.now()}-${demoRuns++}`;
      const to = demoUpdaters[plan.action.kind]?.to ?? plan.action.fromVersion;
      const words = ['Checking for updates...', `Current version: ${plan.action.fromVersion}`, plan.action.check ? `Update available: ${to}` : `Updated to ${to}`];
      words.forEach((line, i) => setTimeout(() => setLog((l) => addLine(l, { updateId, seq: i + 1, line })), 300 * (i + 1)));
      // t-5518: Antigravity on the build server no longer starts after its update, so "Update all" ends with mixed results.
      const broke = node === 'build' && plan.action.kind === 'antigravity' && !plan.action.check;
      setTimeout(() => setFinished((f) => [...f, {
        node, updateId, kind: plan.action.kind, check: plan.action.check, from: plan.action.fromVersion,
        to: broke ? '' : plan.action.check ? plan.action.fromVersion : to,
        code: broke ? 'agent.update.probe_failed' : '', detail: broke ? 'no_longer_starts' : '', exitCode: 0,
      }]), 1500);
      return updateId;
    },
  }), []);
  return { actions, log, finished };
}

/** t-5518 step 2, for screenshots (`#/machines[/<id>]` or the shell's Machines with `?demo-agent-updates`): every online demo machine runs
 *  its agents' own updaters, as Settings' demo does. Nothing is sent. */
export const demoAgentUpdates = () => { try { return new URLSearchParams(location.search).has('demo-agent-updates'); } catch { return false; } };
export const withAgentUpdates = <M extends { online: boolean; capabilities?: readonly string[] }>(list: readonly M[]): M[] =>
  list.map((m) => (m.online ? { ...m, capabilities: [...(m.capabilities ?? []), SELF_UPDATE_CAPABILITY] } : m));
// t-6441: as a real machine lists them, Antigravity and WrongStack each twice, a terminal kind and a chat kind running one program.
const demoUpdateKinds = once((): readonly MachineKind[] => [
  ...loadedDemo().demoSettingsKinds.slice(0, 2),
  { kind: 'antigravity', name: 'Antigravity', installed: true, level: 2, program: 'agy' },
  { ...loadedDemo().demoSettingsKinds[2]!, program: 'agy' },
  { ...loadedDemo().demoSettingsKinds[3]!, program: 'wstack' },
  { kind: 'wrongstack-acp', name: 'WrongStack', installed: true, level: 3, program: 'wstack' },
  ...loadedDemo().demoSettingsKinds.slice(4),
]);
export function useDemoAgentUpdates(): AgentUpdates {
  const selfUpdates = useDemoSelfUpdates();
  const loadKinds = useCallback(async (node: string) => (node === 'laptop' || node === 'blackview' ? demoUpdateKinds() : demoUpdateKinds().slice(0, 4)), []);
  const loadVersions = useCallback<NonNullable<AgentUpdates['loadVersions']>>(async (node) => ({
    versions: (await loadKinds(node)).flatMap(({ kind, updateCheck }) => {
      const demo = demoUpdaters[kind];
      if (!demo) return [];
      return [{ kind, source: kind === 'codex' ? 1 : 2, detectedVersion: demo.from, checkSupported: !!updateCheck,
        ...(updateCheck ? { lastCheck: { atMs: loadedDemo().demoSettingsNow, outcome: 2, offeredVersion: demo.to }, lastUpdate: { atMs: loadedDemo().demoSettingsNow - 86_400_000 } } : {}) }];
    }),
  }), [loadKinds]);
  return useMemo(() => ({ loadKinds, loadVersions, selfUpdates }), [loadKinds, loadVersions, selfUpdates]);
}

const NO_PHONE_MACHINES: readonly MachineModel[] = [];

// `pairing`: an owner's session (requests to join are shown here in full, not floating); `onStart` / `onNewTerminal`: a live link.
export function MachinesPage({ machines, agents = [], onBack, backLabel, onForget, focus, part = 'overview', fleetPage, onNavigate, pairing, onStart, onNewTerminal, heldGrants, revokeHeld, live, workspaces, updates, rename, restart, hubCanPlainRestart, owner, confirmAddressFirst, agentUpdates, pauses }: { pauses?: PauseActions; agentUpdates?: AgentUpdates; rename?: (id: string, name: string) => Promise<string | undefined>;
  /** t-6183: the owner's window (the demo's too), shown how to join a machine again. */
  owner?: boolean; confirmAddressFirst?: boolean; restart?: (node: string) => Promise<void>; hubCanPlainRestart?: boolean; focus?: string;
  /** S7c (t-11055): with `focus`, the machine's part the address names (`#/machines/<id>/<part>`), Overview when none. */
  part?: MachinePart; fleetPage?: MachinesFleetPage; onNavigate?: (hash: string) => void; machines: readonly MachineModel[]; agents?: readonly AgentTileModel[]; onBack: () => void; backLabel?: string; onForget?: (ids: string[], refuseReturn: boolean) => Promise<Map<string, string | undefined>>; pairing?: PairingUi; onStart?: (node: string) => void; onNewTerminal?: (node: string) => void; heldGrants?: (machine: string) => Promise<HelperGrant[]>; revokeHeld?: (machine: string, grant: HelperGrant) => Promise<void>; live?: boolean; workspaces?: WorkspaceActions; updates?: UpdateActions }) {
  const phone = usePhone();
  // Keep the CPU reading streak while moving from All to Overview; a fresh detail hook would forget the previous reading.
  const phoneHealth = useMachineHealth(phone ? machines : NO_PHONE_MACHINES);
  const selected = machines.find((machine) => machine.id === focus);
  const all = !selected ? machineItem(focus, machines.map(m => m.id)) : undefined;
  const tab = fleetPage ?? (all?.all === 'plans' ? 'plans' : 'health');
  const fleetView = !selected && (fleetPage !== undefined || all?.all === 'plans');
  const visit = (hash: string) => { if (onNavigate) onNavigate(hash); else window.location.hash = hash; };
  const tabs = !selected && (fleetView || all?.all !== undefined) ? <MachinesTabs current={tab} href={machinesTabHash} onSelect={page => visit(machinesTabHash(page))} /> : null;
  // An empty list during reconnect is not evidence that the machine has gone. Plans and Map are list addresses too.
  const missing = live && !selected && machineItem(focus).id !== undefined;
  return (
    <PageFrame wide title={selected ? visible(selected.name) : t('machines-title')} navigation={phone ? tabs : undefined}
      onBack={selected ? () => { window.location.hash = machinesHash(); } : onBack}
      backLabel={selected ? t('shell-all-machines') : backLabel}>
      {/* S7c (t-11055, ADR-0024 Amendment C): a chosen machine has the window's tabs (Overview, Updates, Permissions, Settings last),
          one row that scrolls sideways and folds nothing into a menu; each tab is the window's address, and draws that part alone. */}
      {/* What the card's head said (its system, online or not, Hub or Standby), as the window's head says it; its name is the title and its
          facts are Overview's. */}
      {missing && <p role="status" data-missing-machine="" className="kit-card m-0 text-sm">
        {t('machine-missing')} <a className="link" href={machinesHash()}>{t('shell-all-machines')}</a>
      </p>}
      {selected && <div className="machine-page-head" data-machine-head="">
        <OsTile os={selected.os} />
        {(selected.hubLocal || selected.following) && <Pill tone="accent">{t(selected.hubLocal ? 'shell-machine-hub' : 'shell-machine-standby')}</Pill>}
        {live !== false && <Pill tone={selected.online ? 'finished' : 'plain'}>{selected.online ? t('machine-online') : offlineWord(selected)}</Pill>}
      </div>}
      {selected && <DetailTabs label={t('machine-tabs', { name: visible(selected.name) })} current={part}
        tabs={MACHINE_PARTS.map((p) => ({ id: p, label: t(MACHINE_PART_KEYS[p]), settings: p === 'settings', href: machinePartHash(selected.id, p) }))}
        attrs={(p) => ({ 'data-machine-part': p })} />}
      {!phone && !fleetView && tabs}
      <NetworkView machines={machines} agents={agents} hubName={window.location.host} onForget={onForget} focus={focus} part={selected ? part : undefined} pairing={pairing} owner={owner} confirmAddressFirst={confirmAddressFirst} onStart={onStart} onNewTerminal={onNewTerminal} heldGrants={heldGrants} revokeHeld={revokeHeld} live={live} workspaces={workspaces} updates={updates} rename={rename} restart={restart} hubCanPlainRestart={hubCanPlainRestart} agentUpdates={agentUpdates} pauses={pauses}
        phoneHealth={phone ? phoneHealth : undefined}
        compactList={phone && !selected && all?.all === 'health' ? { openMachine: (id, part = 'overview') => visit(machinePartHash(id, part)), health: phoneHealth } : undefined}
        fleetLines={fleetView} list={fleetView ? { updates: tab === 'updates', openMachine: (id, page) => visit(machinePartHash(id, page)),
          head: (fleetAction, addAction) => <div className="machine-fleet-page__actions">{tab !== 'updates' && fleetAction}{addAction}</div>,
          body: (_, updatesBody, now = 0) => <>{!phone && tabs}<div className="machine-fleet-page__body" data-machines-tab={tab}>
            {tab === 'jobs' ? <FleetJobs machines={machines} agents={agents} now={now} live={live !== false} onOpenMachine={id => visit(machinesHash(id))} />
              : tab === 'updates' ? updatesBody : <MachinePlansPage fleet={agents} machines={machines} />}
          </div></>,
        } : undefined} />
    </PageFrame>
  );
}
