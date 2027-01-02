import { InitialConnection } from '../net/agentLife';
import { MachineHealthReasons, PhoneMachinesList } from './PhoneMachinesList';
import type { MachineHealth } from '../net/machineHealth';
import { StateAvatar } from './StateAvatar';
import { copyOrSay } from '../net/copyRefused';
import { MachineAgentUpdates, UpdateAllAgentsButton, type AgentUpdates } from './MachineAgentUpdates';
import { useContext, useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { StandbyFollowingLine, StandbyWarning, TunnelLine, takeOverItems, TakeOverConfirm, TakeOverLine, type TakeOverAsk } from './StandbyGrant';
import { useTakeOverAccess } from '../net/standbyGrant';
import { useStartGrantAccess } from '../net/startGrant';
import { StartGrantConfirm, StartGrantDialog, StartGrantLines, startGrantItems, useMachineStartGrants, type StartGrantAsk } from './StartGrants';
import { AutoTakeoverDialog, AutoTakeoverStrip } from './AutoTakeover';
import { shownState } from './StateBadge';
import { ColourSwatches, colourItems } from './ColourChoice';
import { assignMachineColours, chooseMachineColour, knownMachineIds, swatchColour, useMachineColours, type MachineColour } from '../net/machineColour';
import { canCleanWorkspaces } from '../net/workspaces';
import { WorkspaceCleanup, type WorkspaceActions } from './WorkspaceCleanup';
import { FleetUpdate } from './FleetUpdate';
import { UpdateEverything } from './UpdateEverything';
import { everythingHome } from '../net/updateEverything';
import { MachineUpdate } from './MachineUpdate';
import { MachineUpdateStatus } from './MachineUpdateStatus';
import { localNetworkHint, offerFor, releaseFor, updatable, updateErrorKey, type UpdateActions, type UpdateOffer } from '../net/nodeUpdate';
import { t } from '../i18n';
import { countedAgents } from '../net/counts';
import type { MenuItem } from '../layout/Menu';
import { contextMenu, openContextMenu } from '../layout/ContextMenu';
import { endedWithError, machineKey, type AgentTileModel } from '../model';
import { visible } from '../net/hidden';
import { bytesLabel, diskAlerts, isOld, type MachineModel } from '../net/view';
import { JoinAgain, offlineWord } from './JoinAgain';
import { RenameMachine } from './RenameMachine';
import { AGENTS_PAUSE_CAPABILITY } from '../net/agentsPause';
import { PauseAgentsDialog, PausePanel, type PauseActions } from './PauseAgents';
import { RestartMachine } from './RestartMachine';
import { keeperOlder, restartable } from '../net/nodeRestart';
import { ForgetMachines } from './ForgetMachines';
import { HelperGrants, type HelperGrant } from './HelperGrants';
import { Icon } from './Icon';
import { BrandMark, Button, Callout, ListRow, Pill, StatusPill, Tooltip } from './kit';
import { NoAskBadge } from './NoAskBadge';
import { SidebarNeeds } from '../office/sidebarNeeds';
import { PairCards, PairWindowControl, type PairingUi } from './Pairing';
import type { MachinePart } from '../shell/machineItem';
import type { MachineListLayout } from '../shell/place';
import { MachinesReleaseLine } from './ReleaseNotice';
import { useHubRelease } from '../net/hubRelease';
import { RootStepLines, RootStepNotice } from './RootStep';
import { AgentNamespacesNotice } from './AgentNamespaces';
import { MachineFacts, MachineName, OsTile } from './machineFacts';
import { MachineGauges } from './MachineGauges';
import { MachineAgentUse, hasUseRow } from './MachineAgentUse';
import { MachineJobs } from './DeferredMachineJobs';
import { isolated } from './pairChoice';
import { MachineKeptTeams } from './KeptTeam';
import { projectNames } from '../net/chatRooms';
import { machinePartHash, machinesHash } from '../net/paletteExtras';
import { openPlaceLink } from '../net/placeLink';
import { MachineFlow } from './MachineFlow';
import { MachineTypingLine } from './MachineTyping';
import { MachinesUpdates } from '../shell/MachinesUpdates';
import { useMachineDisclosure } from '../shell/machineDisclosure';

// My machines (redesign PR 9): every machine your Agora knows, as a card. What is connected now, what runs there, when it was last
// heard, and the two things to do on it. A machine that asks to join is a request card at the top, with the same two presses as
// everywhere. Nothing here moves on its own: the old diagram's animated links are gone (visual-language.md, "nothing decorative loops").
// ADR-0073: machines not seen for a day are listed apart, as old, folded; an offline machine can be forgotten, and the old ones cleaned
// up in one go (`onForget` absent: no such actions, as in the demo). `now` fixes the clock (the gallery); by default it ticks every 5 s.

/** What the hub's releases offer: to each machine, by its id. `noneKept` (ADR-0019 Amendment C, C0): the hub answered and keeps no
 *  release, so no machine can be updated from here. */
interface Offers { hubVersion: string; byMachine: Map<string, UpdateOffer>; noneKept: boolean }
// The last answer, so that Machines opened again draws its lines at once and no row moves under a finger (t-19033); it is asked anew each
// time. Kept by the connection's actions: with another hub, or the same one after a break, nothing of it is left.
// Not kept across a reload: a window loaded right on Machines may still move them once, which is better than an old answer.
const lastOffers = new WeakMap<UpdateActions, { key: string; offers: Offers }>();
/** What was offered for these very machines; of other ones only that nothing is kept still holds. */
function offersBefore(updates: UpdateActions | undefined, key: string): Offers | undefined {
  const last = updates && key ? lastOffers.get(updates) : undefined;
  return last && (last.key === key || last.offers.noneKept) ? last.offers : undefined;
}

export function NetworkView({ machines: all, agents, hubName, onForget, focus, part, fleetLines = false, list, compactList, phoneHealth, now: clock, pairing, onStart, onNewTerminal, heldGrants, revokeHeld, live: linkLive = true, workspaces, updates, hubMachine, rename, restart, hubCanPlainRestart = false, owner, confirmAddressFirst, agentUpdates, pauses }: {
  /** The phone's All page keeps the existing questions here; rows navigate to the machine rather than opening inline readers. */
  compactList?: { openMachine: (id: string, part?: MachinePart) => void; health: MachineHealth };
  /** Shared phone readings keep a sustained CPU warning across All and Overview. */
  phoneHealth?: MachineHealth;
  /** ADR-0166 item 6 (t-5518 step 2): the owner's updates of the agents on a machine, run from here; absent, not offered. */
  agentUpdates?: AgentUpdates;
  /** With `focus`: only this part of the machine's details, under the Machines place's own head and tabs (no card head). */
  part?: MachinePart;
  /** ADR-0024 Amendment C (S3): All machines in the Machines place, above its tabs: only the lines about every machine (Update all, the
   *  release, what is left to do as administrator, requests to join, standby), with their dialogs; the place has its own head, Add and
   *  machine rows, so the intro, the hub's summary, the add steps and the cards are left out. */
  fleetLines?: boolean;
  /** All reuses these dialogs and already-read offers; opening a row mounts no readers. */
  list?: MachineListLayout;
  /** ADR-0073 Amendment A (t-6196): the owner's rename of a machine (the hub keeps it); the answer is the error code, or undefined. */
  rename?: (id: string, name: string) => Promise<string | undefined>;
  /** ADR-0019 Amendment D (t-6297, t-6340): the owner's restart of a machine's Agora (or HubRestartPlain); rejects with the refusal's code. */
  restart?: (node: string) => Promise<void>;
  /** Whether the hub's Welcome carries `hub.restart.plain.v1` for the hub's own machine. */
  hubCanPlainRestart?: boolean;
  /** t-6183: the owner's window, shown how to join a machine again; when not said, an owner's session is one with `pairing`. */
  owner?: boolean;
  /** No signed address in the current snapshot. Only the standby can check its own saved copy. */
  confirmAddressFirst?: boolean;
  /** ADR-0119: the standing grants a machine keeps for other machines' agents, and ending one there. */
  heldGrants?: (machine: string) => Promise<HelperGrant[]>;
  revokeHeld?: (machine: string, grant: HelperGrant) => Promise<void>;
  /** t-5476: whether the window's link to the hub is up; while it is not, the held grants are neither read nor ended, quietly. */
  live?: boolean;
  focus?: string;
  machines: readonly MachineModel[];
  agents: readonly AgentTileModel[];
  hubName: string;
  onForget?: (ids: string[], refuseReturn: boolean) => Promise<Map<string, string | undefined>>;
  now?: number;
  // An owner's session: requests to join and the switch for new machines. Absent: the steps to add a machine are a hint only.
  pairing?: PairingUi;
  onStart?: (node: string) => void;
  onNewTerminal?: (node: string) => void;
  /** ADR-0064 decision 3: the owner's clean-up of a machine's workspaces (signed by this device). Absent: not offered. */
  workspaces?: WorkspaceActions;
  /** ADR-0019 Amendment A (t-645): the owner's updates of a machine from the hub's releases (signed by this device). Absent: not offered. */
  updates?: UpdateActions;
  /** ADR-0210: pausing agents before a restart, where this window may; the whole machine's only as its owner (section 8). */
  pauses?: PauseActions;
  /** The machine that runs the hub, when known otherwise than by the snapshot's mark: an update takes it last and says so. */
  hubMachine?: string;
}) {
  const view = useRef<HTMLDivElement>(null);
  const releaseOpener = useRef<HTMLButtonElement>(null);
  const machineFocus = (id: string) => document.getElementById(`machine-${id}`) ?? view.current;
  const [ticked, setTicked] = useState(() => Date.now());
  const [cleaning, setCleaning] = useState<{ machine: MachineModel; opener?: HTMLElement }>();
  // The release each machine can be updated to (from the hub's list, never newer than the hub), and the update opened from a machine's
  // menu: frozen when it is opened (the machine, the release and the hub's version), so the dialog outlives the machine's restart, a new
  // list and a put-back, and closes only when the person closes it.
  const [opened, setOpened] = useState<{ machine: MachineModel; offer: UpdateOffer; hubVersion: string; opener?: HTMLElement }>();
  // ADR-0086 Amendment B (t-947): a machine's permission to take over this Agora, being changed (the owner's window with this device's key).
  const takeOver = useTakeOverAccess();
  const [takingOver, setTakingOver] = useState<TakeOverAsk>();
  // ADR-0170 (t-5861 step 4): what the owner asked for on a card, and that card's list to read again after the change.
  const [starting, setStarting] = useState<{ ask: StartGrantAsk; reload: () => void }>();
  // ADR-0086 Amendment E (t-3558 S3b): automatic take-over being set up or turned off.
  const [autoTakeover, setAutoTakeover] = useState<{ off: boolean; opener: HTMLButtonElement }>();
  // The whole fleet (t-645 step 3): the machines with an offer, frozen when the dialog opens.
  const [fleet, setFleet] = useState<{ entries: { machine: MachineModel; offer: UpdateOffer }[]; hubVersion: string; autoStart?: boolean;
    actions?: UpdateActions; opener?: HTMLButtonElement | null }>();
  // ADR-0019 Amendment C, C3c (t-5509): "Update everything", frozen when it opens (the version, whether it is kept, your Agora's version,
  // its machine and the actions), so it outlives the restart: the window forgets the hub's offers from the drop until the new `Welcome`.
  const [everything, setEverything] = useState<{ version: string; kept: boolean; hubVersion: string; home: MachineModel;
    actions: UpdateActions & Required<Pick<UpdateActions, 'keep' | 'restartHub'>>; opener: HTMLButtonElement | null }>();
  const updateKey = all.filter(updatable).map((m) => `${m.id}:${m.build}:${m.releaseTarget}:${m.updateChannel}`).join('|');
  const [offers, setOffers] = useState(() => offersBefore(updates, updateKey));
  // On the window's first look at Machines the list it read at its start already says whether anything is kept.
  const firstRead = useHubRelease();
  // A release kept meanwhile ("Get it", here or in Settings) is known to it before the offers are read again.
  const noneKept = !firstRead?.ready && (offers ? offers.noneKept : !!updates && !!updateKey && !!firstRead?.noneKept);
  useEffect(() => {
    if (!updates || !updateKey) { setOffers(undefined); return; }
    let live = true;
    void updates.releases().then(async ({ releases, hubVersion }) => {
      const byMachine = new Map<string, UpdateOffer>();
      for (const m of all.filter(updatable)) {
        const o = await offerFor(releases, m.build ?? '', m.releaseTarget ?? '', m.updateChannel ?? '', hubVersion);
        if (o) byMachine.set(m.id, o);
      }
      const next = { hubVersion, byMachine, noneKept: releases.length === 0 };
      lastOffers.set(updates, { key: updateKey, offers: next });
      if (live) setOffers(next);
    }, () => { lastOffers.delete(updates); if (live) setOffers({ hubVersion: '', byMachine: new Map(), noneKept: false }); }); // nothing known, nothing awaited
    return () => { live = false; };
  }, [updates, updateKey, firstRead?.ready]); // eslint-disable-line react-hooks/exhaustive-deps -- a release kept from here ("Get it") is asked for anew
  const updating = opened ? (all.find((m) => m.id === opened.machine.id) ?? opened.machine) : undefined;
  // ADR-0019 Amendment A decision 9: the machine that runs from the hub's own home, as the hub marked it (or as the caller says).
  const hubHome = hubMachine ?? all.find((m) => m.hubLocal)?.id;
  // The rest of "Update everything" keeps the actions it was opened with (the window forgets the hub's offers across a reconnect).
  const fleetActions = fleet?.actions ?? updates;
  // Offered only with a hub that can restart into an update for this window, and its machine online and taking updates.
  const everythingHomeNow = updates?.keep && updates.restartHub ? everythingHome(all, hubHome) : undefined;
  const everythingFrom = everythingHomeNow && updates?.keep && updates.restartHub
    ? { home: everythingHomeNow, actions: { ...updates, keep: updates.keep, restartHub: updates.restartHub } } : undefined;
  const now = clock ?? ticked;
  // A machine link opens at the top of its details and moves focus to the selected machine. A part alone (S3, S7c) is drawn under its
  // head and tabs, which say what it is: the page is not scrolled past them.
  useEffect(() => {
    if (!focus) return;
    const card = document.getElementById(`machine-${focus}`);
    if (!part) card?.scrollIntoView?.({ block: 'start' });
    card?.focus({ preventScroll: true });
  }, [focus, all.length]); // eslint-disable-line react-hooks/exhaustive-deps -- a new part keeps the page where it is
  useEffect(() => { if (clock !== undefined) return; const id = setInterval(() => setTicked(Date.now()), 5000); return () => clearInterval(id); }, [clock]);
  const [adding, setAdding] = useState(false);
  const addPanel = useRef<HTMLElement>(null);
  const [forgetting, setForgetting] = useState<{ list: MachineModel[]; cleanup: boolean; opener?: HTMLElement }>();
  const [renaming, setRenaming] = useState<MachineModel | undefined>();
  // The machine whose restart dialog is open, by id: the dialog follows the live machine (its link going away and coming back).
  const [restarting, setRestarting] = useState<{ id: string; opener?: HTMLElement }>();
  const [pausing, setPausing] = useState<{ id: string; opener?: HTMLElement }>();
  const pausingMachine = pausing && all.find((x) => x.id === pausing.id);
  const restartingMachine = restarting && all.find((x) => x.id === restarting.id);
  // t-6183: a machine that needs to join again is the owner's to act on, so it stays among the cards however long it has been away.
  const isOldHere = (m: MachineModel) => isOld(m, now) && m.certEndedMs === undefined;
  const machines = all.filter((m) => !isOldHere(m));
  const old = all.filter(isOldHere);
  const live = countedAgents(agents);
  const keptNames = all.some((m) => m.keptTeams) ? projectNames(agents) : undefined;
  // t-11050: agents are counted as everywhere else, those not closed (an offline machine's too; its own card tells "N agents were running").
  const online = new Set(machines.filter((m) => m.online).map((m) => m.id));
  const initial = useContext(InitialConnection);
  const running = live.length;
  const totalMem = machines.reduce((n, m) => n + (m.memoryBytes ?? 0), 0);
  // ADR-0113 amendment: each machine's frame colour, as its agents' pane bars show it; offered only with two machines or more.
  const chosenColours = useMachineColours();
  const colourIds = knownMachineIds(all, agents);
  const frameColours = useMemo(() => assignMachineColours(colourIds, chosenColours), [colourIds.join('\u0000'), chosenColours]);
  const needs = live.filter((a) => a.state === 'needs-you').length;
  const lowDisks = diskAlerts(machines).length;
  // Showing the steps never opens the switch for new machines: only its own button does (main-window.md).
  const add = () => { setAdding(true); requestAnimationFrame(() => { addPanel.current?.scrollIntoView?.({ block: 'nearest' }); addPanel.current?.focus({ preventScroll: true }); }); };

  const selected = all.find((m) => m.id === focus);
  const focusedOnline = selected?.online ? selected : undefined;
  const sidebarNeeds = useContext(SidebarNeeds);
  const canAdd = owner ?? !!pairing;
  const cardActions = (m: MachineModel) => ({
    onRename: rename ? () => setRenaming(m) : undefined,
    onRestart: restart && restartable(m, hubCanPlainRestart) ? (opener?: HTMLElement) => setRestarting({ id: m.id, opener }) : undefined,
    onPause: pauses && canAdd && m.online && m.capabilities?.includes(AGENTS_PAUSE_CAPABILITY) ? (opener?: HTMLElement) => setPausing({ id: m.id, opener }) : undefined,
    onCleanUp: workspaces && canCleanWorkspaces(m) ? (opener?: HTMLElement) => setCleaning({ machine: m, opener }) : undefined,
    updateTo: offers?.byMachine.get(m.id)?.version,
    onUpdate: offers?.byMachine.has(m.id) ? (opener?: HTMLElement) => {
      const offer = offers.byMachine.get(m.id);
      if (offer) setOpened({ machine: m, offer, hubVersion: offers.hubVersion, opener });
    } : undefined,
  });
  // Before the offers are there, the list read at the window's start says whether the button will come: it stands in its place at once.
  const fleetComes = !offers && !!updates && !!firstRead?.kept && all.filter((m) => updatable(m)
    && releaseFor(firstRead.kept!, m.build!, m.releaseTarget!, m.updateChannel!, firstRead.hubVersion)).length > 1;
  const fleetButton = (fleetComes || (offers && offers.byMachine.size > 1)) && <Button disabled={!offers} onClick={(event) => offers && setFleet({
    opener: event.currentTarget,
    entries: all.flatMap((m) => { const offer = offers.byMachine.get(m.id); return offer ? [{ machine: m, offer }] : []; }),
    hubVersion: offers.hubVersion,
  })}><Icon name="download" />{t('fleet-update-open')}</Button>;
  const joinHead = useRef<HTMLDivElement>(null);
  const joinLines = useRef<HTMLDivElement>(null);
  const aboveJoin = useMemo(() => [joinHead, joinLines], []);
  const lines = !selected && <>
      <div className="machines-before-pairs" ref={joinLines}>
      <div className="machines__head">
        {/* t-11071: the intro keeps a readable width (16rem); the buttons wrap under it rather than squeezing it to a word a line. */}
        {!fleetLines && !compactList && <p className="muted m-0 min-w-0 flex-[1_1_16rem]">{t('machines-intro')}</p>}
        {!list && fleetButton}
        {!fleetLines && agentUpdates && linkLive && <UpdateAllAgentsButton machines={all.filter((m) => m.online)} updates={agentUpdates} />}
        {canAdd && !fleetLines && <Button variant="primary" aria-expanded={adding} aria-controls="machines-add" onClick={() => (adding ? setAdding(false) : add())}><Icon name="plus" />{t('machines-add')}</Button>}
      </div>

      {/* ADR-0019 Amendment C, C2 (t-5509 slice 3): a newer Agora your Agora knows of or keeps; the owner of the whole hub only. */}
      <MachinesReleaseLine machines={all} everythingButton={releaseOpener}
        onEverything={everythingFrom && ((version, kept, hubVersion) => setEverything({ version, kept, hubVersion, opener: releaseOpener.current, ...everythingFrom }))} />
      {/* ADR-0151 Amendment A (t-6046): the machines with one step as administrator left after an update. */}
      <RootStepLines machines={all} />
      {/* ADR-0019 Amendment C, C0 (t-5509): with no release kept the update items never show; this says why and what gives one. */}
      {noneKept && <p className="muted m-0 machines-updates-none">
        {t('machines-updates-none')} <code dir="ltr" className="machines-cmd whitespace-nowrap">{t('machines-updates-none-command')}</code>
      </p>}

      {canAdd && adding && <section id="machines-add" ref={addPanel} tabIndex={-1} aria-labelledby="machines-add-title" className="kit-card machines-add">
        <h2 id="machines-add-title" className="machines-add__title">{t('machines-add')}</h2>
        <ol className="machines-add__steps">
          <li><span>{t('machines-add-step-allow')}</span>{pairing && <PairWindowControl ui={pairing} />}</li>
          <li><span>{t('machines-add-step-run')}</span><code dir="ltr" className="machines-cmd">{t('machines-add-command')}</code></li>
          <li><span>{t('machines-add-step-compare')}</span></li>
        </ol>
      </section>}

      </div>
      {/* Watch the actual blocks above the cards, including the page's header slot. A new line, wrapped text or a new tab's
          actions needs no entry in a manually kept list; clocks and load replies at the same height leave readiness alone. */}
      {!!pairing?.cards.length && (sidebarNeeds
        ? <Button data-pair-in-sidebar="" className="justify-self-start" onClick={sidebarNeeds}>{t('pair-in-sidebar')}</Button>
        : <PairCards ui={pairing} wide now={clock} aboveBoxes={aboveJoin} />)}

      {!fleetLines && <section aria-label={t('network-hub')} className="kit-card hub-strip">
        {compactList ? <details className="machine-phone-summary"><summary title={t('network-hub')}>
          <BrandMark size="s" /><strong className="sr-only">{t('network-hub')}</strong>
          {!initial && <span className="hub-strip__stats" role="list" data-machine-stale={linkLive ? undefined : ""}>
            <PhoneStat value={linkLive ? <>{all.filter(m => m.online).length} <small>{t('machines-stat-of', { total: all.length })}</small></> : '—'} label={t('machines-stat-online', { total: all.length })} short={t('machine-phone-online')} />
            <PhoneStat value={running} label={t('machines-stat-agents', { count: running })} short={t('machine-phone-agents-short')} />
            <PhoneStat value={needs} label={t('machines-stat-needs', { count: needs })} short={t('machine-phone-needs')} needs={needs > 0} />
            <PhoneStat value={lowDisks} label={t('machines-stat-disks', { count: lowDisks })} short={t('machine-phone-disks')} needs={lowDisks > 0} />
          </span>}
          <Icon name="chevron" className="machine-phone-summary__arrow" />
        </summary>
          <div><strong>{t('network-hub')}</strong><code dir="ltr">{hubName}</code>{totalMem > 0 && <span>{t('machines-stat-memory')}: {bytesLabel(totalMem)}</span>}<p className="m-0">{t('machines-intro')}</p></div>
        </details> : <><BrandMark size="l" />
        <div className="grid min-w-0"><h2 className="hub-strip__name">{t('network-hub')}</h2><code dir="ltr" className="truncate text-xs text-muted">{hubName}</code></div>
        </>}
        {!compactList && !initial && <dl className="hub-strip__stats" data-machine-stale={linkLive ? undefined : ""}>
          <Stat value={linkLive ? <>{all.filter((m) => m.online).length} <small>{t('machines-stat-of', { total: all.length })}</small></> : '—'} label={t('machines-stat-online', { total: all.length })} short={compactList ? t('machine-phone-online') : undefined} />
          <Stat value={running} label={t('machines-stat-agents', { count: running })} short={compactList ? t('machine-phone-agents-short') : undefined} />
          <Stat value={needs} label={t('machines-stat-needs', { count: needs })} short={compactList ? t('machine-phone-needs') : undefined} needs={needs > 0} />
          {!compactList && totalMem > 0 && <Stat value={bytesLabel(totalMem)} label={t('machines-stat-memory')} />}
          {(compactList || lowDisks > 0) && <Stat value={lowDisks} label={t('machines-stat-disks', { count: lowDisks })} short={compactList ? t('machine-phone-disks') : undefined} needs={lowDisks > 0} />}
        </dl>}
      </section>}
      {/* ADR-0086 step 4 (t-947 4d-4): under the summary, only when no standby machine is up to date. */}
      <StandbyWarning machines={machines} />
      <AutoTakeoverStrip machines={machines} now={now} onSet={opener => setAutoTakeover({ off: false, opener })} onOff={opener => setAutoTakeover({ off: true, opener })} />

    </>;
  return <div ref={view} tabIndex={-1} className={list ? 'machines machines--list' : fleetLines ? 'machines machines--lines' : compactList ? 'machines machines--phone-list' : 'machines'}>
    <div className="machines-list-head" ref={joinHead}>{list?.head(fleetButton, canAdd ? <Button aria-expanded={adding} aria-controls={adding ? 'machines-add' : undefined} onClick={() => adding ? setAdding(false) : add()}><Icon name="plus" />{t('machines-add')}</Button> : undefined)}</div>
    {list ? <div className="machines machines--lines">{lines}</div> : lines}
    {list?.body?.((id, where) => {
      const m = all.find((machine) => machine.id === id);
      return m && <MachineListActions m={m} where={where} acts={{ ...cardActions(m), onStart, onNewTerminal }}
        takeOverMenu={takeOverItems(m, takeOver, setTakingOver)}
        onForget={onForget ? (opener) => setForgetting({ list: [m], cleanup: false, opener }) : undefined} />;
    }, list?.updates ? <MachinesUpdates fleetAction={fleetButton} stale={!linkLive}
      agentsAction={list.agentsAction ?? (agentUpdates && linkLive && <UpdateAllAgentsButton machines={all.filter(m => m.online)} updates={agentUpdates} />)}
      machineRows={all.map(m => {
        const acts = cardActions(m);
        return <section className="machine-updates-page__row machine-updates-page__row--machine" key={m.id} data-fleet-machine-update={m.id}>
          <div className="machine-updates-page__identity"><OsTile os={m.os} /><a href={machinePartHash(m.id, 'updates')} onClick={event => openPlaceLink(event, list?.openMachine ? () => list.openMachine?.(m.id, 'updates') : undefined)}>{visible(m.name)}</a>
          </div>
          <div className="machine-updates-page__facts"><b>{visible(m.build || '') || t('machine-updates-page-version-unknown')}</b>
            {acts.updateTo && <><span aria-hidden>→</span><b>{visible(acts.updateTo)}</b></>}
            {m.updateChannel && <span>{m.updateChannel === 'stable' ? t('machine-updates-page-stable') : m.updateChannel === 'preview' ? t('machine-updates-page-preview') : visible(m.updateChannel)}</span>}
            <span>{m.hubLocal && <>{t('shell-machine-hub')} · </>}{m.online ? t('machine-online') : offlineWord(m)}</span>
          </div>
          {m.update?.byPolicy && <div className="machine-updates-page__progress"><SelfUpdate m={m} /></div>}
          <div className="machine-updates-page__actions">
            {acts.onUpdate && acts.updateTo && <Button size="sm" aria-label={t('machine-updates-page-update-label', { name: visible(m.name), version: acts.updateTo })} disabled={!m.online || !linkLive} onClick={event => acts.onUpdate?.(event.currentTarget)}>{t('machine-updates-page-update')}</Button>}
            <a className="kit-btn kit-btn--sm machine-updates-page__details" href={machinePartHash(m.id, 'updates')} aria-label={t('machine-updates-page-details-label', { name: visible(m.name) })} onClick={event => openPlaceLink(event, list?.openMachine ? () => list.openMachine?.(m.id, 'updates') : undefined)}><span>{t('machine-updates-page-machine-details')}</span><Icon name="chevron" /></a>
          </div>
        </section>;
      })}
      agentRows={agentUpdates ? all.map(m => <section className="machine-updates-page__row" key={m.id} data-fleet-agent-update={m.id}>
        <div className="machine-updates-page__identity"><OsTile os={m.os} /><a href={machinePartHash(m.id, 'updates')} onClick={event => openPlaceLink(event, list?.openMachine ? () => list.openMachine?.(m.id, 'updates') : undefined)}>{visible(m.name)}</a>
          <span className="machine-updates-page__status">{m.online ? t('ide-status-agents', { count: agents.filter(a => machineKey(a) === m.id && !a.closed).length }) : offlineWord(m)}</span></div>
        {m.online && linkLive ? <div className="machine-updates-page__programs"><MachineAgentUpdates machine={m} updates={agentUpdates} /></div>
          : <p className="machine-pages__note">{t('machine-updates-page-held')}</p>}
      </section>) : <p className="machine-pages__empty">{t('machine-updates-page-unavailable')}</p>} /> : null, now)}
    {!fleetLines && (compactList && !selected ? <PhoneMachinesList machines={machines} agents={agents} health={compactList.health} now={now} live={linkLive} openMachine={compactList.openMachine}
      menu={m => contextMenu(t('machine-more', { name: visible(m.name) }), () => machineMenuItems(m, { ...cardActions(m), onStart, onNewTerminal,
        takeOver: takeOverItems(m, takeOver, setTakingOver) }))}
      controls={m => <MachineListActions m={m} where="phone" acts={{ ...cardActions(m), onStart, onNewTerminal }}
        onOpenMachine={compactList.openMachine}
        takeOverMenu={takeOverItems(m, takeOver, setTakingOver)}
        onForget={onForget ? opener => setForgetting({ list: [m], cleanup: false, opener }) : undefined} />}
      more={m => <MachineMenuButton m={m} acts={{ ...cardActions(m), onStart, onNewTerminal }} takeOverMenu={takeOverItems(m, takeOver, setTakingOver)}
        onForget={onForget ? opener => setForgetting({ list: [m], cleanup: false, opener }) : undefined} />}
      colour={m => { const colour = frameColours.get(m.id); return colourIds.length > 1 && m.online && colour ? <FrameColour machine={m} colour={colour} compact /> : null; }}
      notices={m => <PhoneMachineNotices machine={m} now={now} live={linkLive} openMachine={compactList.openMachine} />} /> : <ul className={selected ? 'm-0 grid list-none p-0' : 'machines__grid'}>
      {(selected ? [selected] : machines).map((m) => <li key={m.id}>
        <MachineCard m={m} health={phoneHealth} now={now} focused={focus === m.id} part={focus === m.id ? part : undefined} agents={agents.filter((a) => machineKey(a) === m.id)} keptNames={keptNames} share={totalMem > 0 && m.memoryBytes ? m.memoryBytes / totalMem : undefined} owner={canAdd} confirmAddressFirst={confirmAddressFirst} linkLive={linkLive} hubMachineName={all.find((x) => x.id === hubHome)?.name}
          onForget={onForget ? opener => setForgetting({ list: [m], cleanup: false, opener }) : undefined} onStart={onStart} onNewTerminal={onNewTerminal}
          {...cardActions(m)} pauses={pauses}
          colour={colourIds.length > 1 ? frameColours.get(m.id) : undefined}
          takeOverItems={takeOverItems(m, takeOver, setTakingOver)}
          onStartGrant={(ask, reload) => setStarting({ ask, reload })}
          held={heldGrants && revokeHeld ? { list: () => heldGrants(m.id), revoke: (g) => revokeHeld(m.id, g), live: linkLive } : undefined} />
      </li>)}
    </ul>)}
    {/* t-5518 step 2: the machine a link chose (Settings → Agents, the palette) shows its agents' updates under the cards. */}
    {focusedOnline && agentUpdates && linkLive && (!part || part === 'updates') && <section aria-label={t('machine-section-agent-updates')} className="kit-card grid gap-2">
      <h2 className="machine-section-title">{t('machine-section-agent-updates')}</h2>
      <MachineAgentUpdates key={focusedOnline.id} machine={focusedOnline} updates={agentUpdates} />
    </section>}

    {!selected && !fleetLines && old.length > 0 && <details className="kit-card machines-old">
      <summary className="cursor-pointer text-sm font-semibold">{t('old-machines-title', { count: old.length })}</summary>
      <p className="muted m-0 text-xs">{t('old-machines-explain')}</p>
      <ul className="m-0 grid list-none gap-1 p-0">
        {old.map((m) => <li key={m.id} className="flex flex-wrap items-center gap-x-3 gap-y-1">
          <OsTile os={m.os} />
          <span className="grid min-w-0 flex-1"><MachineName m={m} /><span className="text-xs text-muted"><MachineFacts m={m} now={now} /></span></span>
          <a className="kit-btn kit-btn--sm" href={machinesHash(m.id)} aria-label={t('machine-manage-name', { name: visible(m.name) })}>{t('shell-machine-manage')}</a>
          {onForget && <Button size="sm" variant="danger-ghost" onClick={(event) => setForgetting({ list: [m], cleanup: false, opener: event.currentTarget })}><Icon name="trash" className="size-3.5" />{t('forget-machine-action')}</Button>}
        </li>)}
      </ul>
      {onForget && <div className="flex justify-end"><Button onClick={(event) => setForgetting({ list: old, cleanup: true, opener: event.currentTarget })}>{t('old-machines-cleanup')}</Button></div>}
    </details>}
    {opened && updating && updates && <MachineUpdate machine={updating} agents={agents} offer={opened.offer} hubVersion={opened.hubVersion} hubMachine={hubHome} actions={updates}
      returnFocus={() => opened.opener ?? null} fallbackFocus={() => machineFocus(updating.id)} onClose={() => setOpened(undefined)} />}
    {fleet && fleetActions && <FleetUpdate machines={all} agents={agents} entries={fleet.entries} hubVersion={fleet.hubVersion} hubMachine={hubHome} actions={fleetActions} autoStart={fleet.autoStart}
      returnFocus={() => fleet.opener ?? null} fallbackFocus={() => view.current} onClose={() => setFleet(undefined)} />}
    {everything && <UpdateEverything {...everything} machines={all} agents={agents} live={linkLive}
      onMachines={(entries, hubVersion) => { setFleet({ entries, hubVersion, autoStart: true, actions: everything.actions, opener: everything.opener }); setEverything(undefined); }}
      returnFocus={() => everything.opener} fallbackFocus={() => view.current} onClose={() => setEverything(undefined)} />}
    {cleaning && workspaces && <WorkspaceCleanup machine={cleaning.machine} actions={workspaces}
      returnFocus={() => cleaning.opener ?? null} fallbackFocus={() => machineFocus(cleaning.machine.id)} onClose={() => setCleaning(undefined)} />}
    {takingOver && <TakeOverConfirm ask={takingOver} onClose={() => setTakingOver(undefined)} />}
    {starting?.ask.what === 'set' && <StartGrantDialog ask={starting.ask} onClose={() => setStarting(undefined)} onDone={starting.reload} />}
    {starting && starting.ask.what !== 'set' && <StartGrantConfirm ask={starting.ask} onClose={() => setStarting(undefined)} onDone={starting.reload} />}
    {autoTakeover && <AutoTakeoverDialog machines={machines} now={now} off={autoTakeover.off}
      returnFocus={() => autoTakeover.opener} fallbackFocus={() => view.current} onClose={() => setAutoTakeover(undefined)} />}
    {renaming && rename && <RenameMachine m={renaming} onRename={rename} onClose={() => setRenaming(undefined)} />}
    {restartingMachine && restart && <RestartMachine machine={restartingMachine} agents={agents} hubCanPlainRestart={hubCanPlainRestart} linkLive={linkLive} onRestart={restart}
      returnFocus={() => restarting?.opener ?? null} fallbackFocus={() => machineFocus(restartingMachine.id)} onClose={() => setRestarting(undefined)} />}
    {pausingMachine && pauses && <PauseAgentsDialog machine={pausingMachine} agents={agents} actions={pauses}
      returnFocus={() => pausing?.opener ?? null} fallbackFocus={() => machineFocus(pausingMachine.id)} onClose={() => setPausing(undefined)} />}
    {forgetting && onForget && <ForgetMachines machines={forgetting.list} now={now} cleanup={forgetting.cleanup} onForget={onForget}
      returnFocus={() => forgetting.opener ?? null} fallbackFocus={() => view.current} onClose={() => setForgetting(undefined)} />}
  </div>;
}

// One count in the strip: the number above its name (a `dl`, so the name is said first). Only "need you" is amber, and only above zero.
function Stat({ value, label, needs, short }: { value: ReactNode; label: string; needs?: boolean; short?: string }) {
  return <div className="hub-stat"><dt className={needs ? 'text-needs-you' : undefined}>{short ? <><span className="sr-only">{label}</span><span aria-hidden>{short}</span></> : label}</dt><dd>{value}</dd></div>;
}

/** Phrasing content inside the phone's native summary; the full labels stay in its accessible name. */
function PhoneStat({ value, label, needs, short }: { value: ReactNode; label: string; needs?: boolean; short: string }) {
  return <span className="hub-stat" role="listitem">
    <span className={`hub-stat__label ${needs ? 'text-needs-you' : 'text-muted'}`}><span className="sr-only">{label}</span><span aria-hidden>{short}</span></span>
    <span className="hub-stat__value font-semibold text-ink">{value}</span>
  </span>;
}

/** What a machine's menus can do; each is offered only where the window has it. */
export interface MachineActs {
  onStart?: (node: string) => void; onNewTerminal?: (node: string) => void; onCleanUp?: (opener?: HTMLElement) => void;
  /** ADR-0073 Amendment A (t-6196): the owner gives the machine a name of their own. */
  onRename?: () => void;
  updateTo?: string; onUpdate?: (opener?: HTMLElement) => void; takeOver?: MenuItem[];
  /** ADR-0019 Amendment D (t-6297): the owner restarts the machine's Agora (online, and it takes a restart from the window). */
  onRestart?: (opener?: HTMLElement) => void;
  /** ADR-0210: pausing all agents of the machine before a restart. */
  onPause?: (opener?: HTMLElement) => void;
}
/** Buttons only: no grant/resource readers are mounted by an inline row. The parent owns every existing question. */
function MachineListActions({ m, where, acts: a, onForget, takeOverMenu = [], onOpenMachine }: { m: MachineModel; where: 'row' | 'expanded' | 'phone'; acts: MachineActs; onForget?: (opener: HTMLElement) => void; takeOverMenu?: MenuItem[]; onOpenMachine?: (id: string) => void }) {
  const more = <MachineMenuButton m={m} acts={a} onForget={onForget} takeOverMenu={takeOverMenu} />;
  if (where === 'phone') return <div className="machine-card__actions">
    <a className="kit-btn kit-btn--sm kit-btn--ghost" href={machinesHash(m.id)} aria-label={t('machine-manage-name', { name: visible(m.name) })} title={t('machine-manage-name', { name: visible(m.name) })}
      {...contextMenu(t('machine-manage-name', { name: visible(m.name) }), () => [{ label: t('machine-manage-name', { name: visible(m.name) }), run: () => onOpenMachine?.(m.id) }])}
      onClick={event => openPlaceLink(event, onOpenMachine ? () => onOpenMachine(m.id) : undefined)}><Icon name="chevron" /></a>
    {m.online && a.onStart && <Button size="sm" variant="ghost" data-machine-start aria-label={t('machine-phone-start', { name: visible(m.name) })} title={t('machine-phone-start', { name: visible(m.name) })}
      {...contextMenu(t('machine-phone-start', { name: visible(m.name) }), () => [{ label: t('machine-phone-start', { name: visible(m.name) }), run: () => a.onStart?.(m.id) }])}
      onClick={() => a.onStart?.(m.id)}><Icon name="plus" /></Button>}
    {m.online && a.onNewTerminal && <Button size="sm" variant="ghost" data-machine-terminal aria-label={t('machine-phone-terminal', { name: visible(m.name) })} title={t('machine-phone-terminal', { name: visible(m.name) })}
      {...contextMenu(t('machine-phone-terminal', { name: visible(m.name) }), () => [{ label: t('machine-phone-terminal', { name: visible(m.name) }), run: () => a.onNewTerminal?.(m.id) }])}
      onClick={() => a.onNewTerminal?.(m.id)}><Icon name="terminal" /></Button>}
  </div>;
  if (where === 'row') return <div className="machine-list__actions">
    {m.online && a.onStart && <Tooltip text={t('machine-start-here')}><Button size="sm" data-machine-list-start onClick={() => a.onStart?.(m.id)}><Icon name="plus" /><span className="machine-list__start-label">{t('machine-start-here')}</span></Button></Tooltip>}
    {more}
  </div>;
  return <div className="machine-list__commands">
    {m.online && a.onNewTerminal && <Button size="sm" onClick={() => a.onNewTerminal?.(m.id)}><Icon name="terminal" />{t('machine-new-terminal')}</Button>}
    {m.online && a.onUpdate && a.updateTo && <Button size="sm" onClick={(e) => a.onUpdate?.(e.currentTarget)}><Icon name="download" />{t('machine-update-menu', { version: a.updateTo })}</Button>}
    {m.online && a.onPause && <Button size="sm" onClick={(e) => a.onPause?.(e.currentTarget)}><Icon name="clock" />{t('pause-menu')}</Button>}
    {m.online && a.onRestart && <Button size="sm" data-machine-list-restart onClick={(e) => a.onRestart?.(e.currentTarget)}><Icon name="refresh" />{t('machine-restart-menu')}</Button>}
    {m.online && a.onCleanUp && <Button size="sm" onClick={(e) => a.onCleanUp?.(e.currentTarget)}><Icon name="stack" />{t('machine-clean-up')}</Button>}
    <a className="kit-btn kit-btn--sm" href={`${machinesHash(m.id)}/permissions`}>{t('machine-list-permissions')}<Icon name="chevron" /></a>
  </div>;
}
function MachineMenuButton({ m, acts: a, onForget, takeOverMenu = [] }: { m: MachineModel; acts: MachineActs; onForget?: (opener: HTMLElement) => void; takeOverMenu?: MenuItem[] }) {
  return <Button size="sm" variant="ghost" aria-label={t('machine-more', { name: visible(m.name) })} aria-haspopup="menu" onClick={event => {
    const button = event.currentTarget, rect = button.getBoundingClientRect();
    const items = machineMenuItems(m, { ...a,
      onUpdate: a.onUpdate && (() => a.onUpdate?.(button)), onRestart: a.onRestart && (() => a.onRestart?.(button)),
      onPause: a.onPause && (() => a.onPause?.(button)), onCleanUp: a.onCleanUp && (() => a.onCleanUp?.(button)),
    });
    items.push(...takeOverMenu);
    if (!m.online && onForget) items.push({ label: t('forget-machine-action'), danger: true, run: () => onForget(button) });
    openContextMenu(t('machine-more', { name: visible(m.name) }), items, rect.right, rect.bottom, button);
  }}><Icon name="more" /></Button>;
}
/** A machine card's ⋯: Copy machine ID, Agent settings, then what the window can do there (clean up, update, take over). */
export function machineMoreItems(m: MachineModel, a: MachineActs): MenuItem[] {
  return [
    { label: t('machine-copy-id'), run: () => { void copyOrSay(m.id); } },
    ...(a.onRename ? [{ label: t('machine-rename'), run: a.onRename }] : []),
    { label: t('machine-agent-settings'), run: () => { window.location.hash = '#/device/agents'; } },
    ...(a.onCleanUp ? [{ label: t('machine-clean-up'), run: a.onCleanUp }] : []),
    ...(a.onUpdate && a.updateTo ? [{ label: t('machine-update-menu', { version: a.updateTo }), run: a.onUpdate }] : []),
    ...(a.onPause ? [{ label: t('pause-menu'), run: a.onPause }] : []),
    ...(a.onRestart ? [{ label: t('machine-restart-menu'), run: a.onRestart }] : []),
    ...(a.takeOver ?? []),
  ];
}
/** A machine's right-click menu (t-3729; t-5511 for the shell's machine rows): start an agent or a terminal there while it is online,
 *  then its ⋯; an offline machine offers only Copy machine ID. */
export function machineMenuItems(m: MachineModel, a: MachineActs): MenuItem[] {
  const own: MenuItem[] = m.online ? [
    ...(a.onStart ? [{ label: t('machine-start-here'), run: () => a.onStart?.(m.id) }] : []),
    ...(a.onNewTerminal ? [{ label: t('machine-new-terminal'), run: () => a.onNewTerminal?.(m.id) }] : []),
  ] : [];
  const more = machineMoreItems(m, a);
  // An offline machine offers Copy machine ID, and Rename (a name is the hub's to keep, whether the machine is there or not).
  const rest = m.online ? more : more.slice(0, a.onRename ? 2 : 1);
  return [...own, ...rest.map((x, i) => (i === 0 && own.length > 0 ? { ...x, divider: true } : x))];
}

/** A machine row's right click in the window shell (t-5511): the machine card's menu, with what this window can do there. */
export const machineRowMenu = (m: MachineModel, start?: (machine?: string) => void) =>
  contextMenu(t('machine-more', { name: visible(m.name) }), () => machineMenuItems(m, { onStart: start ? (id) => start(id) : undefined }));

function MachineCard({ m, health, now, focused, part, agents, keptNames, share, onForget, onStart, onNewTerminal, held, onCleanUp, updateTo, onUpdate, colour, takeOverItems: takeOverMenu = [], onStartGrant, onRename, onRestart, onPause, pauses, owner, confirmAddressFirst, linkLive, hubMachineName }: {
  m: MachineModel; health?: MachineHealth; now: number; focused: boolean; agents: readonly AgentTileModel[]; share?: number;
  /** One part of a focused card alone (the Machines place's tab), without the card's head. */
  part?: MachinePart;
  /** t-6183: the owner's window (it has the switch for new machines), shown how to join a machine again, and the name of the machine
   * that runs your Agora, when known. */
  owner: boolean; confirmAddressFirst?: boolean; linkLive: boolean; hubMachineName?: string;
  /** ADR-0174: each project's name, as all the window's agents give it (closed ones too), for a team this machine keeps newer. */
  keptNames?: ReadonlyMap<string, string>;
  onForget?: (opener: HTMLElement) => void; onStart?: (node: string) => void; onNewTerminal?: (node: string) => void; onCleanUp?: (opener?: HTMLElement) => void;
  /** ADR-0019 Amendment A (t-645): the release this machine can be updated to, and opening its update. */
  updateTo?: string; onUpdate?: (opener?: HTMLElement) => void;
  /** ADR-0113 amendment: the machine's frame colour, when the window shows one (two machines or more). */
  colour?: MachineColour;
  held?: { list: () => Promise<HelperGrant[]>; revoke: (g: HelperGrant) => Promise<void>; live: boolean };
  /** ADR-0086 Amendment B (t-947): the menu item that lets the machine take over this Agora, or stops it. */
  takeOverItems?: MenuItem[];
  /** ADR-0170 (t-5861 step 4): the owner asks to let agents start agents here, to end that, or to stop what they started. */
  onStartGrant?: (ask: StartGrantAsk, reload: () => void) => void;
  /** ADR-0073 Amendment A (t-6196): the owner gives the machine a name of their own. */
  onRename?: () => void;
  /** ADR-0019 Amendment D (t-6297): opening the machine's restart. */
  onRestart?: (opener?: HTMLElement) => void;
  /** ADR-0210: opening the pause of all its agents, and what can be done about an open one. */
  onPause?: (opener?: HTMLElement) => void; pauses?: PauseActions;
}) {
  const nameId = `machine-${m.id}-name`;
  // The meter is this machine's share of the memory Agora uses on all the machines listed: the one total the window knows.
  const percent = share === undefined ? 0 : Math.max(1, Math.round(share * 100));
  const startAccess = useStartGrantAccess();
  const { grants: startGrants, known: startGrantsKnown, reload: reloadStartGrants } = useMachineStartGrants(m, linkLive);
  const startMenu = onStartGrant ? startGrantItems(m, startAccess, startGrants, (ask) => onStartGrant(ask, reloadStartGrants)) : [];
  const acts = { onStart, onNewTerminal, onCleanUp, updateTo, onUpdate, takeOver: [...takeOverMenu, ...startMenu], onRename, onRestart, onPause };
  const menu = contextMenu(t('machine-more', { name: visible(m.name) }), () => machineMenuItems(m, acts));
  const start = m.online && (onStart || onNewTerminal) && <div className="machine-card__actions">
    {onStart && <Button size="sm" variant={focused ? 'primary' : undefined} onClick={() => onStart(m.id)}><Icon name="plus" className="size-3.5" />{t('machine-start-here')}</Button>}
    {onNewTerminal && <Button size="sm" variant="ghost" onClick={() => onNewTerminal(m.id)}><Icon name="terminal" className="size-3.5" />{t('machine-new-terminal')}</Button>}
  </div>;
  const grants = m.online && <>
    {held && <div data-held-grants><HelperGrants view={m.id} list={held.list} revoke={held.revoke} refresh={m.agentsRunning} live={held.live} /></div>}
    <TakeOverLine m={m} />
    <StartGrantLines m={m} grants={startGrants} now={now} known={startGrantsKnown} />
  </>;
  const show = (p: MachinePart) => !part || part === p;
  const maintenance = m.online && <><RootStepNotice m={m} /><AgentNamespacesNotice m={m} /><SelfUpdate m={m} /><StandbyFollowingLine m={m} now={now} owner={owner} confirmAddressFirst={confirmAddressFirst} /></>;
  // A part alone is named by the place's head (the machine) and its tab; the card's own head is left out.
  return <article id={`machine-${m.id}`} tabIndex={-1} {...(part ? { 'aria-label': visible(m.name) } : { 'aria-labelledby': nameId })} aria-current={focused ? 'true' : undefined} {...menu}
    className={`machine-card ${focused ? 'grid scroll-mt-16' : 'kit-card'}${!m.online && !focused ? ' machine-card--away' : ''}`} data-part={part}>
    {!part && <div className="machine-card__head">
      <OsTile os={m.os} />
      <div className="grid min-w-0 flex-1">
        <MachineName m={m} id={nameId} className="machine-card__name" />
        <span className="text-xs text-muted"><MachineFacts m={m} now={now} /></span>
      </div>
      {linkLive && <Pill tone={m.online ? 'finished' : 'plain'} icon={<span aria-hidden className={`size-1.5 rounded-full ${m.online ? 'bg-finished' : 'bg-unknown'}`} />}>{t(m.online ? 'machine-online' : 'machine-offline')}</Pill>}
    </div>}
    {show('overview') && <TunnelLine m={m} />}
    {!focused && <MachineUpdateStatus machine={m} now={now} live={linkLive} />}
    {!focused && <div className="machine-card__actions">
      <a className="kit-btn kit-btn--sm" href={machinesHash(m.id)} aria-label={t('machine-manage-name', { name: visible(m.name) })}>{t('shell-machine-manage')}</a>
      {start}
    </div>}
    {/* A part alone has no card head: Overview says the machine's facts (system, version, address, last seen) the head held. */}
    {part === 'overview' && <p className="m-0 wrap-anywhere text-xs text-muted">
      <MachineFacts m={m} now={now} />
      {!m.hostname && m.id !== m.name && <> · <code dir="ltr">{visible(m.id)}</code></>}
    </p>}
    {focused && show('overview') && start}
    {/* Existing fleet notice links still open Overview; keep their notices here as well as on Updates. */}
    {health && part === 'overview' && m.online && <><RootStepNotice m={m} /><AgentNamespacesNotice m={m} /></>}
    {(show('overview') || part === 'updates') && m.pauses?.map((p) => <PausePanel key={p.id} machine={m} pause={p} agents={agents} now={now} actions={owner || p.projectId ? pauses : undefined} live={linkLive} />)}
    {/* t-15499: said while it is so, on the card and on the machine's page, and gone by itself with the older keeper's last agent. */}
    {show('overview') && keeperOlder(m) && <Callout tone="info" icon="clock" title={t('machine-keeper-older-title')}>
      <span className="text-xs">{t('machine-keeper-older')}</span>
    </Callout>}
    {focused && <div className={`machine-management${part ? ' machine-management--part' : ''}`}>
      {show('permissions') && <MachineFlow key={m.id} machine={m} owner={owner} live={linkLive} />}
      {(show('settings') || show('updates')) && <div className="grid min-w-0 content-start gap-3">
        {show('settings') && <MachineSection title={t('machine-section-settings')}>
          <div className="machine-card__actions">
            {onRename && <Button size="sm" onClick={onRename}>{t('machine-rename')}</Button>}
            <Button size="sm" onClick={() => { void copyOrSay(m.id); }}>{t('machine-copy-id')}</Button>
            {m.online && <a className="kit-btn kit-btn--sm" href="#/device/agents">{t('machine-agent-settings')}</a>}
          </div>
          {colour && m.online && <FrameColour machine={m} colour={colour} />}
        </MachineSection>}
        {m.online && show('updates') && <MachineSection title={t('machine-section-maintenance')}>
          {maintenance}
          <div className="machine-card__actions">
            {onUpdate && updateTo && <Button size="sm" onClick={(event) => onUpdate(event.currentTarget)}>{t('machine-update-menu', { version: updateTo })}</Button>}
            {onPause && <Button size="sm" onClick={(event) => onPause(event.currentTarget)}>{t('pause-menu')}</Button>}
            {onRestart && <Button size="sm" onClick={(event) => onRestart(event.currentTarget)}>{t('machine-restart-menu')}</Button>}
            {onCleanUp && <Button size="sm" onClick={(event) => onCleanUp(event.currentTarget)}>{t('machine-clean-up')}</Button>}
          </div>
          {pauses && owner && m.capabilities && !m.capabilities.includes(AGENTS_PAUSE_CAPABILITY) && <p className="m-0 text-xs text-muted" data-pause-too-old="">{t('pause-too-old')}</p>}
          {!onUpdate && !onRestart && !onPause && !onCleanUp && <p className="m-0 text-xs text-muted">{t('machine-maintenance-unavailable')}</p>}
        </MachineSection>}
      </div>}
      {show('permissions') && (m.typing || (m.online && (held || takeOverMenu.length > 0 || startMenu.length > 0 || startGrants.length > 0 || m.takeOver))) &&
        <MachineSection title={t('machine-section-permissions')}>
          <MachineTypingLine typing={m.typing} online={m.online} lastSeenMs={m.lastSeenMs} now={now} />
          {grants}
          <div className="machine-card__actions">{[...takeOverMenu, ...startMenu].map((item) =>
            <Button className="max-w-full whitespace-normal wrap-anywhere" key={item.label} size="sm" variant={item.danger ? 'danger-ghost' : undefined} disabled={item.disabled} onClick={item.run}>{item.label}</Button>)}</div>
        </MachineSection>}
      {show('overview') && <MachineSection title={t('machine-section-activity')}>
        <MachineKeptTeams kept={m.keptTeams} machine={m.name} names={keptNames} />
        {health && m.online && linkLive && <MachineHealthReasons machine={m} health={health} />}
        <MachineGauges figures={m.machine} online={m.online} now={now} />
        {m.online && <MachineAgentUse agents={agents} figures={m.machine} now={now} href={(id) => `#/agent/${encodeURIComponent(id)}`} />}
        <MachineJobs m={m} now={now} empty agent={(id) => { const a = agents.find((x) => x.id === `${m.id}/${id}` || x.id === id /* the gallery's demo agents */); return a && { name: visible(a.name), href: `#/agent/${encodeURIComponent(a.id)}` }; }} />
        {health && !!m.memoryBytes && <div className="machine-meter" data-phone-memory-share>
          <div className="machine-meter__row"><span>{t('machine-memory')}</span><span>{bytesLabel(m.memoryBytes)}</span></div>
          <div className="machine-meter__bar" role="img" aria-label={t('machine-memory-share', { percent })}><span style={{ '--share': `${percent}%` } as CSSProperties} /></div>
        </div>}
        {m.terminalsOpen ? <p className="m-0 text-xs text-muted">{t('network-terminals', { count: m.terminalsOpen })}</p> : null}
        {m.online && agents.some((a) => !hasUseRow(a)) && <MachineAgents agents={agents.filter((a) => !hasUseRow(a))} />}
      </MachineSection>}
    </div>}

    {m.online ? !focused && <>
      {agents.length > 0 && <MachineAgentGroup machine={m.id} agents={agents} />}
      {grants}
      <MachineGauges figures={m.machine} online now={now} />
      {maintenance}
      <MachineKeptTeams kept={m.keptTeams} machine={m.name} names={keptNames} />
      {colour && <FrameColour machine={m} colour={colour} />}
      {!!m.memoryBytes && <div className="machine-meter">
        <div className="machine-meter__row"><span>{t('machine-memory')}</span><span>{bytesLabel(m.memoryBytes)}{m.terminalsOpen ? ` · ${t('network-terminals', { count: m.terminalsOpen })}` : ''}</span></div>
        <div className="machine-meter__bar" role="img" aria-label={t('machine-memory-share', { percent })}><span style={{ '--share': `${percent}%` } as CSSProperties} /></div>
      </div>}
    </> : <>
      {show('overview') && <>
      <JoinAgain m={m} owner={owner} hub={hubMachineName} now={now} />
      {!focused && m.machine && <MachineGauges figures={m.machine} online={false} now={now} />}
      {/* t-601: a Mac that has not come back from restarting into an update may lack the Local Network permission; the window can only guess. */}
      {localNetworkHint(m, now) && <Callout tone="info" icon="warn" title={t('machine-local-network-title', { name: isolated(m.name) })}>
        <span className="text-xs">{t('machine-local-network-explain')}</span>
      </Callout>}
      {/* Offline is not finished: what ran there keeps running (nodes are autonomous) and reports back when the machine connects. */}
      {m.agentsRunning > 0 && <Callout tone="info" icon="clock" title={t('machine-away-agents', { count: m.agentsRunning })}>
        <span className="text-xs">{t('machine-away-explain', { name: isolated(m.name) })}</span>
      </Callout>}
      {!focused && <MachineKeptTeams kept={m.keptTeams} machine={m.name} names={keptNames} />}
      </>}
      {focused && onForget && show('updates') && <div className="machine-card__foot machine-card__foot--away">
        <span className="text-xs text-muted">{t('machine-not-back')}</span>
        <Button size="sm" variant="danger-ghost" onClick={(event) => onForget(event.currentTarget)}><Icon name="trash" className="size-3.5" />{t('forget-machine-action')}</Button>
      </div>}
    </>}
  </article>;
}

function MachineSection({ title, children }: { title: string; children: ReactNode }) {
  return <section className="kit-card grid min-w-0 content-start gap-3" aria-label={title}>
    <h3 className="machine-section-title">{title}</h3>
    {children}
  </section>;
}

function MachineAgentGroup({ machine, agents }: { machine: string; agents: readonly AgentTileModel[] }) {
  const { agentGroups, setAgentGroups } = useMachineDisclosure();
  return <details className="grid gap-1" open={agentGroups.has(machine)} onToggle={event => {
    const open = event.currentTarget.open;
    setAgentGroups(before => {
      if (before.has(machine) === open) return before;
      const after = new Set(before);
      if (open) after.add(machine); else after.delete(machine);
      return after;
    });
  }}>
    <summary className="cursor-pointer text-xs font-medium text-muted pointer-coarse:min-h-11 pointer-coarse:content-center">{t('machine-on-card-agents', { count: agents.length })}</summary>
    <MachineAgents agents={agents} />
  </details>;
}

function MachineAgents({ agents }: { agents: readonly AgentTileModel[] }) {
  return <ul className="m-0 grid list-none grid-cols-1 gap-0.5 p-0">
    {agents.map((a) => <li key={a.id}><ListRow href={`#/agent/${encodeURIComponent(a.id)}`} label={visible(a.name)}
      leading={<StateAvatar agent={a} />}
      meta={<>{!a.closed && <NoAskBadge agent={a} nested />}<StatusPill state={shownState(a).state} label={shownState(a).short} failed={endedWithError(a)} ringed /></>} /></li>)}
  </ul>;
}

/** t-645 step 4: whether the machine updates itself (`update.auto`), why not when that is set, and how its latest update by itself
 *  goes. Nothing when it is not set and it never updated itself. */
/** Existing card notices stay discoverable on a compact row, without another reader or action owner. */
function PhoneMachineNotices({ machine: m, now, live, openMachine }: {
  machine: MachineModel; now: number; live: boolean; openMachine: (id: string, part?: MachinePart) => void;
}) {
  const overview = !!(m.tunnel || m.pauses?.length || keeperOlder(m) || localNetworkHint(m, now));
  const updates = !!(m.rootStep || (m.agentNamespaces && m.agentNamespaces.code !== 'on') || m.updateAutoOff
    || m.notReady || (m.following && m.following.state !== 'up-to-date'));
  return <>
    <MachineUpdateStatus machine={m} now={now} live={live} />
    {(overview || updates) && <div className="machine-phone-row__notices">
      {(['overview', 'updates'] as const).filter(part => part === 'overview' ? overview : updates).map(part => {
        const page = t(part === 'overview' ? 'machine-tab-overview' : 'machine-tab-updates');
        const notice = part === 'updates' && m.updateAutoOff ? t('machine-phone-update-off', { reason: m.updateAutoOff }) : page;
        const label = t('machine-phone-notice-page', { name: visible(m.name), page: notice });
        return <Tooltip key={part} text={label}><a className="machine-phone-row__notice" href={machinePartHash(m.id, part)}
          data-machine-notice={part} aria-label={label}
          onClick={event => openPlaceLink(event, () => openMachine(m.id, part))}><Icon name="warn" />{notice}</a></Tooltip>;
      })}
    </div>}
  </>;
}

function SelfUpdate({ m }: { m: MachineModel }) {
  const lines: string[] = [];
  const u = m.update?.byPolicy ? m.update : undefined;
  if (u) {
    if (u.stage === 'done') lines.push(t('machine-auto-done', { version: u.version }));
    else if (u.stage === 'put_back') lines.push(t('machine-auto-put-back', { version: u.version }));
    else if (u.stage === 'refused') lines.push(t('machine-auto-refused', { version: u.version, reason: t(updateErrorKey(u.code)) }));
    else lines.push(t('machine-auto-updating', { version: u.version }));
  }
  const channel = m.updateAuto === 'stable' || m.updateAuto === 'preview' ? t(`machine-update-channel-${m.updateAuto}`) : undefined;
  if (m.updateAutoOff === 'unreadable') lines.push(t('machine-auto-unreadable'));
  else if (channel && m.updateAutoOff) lines.push(t('machine-auto-off', { value: channel, reason: t(`machine-auto-off-${m.updateAutoOff}`) }));
  else if (channel && !u) lines.push(t('machine-auto-on', { value: channel }));
  if (lines.length === 0) return null;
  return <div className="machine-self-update text-xs text-muted" data-self-update>
    <Icon name="download" className="size-3.5 shrink-0" />
    <div className="grid gap-0.5">{lines.map((l) => <span key={l}>{l}</span>)}</div>
  </div>;
}

/** ADR-0113 amendment: the machine's frame colour on this device, one of the palette's or any other, as a row of swatches (a radio group). */
function FrameColour({ machine, colour, compact = false }: { machine: MachineModel; colour: MachineColour; compact?: boolean }) {
  const label = t('machine-frame-colour', { name: visible(machine.name) });
  const chosen = machine.id in useMachineColours().machines;
  if (compact) {
    const items = () => colourItems({ label, colour, chosen, choose: c => chooseMachineColour(machine.id, c) });
    return <Button size="sm" variant="ghost" className="machine-phone-colour" aria-label={label} title={label} aria-haspopup="menu" data-machine-frame-colour
      {...contextMenu(label, items)} onClick={event => { const b = event.currentTarget, r = b.getBoundingClientRect(); openContextMenu(label, items(), r.right, r.bottom, b); }}>
      <span aria-hidden style={{ background: swatchColour(colour) }} />
    </Button>;
  }
  return (
    <div className="machine-colour" role="radiogroup" aria-label={label}>
      <span className="text-xs text-muted">{t('machine-frame-colour-label')}</span>
      <ColourSwatches label={label} colour={colour} chosen={chosen} choose={(c) => chooseMachineColour(machine.id, c)} />
    </div>
  );
}
