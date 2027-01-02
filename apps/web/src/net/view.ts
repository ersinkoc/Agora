// The client's copy of the hub's view (crates/agora-hub/src/projection.rs): built from a Snapshot, then advanced by
// positioned events. Keys are hub-wide `<producer>/<local id>`. Pure: no sockets, no React.

import { CHAT_IMAGE_READ_CAPABILITY } from './chatPictures';
import { AGENTS_PAUSE_CAPABILITY, pauseOf, withPause, type PauseEnd, type PauseV } from './agentsPause';
import { agentSurface, type Surface } from './agentSurface';
import type { PastMessage } from './everyone';
import { oneDecimal } from '../i18n';
import { rootStepOf, type RootStep } from './rootStep';
import { agentNamespacesOf, type AgentNamespaces } from './agentNamespaces';
import type { TaskFlowRun } from '../flows/flow';
import { applyFlowChanged, applyFlowUse, flowRunOf, type FlowChangedV } from './flowRun';
/** A card's flow run as a spread: nothing when the task is in no flow. */
/** ADR-0169 Amendment A: whether the hub's change `b` carries every field the card's own change would, its run aside; a field
 * `TaskChanged` gains later is compared too (encoded), so a change carrying it is never read as a restatement. */
const restatesCard = (b: agora.v1.TaskChanged.$Properties, card: TaskV): boolean => {
  const own = agora.v1.TaskChanged.encode({ taskId: b.taskId, projectId: card.projectId, title: card.title, claimedByAgentId: card.ownerId,
    done: card.done, reviews: card.reviews, ownerRedacted: !!card.ownerHidden }).finish();
  const said = agora.v1.TaskChanged.encode({ ...b, flowRun: null }).finish();
  return own.length === said.length && own.every((byte, i) => byte === said[i]);
};
/** Whether two cards' flow runs show the same. */
const sameFlowRun = (a: TaskFlowRun | undefined, b: TaskFlowRun | undefined): boolean =>
  a === b || (!!a && !!b && a.name === b.name && a.sha === b.sha && a.stepId === b.stepId && a.loopCount === b.loopCount
    && a.lastNote === b.lastNote && a.note === b.note && a.checkOutput === b.checkOutput && a.state === b.state && a.pausedWhy === b.pausedWhy);
const withFlowRun = (r: agora.v1.TaskFlowRun.$Properties | null | undefined): { flowRun?: TaskFlowRun } => {
  const run = flowRunOf(r);
  return run ? { flowRun: run } : {};
};
import { takeOverOf, type TakeOver } from './standbyGrant';
import { machineTypingOf, type MachineTyping } from './machineTyping';
import { agora } from '../gen/agora.js';
import { outcomeOf, pendingOf, SIGN_INS_PER_NODE, type PendingSignIn, type SignInOutcome } from './signIn';
import type { QuotaObs } from './quota';
import { SKIP_ACTION, skipOf, type SkipRequest } from './skipApproval';
import { AGENT_COLOUR_NAMES } from '../themes/tokens';
import { agentNameOf } from './agentNames';
import { deviceLabel } from './devices';
import { detailLaunchOptions, type StartOption } from './approval';
import { ALWAYS_LIST_MAX, alwaysOffer, type AlwaysOffer } from './always';
import { resumeReasonKey } from './directory';
import { type AgentTileModel, type CommandModel, type ConfigCategory, type ConfigOptionModel, type ResumePermissionReason, type SessionModel, type SessionOptionModel, type UiState, uiState } from '../model';
import { visible } from './hidden';
import { resourcesOf, withHistory, type AgentResourcesV } from './agentResources';
import { JOB_CAPABILITY, jobOf, withFigures, withJob, type JobV } from './jobs';
import { projectNames } from './projectNames';
import { foldProjectId, sameProject } from '../terminal/typingGrant';
import { heardBackground, heardCpu, nextBackground, restedBackground, settledBackground, signed, type BackgroundV, type LifeV } from './agentLife';
import { activityOf, saysWhat, shownActivity, type ActivityV } from './activity';
import { leaderOfLine } from './taskTransfer';
import { BOUND_PREVIEW_FEEDBACK } from './previewFeedback';
import { applyForward, type Forward, type PreviewSuggestion } from './preview';
import { applyOffer, type OpenUrlOffer } from './openUrl';
import { applyBrowserGone, applyBrowserSeen, browsersFromSnapshot, dropBrowsersOf, type OpenBrowser } from './browsers';
import type { InstallFinished } from './agentInstall';
import type { SelfUpdateFinished, SelfUpdateLine } from './agentSelfUpdate';
import { applyTeamChanged, keepTeam, roleOf, runHex, teamKey, teamOf, type TeamRoleName, type TeamV } from './team';
import { applyTeamStatementRefused, keepRefusedBy, refusedOnMachine, type TeamRefusals, type TeamRefusalV } from './teamRefused';
import { applyTeamGiveRefused, type GiveRefusals } from './giveRefused';
import { certEnded, certEnding } from './certLapse';
export { HIDDEN_RANGES, visible } from './hidden';

type Ev = agora.v1.Event.$Properties;
export type Num = number | bigint | { toString(): string } | null | undefined;

// Keep these negotiated opt-ins even on a machine that advertises many features. The hub publishes at most 48 words (protocol.md,
// ADR-0132; 32 before t-6584 step 8), sorted, so the window keeps as many: with 16 a machine offering every published word lost
// `task.dispatch`, `prompt.startup` and `workspaces.v1` to the cut (t-5518, publishedCapabilities.test.ts).
function nodeCapabilities(names: readonly string[]): string[] {
  const first = names.slice(0, 48);
  // ADR-0171 (t-5890): whether the machine makes folders and clones from the Start an agent dialog is kept wherever it stands, and
  // ADR-0170 (t-6280): whether it keeps agents' start grants ("Let agents start agents…" on its card), ADR-0166 (t-5518): whether it
  // runs agents' own updaters ("Update agents on this machine"), and ADR-0019 Amendment D (t-6297): whether it takes a restart from the
  // window ("Restart Agora on this machine"), and ADR-0160 Amendment A (t-6584 step 8): whether it keeps its confined agents through
  // that restart, and whether agents run in an older keeper (t-15499). Keep mesh.broadcast.v1 and team_chat.post.v1 for the Everyone audience
  // (ADR-0192), job.v1 for a machine's Jobs (ADR-0197), and agents.pause.v1 for "Pause all agents…" (ADR-0210).
  return [...first, ...['board.history.v1', 'task.dispatch_ref.v1', BOUND_PREVIEW_FEEDBACK, 'files.folder_create.v1', 'git.clone.v1', 'agent.start_grant.v1', 'agent.self_update.v1', 'node.restart.v1', 'node.holder.confined.v1', 'node.holder.confined_terminals.v1', 'node.keeper.older.v1', 'mesh.broadcast.v1', 'team_chat.post.v1', JOB_CAPABILITY, AGENTS_PAUSE_CAPABILITY].filter(cap => !first.includes(cap) && names.includes(cap))];
}

// uint64 fields arrive as number, Long or bigint depending on the generator; ids and times stay below 2^53.
/** ADR-0173 (t-5974 step 3): a folder's held work from its machine's event (live, or as the hub's snapshot keeps it); all zero says it
 * holds nothing any more; each clock says since when. */
function heldOf(h: agora.v1.WorkspaceHeldChanged.$Properties): WorkspaceV['held'] {
  const files = h.heldPaths ?? 0; const commits = h.aheadCommits ?? 0;
  const filesSinceMs = files > 0 ? num(h.oldestHeldMs) : 0; const commitsSinceMs = commits > 0 ? num(h.aheadSinceMs) : 0;
  return files > 0 || commits > 0
    ? { files, commits, ...(filesSinceMs ? { filesSinceMs } : {}), ...(commitsSinceMs ? { commitsSinceMs } : {}) }
    : undefined;
}

export function num(x: Num): number {
  if (x === null || x === undefined) return 0;
  return typeof x === 'number' ? x : Number(x.toString());
}

// `linkGen`: the generation of the latest `NodeLink { up }` this window saw (ADR-0070); unknown (0) for a node it only knows from the
// snapshot.
// `forgotten`: the owner had the hub forget it (ADR-0073); it and what it runs are not shown until it connects again.
export interface NodeV { hostname: string; displayName?: string; os: string; online: boolean; lastEventMs: number; agentsRunning: number; memoryBytes?: number; build?: string; terminalsOpen?: number; linkGen?: number; forgotten?: boolean; binary?: string; machine?: MachineFigures;
  // ADR-0132: the published capabilities of the node's current link (`task.dispatch`, ...); undefined: not known.
  capabilities?: string[];
  // ADR-0210: its pauses that are open or whose agents still wait, and how the last one ended that this window saw end.
  pauses?: readonly PauseV[]; pauseEnded?: { id: string; end: PauseEnd };
  // ADR-0019 Amendment A (t-645): what an update is signed for (the release target it runs, the channel it follows), whether its link
  // offers `node.update.v1` (read from the whole list, never the cut one above), and how its latest update goes.
  releaseTarget?: string; updateChannel?: string; takesUpdates?: boolean; update?: NodeUpdateState;
  // ADR-0019 Amendment A decision 9: the hub marked it as the node of its own home (the snapshot only; the owner's window only).
  hubLocal?: boolean;
  // t-645 step 4: its `update.auto` and why it does nothing, from its latest start.
  updateAuto?: string; updateAutoOff?: string;
  // ADR-0086 Amendment B (t-947): the owner's permission for it to take over the hub (the owner's window only).
  takeOver?: TakeOver;
  // ADR-0086 step 4 (t-947 4d-4): how its standby copy follows, and since when (0: not known); the owner's window only, none for a
  // machine that keeps no copy.
  following?: StandbyFollowing;
  // t-13685: whether it could take over, as it said last on this link: '' is yes, else the reason. Shown only beside a grant.
  notReady?: string;
  // ADR-0032: why the SSH tunnel to it is down, the hub's word. Shown only while it is offline.
  tunnel?: string;
  // ADR-0157 Amendment A: the folders of its own projects it could not open at its latest start; the owner's full window only.
  missingProjects?: string[];
  // ADR-0151 Amendment A (t-6046): the step left as administrator after an update, from its latest start (rootStep.ts keeps only the
  // one install over the root copy); the owner's full window only.
  rootStep?: RootStep;
  // ADR-0151 (t-10724): whether its confined agents get namespaces of their own, from its latest start (agentNamespaces.ts keeps
  // the fix only as one of the two commands); the fix reaches the owner's full window only. Undefined: not known.
  agentNamespaces?: AgentNamespaces;
  // t-10728, ADR-0083 Amendment B: what confinement leaves open there, from its latest start. Undefined: nothing said.
  leavesOpen?: LeavesOpen;
  // ADR-0041 Amendment C (t-3922): how it last reported it gates typing (machineTyping.ts), kept while it is offline and forgotten at
  // each new link until it says it again there, as the hub does; undefined: not known.
  typing?: MachineTyping;
  // t-6183 (M7.3): when its newest certificate ends, from the hub's own rows (the snapshot only; no event says it); undefined: not known.
  certEndsMs?: number;
  // ADR-0197 (t-12005): the jobs it runs for its agents, kept by the hub's rules (net/jobs.ts); its start clears them, as the runner says
  // its queue again after it; undefined: none known.
  jobs?: JobV[] }

/** ADR-0157 Amendment A: a machine's missing project folders as the window keeps them (the hub's caps: the first 64, an empty one or
 * one over 4,096 characters left out); `undefined` for none. */
/** ADR-0197 (t-12005): a machine's jobs from the snapshot (net/jobs.ts), each kept as a change is; undefined for none. */
function jobsOf(list: readonly Parameters<typeof jobOf>[0][] | null | undefined): JobV[] | undefined {
  let jobs: JobV[] | undefined;
  for (const w of list ?? []) { const j = jobOf(w); if (j) jobs = withJob(jobs, j); }
  return jobs?.length ? jobs : undefined;
}

/** ADR-0197 (t-12005): how many jobs an agent (its hub-wide key) has running and waiting on its machine; undefined for none. */
function agentJobs(v: View, key: string, nodeId: string): { running: number; waiting: number } | undefined {
  const jobs = v.nodes.get(nodeId)?.jobs;
  if (!jobs || !key.startsWith(`${nodeId}/`)) return undefined;
  const agent = key.slice(nodeId.length + 1);
  let running = 0, waiting = 0;
  for (const j of jobs) if (j.agentId === agent) { if (j.state === 'running') running++; else if (j.state === 'waiting') waiting++; }
  return running + waiting > 0 ? { running, waiting } : undefined;
}

/** ADR-0197 (t-12005): the jobs of an agent (its hub-wide key, `node/agent`) leave its machine's list, as the hub drops them. */
function dropJobs(v: View, key: string): void {
  const at = key.indexOf('/');
  const n = at > 0 ? v.nodes.get(key.slice(0, at)) : undefined;
  if (!n?.jobs) return;
  const agent = key.slice(at + 1);
  const kept = n.jobs.filter((j) => j.agentId !== agent);
  if (kept.length !== n.jobs.length) n.jobs = kept.length ? kept : undefined;
}

/** t-11594: the browsers of a machine or an agent go with its start and its end, as on the hub, and not with a lost link. */
function dropBrowsers(v: View, of: string): void {
  if (v.browsers?.length) v.browsers = dropBrowsersOf(v.browsers, of);
}

export function missingOf(folders: readonly string[] | null | undefined): string[] | undefined {
  const kept = (folders ?? []).slice(0, 64).filter((f) => f.length > 0 && f.length <= 4096);
  return kept.length > 0 ? kept : undefined;
}

/** How a standby machine's copy follows (`StandbyFollowing`): detached and not connected read the same to a person. */
export interface StandbyFollowing { state: 'up-to-date' | 'behind' | 'not-connected'; sinceMs: number }

/** `StandbyFollowing` from the wire; `undefined` for unspecified (not a standby, or a window that is not the owner's). */
export function followingOf(state: number | null | undefined, sinceMs: number): StandbyFollowing | undefined {
  switch (state) {
    case 1: return { state: 'up-to-date', sinceMs };
    case 2: return { state: 'behind', sinceMs };
    case 3: case 4: return { state: 'not-connected', sinceMs };
    default: return undefined;
  }
}
/** t-13685: a standby's report: '' when it could take over, the reason when not (`other` for one it did not name). */
export const notReadyOf = (r: agora.v1.IStandbyReadyChanged | null | undefined): string | undefined => r?.state === 1 ? '' : r?.state === 2 ? r.reason || 'other' : undefined;
/** A machine's latest `NodeUpdateProgress`: the release, the stage (downloading, verifying, restarting, done, refused, put_back), its
 *  refusal code, when. `startedSince`: the machine's Agora has started since that word, with whatever release. */
export interface NodeUpdateState { version: string; stage: string; code: string; atMs: number; byPolicy?: boolean; startedSince?: boolean }
/** t-645 step 4: the machine's `update.auto` (`off`, `stable`, `preview`) and, set but doing nothing, why (`channel`, `supervisor`,
 *  `unreadable`), from its latest start; unknown words are nothing. */
const AUTO_WORDS = new Set(['off', 'stable', 'preview']);
const AUTO_OFF_WORDS = new Set(['channel', 'supervisor', 'unreadable']);
const autoWord = (w: string | null | undefined, known: Set<string>) => (w && known.has(w) ? w : undefined);
const UPDATE_STAGES = new Set(['downloading', 'verifying', 'restarting', 'done', 'refused', 'put_back']);
const NODE_UPDATE_CAPABILITY = 'node.update.v1';
// ADR-0136: a machine's CPU, memory and disks as its node last reported them, and when. `cpuBusy` is 0..1000 of all CPUs.
export interface DiskFigures { mount: string; total: number; free: number; data: boolean; workspaces: boolean }
export interface MachineFigures { cpuCount: number; cpuBusy: number; memTotal: number; memAvailable: number; disks: DiskFigures[]; workspaces: number; atMs: number }
type FiguresWire = { cpuCount?: number | null; cpuBusyPermille?: number | null; memoryTotalBytes?: unknown; memoryAvailableBytes?: unknown; workspacesBytes?: unknown;
  disks?: { mount?: string | null; totalBytes?: unknown; freeBytes?: unknown; holdsData?: boolean | null; holdsWorkspaces?: boolean | null }[] | null };
/** The machine figures a `NodeResources` or `NodeSnapshot` carries, or `undefined` when it carries none (an older node). */
export function machineFiguresOf(w: FiguresWire, atMs: number): MachineFigures | undefined {
  const n = (x: unknown) => Math.max(0, Number(x ?? 0) || 0);
  const memTotal = n(w.memoryTotalBytes);
  const disks = (w.disks ?? []).slice(0, 8).map((d) => ({ mount: d.mount ?? '', total: n(d.totalBytes), free: Math.min(n(d.freeBytes), n(d.totalBytes)), data: !!d.holdsData, workspaces: !!d.holdsWorkspaces }))
    .filter((d) => d.total > 0 && !isBootMount(d.mount));
  if (!n(w.cpuCount) && !memTotal && disks.length === 0) return undefined;
  return { cpuCount: n(w.cpuCount), cpuBusy: Math.min(1000, n(w.cpuBusyPermille)), memTotal, memAvailable: Math.min(n(w.memoryAvailableBytes), memTotal), disks, workspaces: n(w.workspacesBytes), atMs };
}
/** ADR-0136: a firmware boot partition (`/boot`, `/boot/efi`, `/efi`) holds no data; older Linux nodes still report it. */
function isBootMount(mount: string): boolean {
  return mount === '/boot' || mount === '/efi' || mount.startsWith('/boot/');
}
const GB = 1024 ** 3;
/** ADR-0136: a disk is low under 10 % of its size or 5 GB free, critical under 3 GB. */
export function diskLevel(d: Pick<DiskFigures, 'total' | 'free'>): 'ok' | 'low' | 'critical' {
  if (d.free < 3 * GB) return 'critical';
  if (d.free < 5 * GB || d.free < d.total * 0.1) return 'low';
  return 'ok';
}
/** t-577: a confinement level as the node names it; anything else from the wire is no level. */
export type Confinement = 'off' | 'worktree' | 'worktree-offline';
export const confinementOf = (w: string | null | undefined): Confinement | undefined =>
  w === 'off' || w === 'worktree' || w === 'worktree-offline' ? w : undefined;
/** Whether a restart would confine more than the run is now (`off` < `worktree` < `worktree-offline`). */
export const confinesMoreOnRestart = (now: Confinement | undefined, next: Confinement | undefined): boolean => {
  const rank = (c: Confinement | undefined) => (c === 'worktree-offline' ? 2 : c === 'worktree' ? 1 : 0);
  return !!now && !!next && rank(next) > rank(now);
};
/** t-10728, ADR-0083 Amendment B: what a machine says its confinement leaves open, from `NodeSnapshot`/`NodeOnline`
 *  `confinement_sockets` and `confinement_offline`. It only ever takes away from an agent's label: `full`, an empty word (an older
 *  machine) and one this window does not know say nothing here, so the label stays as it is. */
export interface LeavesOpen { localSockets?: true; offlineSockets?: true }
export const leavesOpenOf = (sockets: string | null | undefined, offline: string | null | undefined): LeavesOpen | undefined => {
  const o: LeavesOpen = {
    ...(sockets === 'abstract_only' || sockets === 'none' ? { localSockets: true } : {}),
    ...(offline === 'no_ip' ? { offlineSockets: true } : {}),
  };
  return o.localSockets || o.offlineSockets ? o : undefined;
};
const leavesOpenField = (n: { confinementSockets?: string | null; confinementOffline?: string | null }) => {
  const o = leavesOpenOf(n.confinementSockets, n.confinementOffline);
  return o ? { leavesOpen: o } : {};
};
/** ADR-0134 decision 4: an agent's account id as a machine gives it (`acct-` and 16 lowercase hex); anything else is no account. */
const accountField = (id: string | null | undefined) => (id && /^acct-[0-9a-f]{16}$/.test(id) ? { account: id } : {});
/** ADR-0202 decision 3: `KeptThroughRestart`: whether its run goes on when its machine's Agora restarts; none: not known. */
const keptField = (k: number | null | undefined) => (k === 1 || k === 2 ? { kept: k === 1 } : {});
const confinementFields = (now: string | null | undefined, next: string | null | undefined) => {
  const c = confinementOf(now);
  const r = confinementOf(next);
  return { ...(c ? { confinement: c } : {}), ...(c && r ? { confinementOnRestart: r } : {}) };
};

/** What a machine counts in a folder besides the number of files: it moves when a file that counts as changed already is edited again. */
const changesMark = (c: { insertions?: number | null; deletions?: number | null; headCommit?: string | null }): string =>
  `${c.insertions ?? 0}/${c.deletions ?? 0}/${c.headCommit ?? ''}`;
/** After a snapshot (a link that was lost, a gap): what moved meanwhile was not heard, so every folder counts as moved. */
const changesMarkAt = (pos: number): string => `@${pos}`;

export interface WorkspaceV { nodeId: string; projectId: string; path: string; gitRoot: string; branch: string; managed: boolean; filesChanged: number; changesMark?: string;
  // ADR-0173 (t-5974 step 3): what the shared folder holds too long, from its node's latest `WorkspaceHeldChanged` this window saw.
  held?: { files: number; commits: number; filesSinceMs?: number; commitsSinceMs?: number } }
export interface WorktreeV { checkoutId: string; path: string; branch: string; filesChanged: number; changesMark?: string }
export interface AgentV {
  // ADR-0192 matches the project of the run, including before its workspace arrives.
  launchProjectId?: string;
  nodeId: string; worktreeId: string; kind: string; state: number; reported: boolean; running: boolean;
  sinceMs: number;
  // The state and its time before its machine said this same process again (which starts it at idle): the state it reports back keeps
  // that time, as the hub's snapshot does. Gone with the next state report.
  resumed?: { state: number; sinceMs: number };
  tokens: number; // input + output so far
  runId?: Uint8Array; // Node-authored identity of the live run, when known.
  startedMs?: number; // when this window saw it start (not known for agents that were already running)
  exitCode?: number; // how it ended, once it has
  session?: SessionModel; // ADR-0058: options, context and its own cost, once reported
  parentId?: string; // ADR-0057: the hub-wide key of the agent that started it
  interrupted?: InterruptedV; // ADR-0060: it was running when its machine stopped; cleared by its next start
  // ADR-0210: a pause stopped it and it waits; `code`: why it did not come back when that was tried. Cleared by its next start.
  paused?: { pauseId: string; atMs: number; code: string };
  restartable?: { resumable: boolean }; // ADR-0060 Amendment C: an ended agent a person may bring back; cleared by its next start
  skipsPermissions?: boolean; // ADR-0059: started with an option that skips permissions, for its whole life
  resumePermissionReason?: ResumePermissionReason;
  // t-577 (ADR-0047): how its run is confined, and the stricter level a new start would get now (only when it differs).
  confinement?: Confinement;
  confinementOnRestart?: Confinement;
  kept?: boolean; // ADR-0202 decision 3: its run goes on when its machine's Agora restarts, when its machine said
  // ADR-0134 decision 4 (M3.10): the machine's account its run started with (an opaque id; the owner's window only gets it).
  account?: string;
  hidden?: boolean; // ADR-0073: still running when its machine was forgotten; shown again only if still running when it comes back
  // ADR-0101: the "always" answers its process holds (`AgentAlwaysAllowed`; the snapshot names actions only), newest last, at most 16.
  alwaysAllowed?: { id: string; action: string }[];
  // ADR-0094: the kind id of the agent a person runs by hand in this Shell (`AgentRunsInside`), while it runs.
  runsInside?: string;
  // ADR-0123: the launch settings it was started with (`AgentStarted.launch_settings`), and the model its usage last named (or, from a
  // snapshot, the model the hub worked out).
  launchSettings?: { id: string; value: string }[];
  usageModel?: string;
  // ADR-0122 decision 7: the shared items it was started with (`AgentStarted.shared_items`), name and version, at most 32. Amendment B
  // decision 7: an item its machine did not give it carries why, as the machine's code (`not_given_code`); a given one has none.
  sharedItems?: { name: string; hash: string; notGiven?: string }[];
  // ADR-0155: the run of its first start in its node's ledger (hex; the owner's window only), and the role the hub's snapshot named.
  firstRunId?: string;
  teamRole?: TeamRoleName;
  // ADR-0147 Amendment A: how many Team chat items wait unread for it and since when (the node's clock, never later than this
  // window's), while it runs; a count only, never who sent them or what they say. Amendment B: `keys`, an opaque key for each of the
  // newest unread items (at most 64) that one post's copies share on every machine, so Team chat counts a post once.
  unread?: { count: number; sinceMs: number; keys?: readonly string[]; reason?: AgentTileModel['unreadWakeReason']; outcome?: AgentTileModel['unreadWakeOutcome'] };
  // ADR-0197 (t-11669): what it uses on its machine, while it runs and its node measures; gone with its end.
  resources?: AgentResourcesV;
  // t-13513: when this window last heard a sign of work from it (net/agentLife.ts), while it runs.
  life?: LifeV;
  // t-19505: whether programs it started still compute while it rests (net/agentLife.ts), from the figures heard live.
  background?: BackgroundV;
  // ADR-0175 decision 6 (t-6332 slice C): how mail reaches it while it runs, as its machine says it (`AgentSnapshot.mesh_reach`,
  // `AgentReachChanged`): a word (`waiting`, `wake`, `unread`, `none`, ...) and why for `none` (`no_mesh_tool`, ...); words only.
  reach?: { reach: string; reason: string };
}

/** ADR-0175 decision 6: a reach as the machine said it, words only (at most 32 bytes of `[a-z_]` each, as the hub keeps it); none for
 *  anything else. */
export function reachOf(reach: string | null | undefined, reason: string | null | undefined): AgentV['reach'] {
  const word = (w: string) => w.length <= 32 && /^[a-z_]*$/.test(w);
  const r = reach ?? '', why = reason ?? '';
  return r && word(r) && word(why) ? { reach: r, reason: why } : undefined;
}

/** t-6402: a stopped agent's reach as the hub keeps it: only `resume` with no reason (a dormant agent mail may resume), after its own
 *  end; anything else is none. */
export function stoppedReachOf(reach: string | null | undefined, reason: string | null | undefined): AgentV['reach'] {
  return reach === 'resume' && !reason ? { reach: 'resume', reason: '' } : undefined;
}

/** ADR-0147 Amendment A: an unread count as the node said it, its time never later than this window's clock (a node's clock that
 *  runs ahead shows a time in the future as now); none at 0. Amendment B: with its keys, each once, at most as many as the count and
 *  64; a node without `mesh.unread_keys.v1` sends none. */
export function unreadOf(count: number | null | undefined, sinceMs: Num, now: number, keys?: readonly Num[] | null, wake?: number | null, outcome?: number | null, box?: number | null, turn?: number | null): AgentV['unread'] {
  const c = Math.max(0, Math.floor(count ?? 0));
  if (c <= 0) return undefined;
  const k = unreadKeysOf(keys, Math.min(c, MAX_UNREAD_KEYS));
  // The five known UnreadWakeReason values are the numeric selectors in agent-unread-wait and agent-unread-why.
  // t-14604: what stands in an idle agent's way (UnreadBox: text in its box, a terminal too narrow) is 6 and 7 there, and says more.
  const reason = box === 1 || box === 2 ? box + 5 : wake && wake >= 1 && wake <= 5 && Number.isInteger(wake) ? wake : undefined;
  // ADR-0190 Amendment E: a run that said itself that its wake began a turn (UnreadWakeTurn 1) reads as a host's "started" (1).
  outcome ||= turn === 1 ? 1 : 0;
  return { count: c, sinceMs: Math.min(num(sinceMs), now), ...(reason ? { reason } : {}), ...(outcome === 1 || outcome === 2 ? { outcome } : {}), ...(k.length ? { keys: k } : {}) };
}

/** ADR-0147 Amendment B: the newest unread items a node gives a key, at most. */
export const MAX_UNREAD_KEYS = 64;

/** ADR-0147 Amendment B: unread keys as exact decimal strings (a fixed64 arrives as a Long, a bigint or a number; never through
 *  `num`, which rounds past 2^53), each once, at most `max`. The keys are opaque: they are only compared with each other. */
export function unreadKeysOf(keys: readonly Num[] | null | undefined, max: number): string[] {
  const out = new Set<string>();
  for (const k of keys ?? []) {
    if (out.size >= max) break;
    if (k === null || k === undefined) continue;
    out.add(typeof k === 'number' ? String(Math.trunc(k)) : k.toString());
  }
  return [...out];
}

// ADR-0123: the model an agent runs on and its reasoning effort, one way for every kind (as the hub's snapshot works them out): the
// adapter's current model (its name when it lists it), else the model its usage named since the start, else the launch setting `model`
// (Amendment A); the adapter's thought-level option (its choice's name), else the launch setting `effort`. Empty when not known. Every word is the agent's own.
/** ADR-0122: the shared items an agent was started with, as the hub or its node said them (at most 32, unnamed ones left out). An
 *  item not given keeps its code only when it reads as one (`[a-z0-9_.]`, at most 64, as the hub keeps it); any other code still says
 *  the item was not given, in the general words. */
export function sharedItemsOfStart(items: readonly { name?: string | null; itemHash?: string | null; notGivenCode?: string | null }[]): { name: string; hash: string; notGiven?: string }[] {
  return items.filter((i) => !!i.name).slice(0, 32).map((i) => ({
    name: i.name ?? '',
    hash: i.itemHash ?? '',
    ...(i.notGivenCode ? { notGiven: /^[a-z0-9_.]{1,64}$/.test(i.notGivenCode) ? i.notGivenCode : 'other' } : {}),
  }));
}

export function modelAndEffort(a: Pick<AgentV, 'session' | 'launchSettings' | 'usageModel'>): { model: string; effort: string } {
  const setting = (id: string) => a.launchSettings?.find((s) => s.id === id)?.value ?? '';
  const s = a.session;
  const current = s?.currentModel ? (s.models.find((m) => m.id === s.currentModel)?.name || s.currentModel) : '';
  const level = s?.config?.find((o) => o.category === 'thought_level' && o.current);
  const effort = level ? (level.choices.find((c) => c.id === level.current)?.name || level.current) : '';
  // ADR-0123 Amendment A (t-12073): what it reported since its start before its launch setting, so a switch made inside the session
  // (Claude Code's /model) shows; the launch setting is the model until the first report.
  return { model: current || a.usageModel || setting('model') || '', effort: effort || setting('effort') };
}
export interface InterruptedV { resumable: boolean; atMs: number; folder: string; stillRunning?: boolean; reasonKey?: string }

// ADR-0205: only known reasons select a local message. Older machines say nothing.
function interruptionReason(b: { notBroughtBack?: string | null; notBroughtBackCode?: string | null }): string | undefined {
  switch (b.notBroughtBack) {
    case 'not_covered': return 'interrupted-not-covered';
    case 'no_session': return 'interrupted-no-session';
    case 'cooldown': return 'interrupted-cooldown';
    case 'over_limit': return 'interrupted-over-limit';
    case 'refused': {
      // Only a machine's own explanations apply here. No person pressed Resume or signed a request.
      const code = b.notBroughtBackCode;
      switch (code) {
        case 'agent.folder_changed':
        case 'agent.parent_not_running':
        case 'agent.session_missing':
        case 'agent.still_running':
          return resumeReasonKey(code);
        case 'agent.not_interrupted': return 'resume-failed-gone';
        default: return 'interrupted-refused';
      }
    }
    default: return undefined;
  }
}

function resumePermissionReason(value: string | null | undefined): ResumePermissionReason | undefined {
  if (value === 'policy_forbids' || value === 'restore_disabled' || value === 'option_unavailable') return value;
}

type OptionWire = { id?: string | null; name?: string | null; description?: string | null; skipsPermissions?: boolean | null };
const optionsOf = (l: readonly OptionWire[] | null | undefined, modes: boolean): SessionOptionModel[] =>
  (l ?? []).map((o) => ({ id: o.id ?? '', name: o.name ?? '', description: o.description ?? '', skipsPermissions: modes && !!o.skipsPermissions })).filter((o) => o.id);
// ADR-0090: an agent's settings and slash commands, as the hub sent them (`SessionConfigCategory` 1..5, `SessionConfigType` 1 select, 2 boolean).
// Bounded here too (a node holds to 64 options of 64 choices and 100 commands); an option with no id cannot be set and is dropped.
const CATEGORIES: readonly ConfigCategory[] = ['', 'mode', 'model', 'model_config', 'thought_level', 'custom'];
type ConfigWire = { id?: string | null; name?: string | null; description?: string | null; category?: number | null; type?: number | null; current?: string | null; choices?: readonly OptionWire[] | null; skipsPermissions?: boolean | null };
export function configOf(list: readonly ConfigWire[] | null | undefined): ConfigOptionModel[] {
  return (list ?? []).filter((o) => o.id).slice(0, 64).map((o) => ({
    id: o.id ?? '', name: o.name ?? '', description: o.description ?? '', category: CATEGORIES[o.category ?? 0] ?? '',
    type: o.type === 2 ? 'boolean' as const : 'select' as const, current: o.current ?? '',
    choices: (o.choices ?? []).filter((c) => c.id).slice(0, 64).map((c) => ({ id: c.id ?? '', name: c.name ?? '', description: c.description ?? '', skipsPermissions: !!c.skipsPermissions })),
    skipsPermissions: !!o.skipsPermissions,
  }));
}
export function commandsOf(list: readonly { name?: string | null; description?: string | null; inputHint?: string | null }[] | null | undefined): CommandModel[] {
  const seen = new Set<string>();
  // The first of a repeated name wins (the hub dedupes too): two rows with one name would act as one.
  return (list ?? []).filter((c) => { const n = (c.name ?? '').replace(/^\/+/, '').toLowerCase(); if (!n || seen.has(n)) return false; seen.add(n); return true; }).slice(0, 100).map((c) => ({ name: c.name ?? '', description: c.description ?? '', inputHint: c.inputHint ?? '' }));
}
const emptySession = (): SessionModel => ({ modes: [], models: [], currentMode: '', currentModel: '', contextTokens: 0, contextWindow: 0 });

// ADR-0058: a usage report's context level and the agent's own cost, folded like the hub does (a new currency starts the sum again).
function addUsage(a: AgentV, u: Record<string, any>): void {
  const ctx = num(u.contextTokens), size = num(u.contextWindow);
  const hasCost = u.costMicros !== undefined && u.costMicros !== null && !!u.currency;
  if (!ctx && !size && !hasCost) return;
  const s = a.session ? { ...a.session } : emptySession(); // Keep earlier tiles intact for rows comparing sessions.
  if (ctx || size) { s.contextTokens = ctx; s.contextWindow = size; }
  if (hasCost) {
    if (s.currency !== u.currency) { s.currency = u.currency; s.costMicros = 0; }
    s.costMicros = (s.costMicros ?? 0) + num(u.costMicros);
  }
  a.session = s;
}
export interface CheckoutV { nodeId: string; projectId: string; path: string }
// ADR-0101: `scopes`, `alwaysLabel` and `alwaysOptionId` as the machine announced them (after its policy).
// ADR-0028 Amendment A: `signedDetail`, the machine verifies a single decision over `agora-approval-v2` (the action and the detail's hash).
export interface ApprovalV { agentId: string; action: string; detail: string; expiresAtMs: number; scopes?: number[]; alwaysLabel?: string; alwaysOptionId?: string; signedDetail?: boolean; requestedAtMs?: number }

// ADR-0101: the always fields of a request as they came (nothing trimmed: an always answer is signed over them exactly).
const alwaysFields = (p: { scopes?: readonly (number | null)[] | null; alwaysLabel?: string | null; alwaysOptionId?: string | null }): Pick<ApprovalV, 'scopes' | 'alwaysLabel' | 'alwaysOptionId'> =>
  p.scopes?.length ? { scopes: p.scopes.map((x) => Number(x ?? 0)), alwaysLabel: p.alwaysLabel ?? '', alwaysOptionId: p.alwaysOptionId ?? '' } : {};

const HANDOFF_STATES = ['pending', 'delivered', 'failed', 'unresolved'] as const;
type HandoffState = typeof HANDOFF_STATES[number];

export interface HandoffDeliveryModel {
  id: string;
  receiver: string;
  receiverId?: string;
  state: HandoffState;
  errorCode: string;
  acknowledged: boolean;
}
interface HandoffDeliveryV extends HandoffDeliveryModel { taskKey: string }

const HANDOFF_SETTLED_MAX = 256;
export const handoffSettled = (delivery: HandoffDeliveryModel) =>
  delivery.state === 'delivered' || delivery.state === 'failed' || delivery.acknowledged;

function recordHandoff(v: View, row: agora.v1.TaskHandoffDeliveryChanged.$Properties): void {
  const id = row.deliveryId ?? '';
  const state = HANDOFF_STATES[Number(row.state ?? 0) - 1];
  if (!id || !state || !row.projectId || !row.taskId) return;
  const delivery = {
    id, state, taskKey: `${row.projectId}/${row.taskId}`, receiver: row.receiverAgentId ?? '',
    errorCode: row.errorCode ?? '', acknowledged: row.acknowledged ?? false,
  };
  v.handoffDeliveries.delete(id);
  v.handoffDeliveries.set(id, delivery);
  if (handoffSettled(delivery)) {
    const settled = [...v.handoffDeliveries.values()].filter(handoffSettled);
    if (settled.length > HANDOFF_SETTLED_MAX) v.handoffDeliveries.delete(settled[0]!.id);
  }
}

export interface TaskReviewModel {
  /** A flow report on work that already awaits a decision on the same board. */
  reviews?: string;
  revision: number;
  reportRevision?: NonNullable<agora.v1.TaskReview.$Properties['reportRevision']>;
  state: 'pending' | 'accepted' | 'returned';
  decidedAtMs?: number;
  /** ADR-0163 Amendment A: a person sent the task to review themselves; no agent reported it. */
  byPerson?: true;
}

function reviewOf(row: agora.v1.TaskReview.$Properties): TaskReviewModel | undefined {
  const revision = num(row.reportRevision);
  const states = agora.v1.TaskReviewState;
  const state = row.state === states.TASK_REVIEW_STATE_PENDING ? 'pending'
    : row.state === states.TASK_REVIEW_STATE_ACCEPTED ? 'accepted'
    : row.state === states.TASK_REVIEW_STATE_RETURNED ? 'returned' : undefined;
  if (revision > 0 && state) {
    const decidedAtMs = num(row.decidedAtMs);
    const byPerson = !!row.reportedByUserId && !row.reportingAgentId;
    return { revision, state, ...(decidedAtMs > 0 && decidedAtMs <= 8.64e15 ? { decidedAtMs } : {}), ...(byPerson ? { byPerson: true as const } : {}) };
  }
}

function recordReview(v: View, key: string, row: agora.v1.TaskReview.$Properties): void {
  const review = reviewOf(row);
  if (review) v.reviews.set(key, review);
}

// ADR-0131: `pickupEligible` is the owner's mark for automatic pickup; `pickedUp` the last pickup a rule made (the agent's hub-wide key).
export interface TaskV { reviews?: string; /** ADR-0049 Amendment B addendum: held by an agent this person's grants do not show (the hub left the owner out). */ ownerHidden?: boolean; shared?: boolean; historyPos?: number; fields?: agora.v1.TaskFields.$Properties; anchor?: agora.v1.TaskAnchor.$Properties; projectId: string; title: string; ownerId: string; done: boolean; parentTaskId?: string; pickupEligible?: boolean; pickedUp?: { agentId: string; atMs: number };
  /** ADR-0156 slice 3: on the shared board, the holder's checkpoint at the claim as it stands (the hub drops it at the task's next
   *  write, as `taskChanged` does here) and the task's last transfer, from the snapshot or the hub's TRANSFERRED line. */
  checkpoint?: agora.v1.TaskCheckpoint.$Properties; lastTransfer?: agora.v1.TaskTransferRecord.$Properties;
  /** t-6005 S5b: the card's place in its flow, from the snapshot (`TaskSnapshot.flow_run`). */
  flowAtMs?: number; flowRun?: TaskFlowRun }
export interface LocalBoardV {
  writer: string;
  projectId: string;
  revision: bigint;
  state: agora.v1.LocalTaskBoardState;
  /** t-6238: the board holds the project's team alone (Review off, ADR-0155), as its last state statement said. Never set by an older node. */
  teamOnly?: boolean;
  tasks: Map<string, agora.v1.LocalTaskBoardRow.$Properties & { flowAtMs?: number }>;
}

function localBoardKey(writer: string, projectId: string): string {
  return JSON.stringify([writer, projectId]);
}

/** Whether `writer`'s own board of `projectId` was handed over to the hub's board: its team is no longer the writer's (t-3134). */
function handedOver(v: View, writer: string, projectId: string): boolean {
  return v.localReviewBoards?.get(localBoardKey(writer, projectId))?.state === agora.v1.LocalTaskBoardState.LOCAL_TASK_BOARD_STATE_PROMOTED;
}

function recordLocalBoard(
  v: View, writer: string, change: agora.v1.LocalTaskBoardChanged.$Properties, atMs?: number,
): void {
  const projectId = change.projectId ?? '';
  const revision = BigInt(change.revision?.toString() ?? '0');
  if (!writer || writer === 'hub' || !projectId || revision <= 0n) return;
  const states = agora.v1.LocalTaskBoardState;
  const state = change.state ?? states.LOCAL_TASK_BOARD_STATE_UNSPECIFIED;
  const key = localBoardKey(writer, projectId);
  const boards = (v.localReviewBoards ??= new Map());
  const before = boards.get(key);
  if (before && (before.state === states.LOCAL_TASK_BOARD_STATE_PROMOTED || revision < before.revision)) return;
  if (before && revision === before.revision && state !== states.LOCAL_TASK_BOARD_STATE_UNSPECIFIED && state !== before.state) return;
  const board = before ?? { writer, projectId, revision, state: states.LOCAL_TASK_BOARD_STATE_WRITABLE, tasks: new Map() };
  board.revision = revision;
  if (state !== states.LOCAL_TASK_BOARD_STATE_UNSPECIFIED) {
    board.state = state;
    // t-6238: a state statement says whether the board holds the team alone; a card's change leaves it.
    if (change.teamOnly) board.teamOnly = true;
    else delete board.teamOnly;
  }
  // ADR-0155 (t-2931 slice 3d-3): the machine's team leaves with its handed-over board, and the hub's board writes the team from then on.
  if (state === states.LOCAL_TASK_BOARD_STATE_PROMOTED) {
    board.tasks.clear();
    v.teams?.delete(teamKey(projectId, writer));
  } else if (change.upsert?.taskId) {
    const row = change.upsert, was = board.tasks.get(change.upsert.taskId);
    // An edit of the card is no move of its run: the time the run came to its step stays, unknown too.
    const at = row.flowRun && was?.flowRun && sameFlowRun(flowRunOf(was.flowRun), flowRunOf(row.flowRun)) ? was.flowAtMs : atMs;
    board.tasks.set(change.upsert.taskId, at && row.flowRun ? { ...row, flowAtMs: at } : row);
  }
  else if (change.removeTaskId) board.tasks.delete(change.removeTaskId);
  boards.set(key, board);
}

export interface LeaseV { agentId: string; path: string; expiresAtMs: number }
// `producer` is the machine that recorded it; `paired` marks a copy already matched with its twin (#905). `via` is the machine whose
// word alone names the sender: a copy recorded by another machine than the sender's (a receiver's, or a forged one) that neither the
// sender's machine nor the hub has confirmed.
export interface MessageV { from: string; to: string; body: string; atMs: number; producer?: string; paired?: boolean; via?: string; person?: PersonV }
/** t-3741: what a person wrote in Team chat from a window, as the hub recorded it (`PersonMessagePosted`). `projectId` is the hub's
 *  (folded); `project` is the project's name as this window lists it, set in rows. */
export interface PersonV { messageId: string; personId: string; name: string; delivered: number; projectId: string; project?: string }
/** t-3741: the channel a person's post to everyone in a project goes to (`[#team]` at the agents). */
export const TEAM_CHANNEL = '#team';

/** What became of a request, as its machine said: a person's answer, or its end without one (it ran out of time, its agent ended). */
export type Resolved = 'allowed' | 'denied' | 'ended';

export interface View {
  pos: number;
  workspaces: Map<string, WorkspaceV>;
  agentWorkspaces: Map<string, string>;
  everyone?: PastMessage[]; // ADR-0192, hub records only, newest first. Never mixed with project messages.
  messages: MessageV[]; // the latest agent-to-agent messages, oldest first
  nodes: Map<string, NodeV>;
  checkouts: Map<string, CheckoutV>;
  worktrees: Map<string, WorktreeV>;
  agents: Map<string, AgentV>;
  approvals: Map<string, ApprovalV>;
  handoffDeliveries: Map<string, HandoffDeliveryV>;
  reviews: Map<string, TaskReviewModel>;
  reviewProjects: Set<string>;
  tasks: Map<string, TaskV>; // the shared board's tasks seen since this window opened (ADR-0039)
  localReviewBoards?: Map<string, LocalBoardV>;
  leases: Map<string, LeaseV>;
  withTerminal: Set<string>; // agents that have a terminal; the others (chat agents) are talked to with prompts
  // ADR-0053: agents forgotten while this window watched. The hub keeps them, hidden, so a later `AgentInterrupted` about one does not
  // list it again; only a new `AgentStarted` of the id does.
  forgottenAgents?: Set<string>;
  // ADR-0061: node id -> the devices it says it trusts (its last `NodeTrustedDevices`).
  trusted?: Map<string, string[]>;
  // ADR-0091: the newest plan-limit observation per machine, tool and window (node, then `<tool>\0<window>`); at most `MAX_QUOTA` windows per machine.
  quota?: Map<string, Map<string, QuotaV>>;
  // #1150: machine -> the ids of its last `RESOLVED_KEPT` decided approvals seen since the snapshot, oldest first (a Set keeps insertion
  // order). A request a machine records after its decision brings no card back, as in the hub's view (`View::resolved_approvals`).
  resolved?: Map<string, Map<string, Resolved>>;
  // ADR-0088: the open forwards this window was told of (the hub sends a forward's changes to the person who opened it), and the
  // latest "my app is on port N" suggestions (the owner's window), newest last.
  forwards?: Forward[];
  // The forwards this window was told ended (`node/forward`), so a list asked before cannot bring one back.
  forwardsEnded?: Set<string>;
  previewSuggestions?: PreviewSuggestion[];
  // ADR-0196 (B): the addresses agents asked to open, offered to the person who started them (the hub sends them only there), oldest
  // first; a renewal replaces its offer.
  openUrlOffers?: OpenUrlOffer[];
  // ADR-0196 (D2): the real browsers the machines say run in their agents' process trees, also of a machine that is offline now.
  browsers?: OpenBrowser[];
  // ADR-0142: how the latest agent installs ended (the owner's window), newest last; a machine speaks for itself only.
  installsFinished?: InstallFinished[];
  // ADR-0166: how the latest runs of agents' own updaters ended (the owner's window), newest last; a machine speaks for itself only.
  selfUpdatesFinished?: SelfUpdateFinished[];
  // ADR-0166: the output lines of updaters running now, by update id (memory only, the owner's window; `net/live.ts` keeps them across
  // snapshots of this connection).
  selfUpdateLog?: Map<string, SelfUpdateLine[]>;
  // ADR-0130: project -> the log position of the hub's last `ProjectNoticesChanged` for it (a content-free hint; the notices themselves
  // are read with `ProjectNoticesPage`, net/notices.ts).
  noticeHints?: Map<string, number>;
  /** ADR-0130 Amendment B: how many times the hub said this person's own notices changed on this connection (`PersonalNoticesChanged`). */
  personalHint?: number;
  /** ADR-0161: hub-wide agent id -> what it is doing now, in one line (net/activity.ts); filled by the snapshot and the frames only. */
  activity?: Map<string, ActivityV>;
  /** t-6183 (M7.3): when this window's latest snapshot arrived (its own clock; `net/live.ts`). A certificate end at or before it is the
   * hub's word after that end, so a machine shown as needing to join again was not renewed meanwhile (`net/certLapse.ts`). */
  snapshotAtMs?: number;
  /** t-606: the pending sign-ins of ACP agents (the owner's window), keyed `<node>/<agent>`, and how the latest ones ended. */
  signIns?: Map<string, PendingSignIn>;
  // ADR-0086 step 2: the hub record in force (the owner's full window only: it names internal addresses).
  hubRecord?: agora.v1.IHubRecord;
  signInsEnded?: { key: string; outcome: SignInOutcome }[];
  /** ADR-0155: each board's team (`teamKey`), as its writer stated it. */
  teams?: Map<string, TeamV>;
  /** ADR-0174: the machines refusing a shared project's team (the owner's full window only), by project id then machine id. */
  teamRefusals?: TeamRefusals;
  /** ADR-0155 Amendment B: the hub's notices of gives carried for a leader that wait for the owner's grant (owner's full window only). */
  giveRefusals?: GiveRefusals;
  /** ADR-0169: each board's flow as its writer last changed it, keyed by its board. In-force flows can arrive in the scoped snapshot;
   * later FlowChanged events update them. A fresh snapshot replaces this View rather than carrying an older session's facts. */
  flows?: Map<string, FlowChangedV>;
  /** Reports a machine made about one of its agents before that agent's start, held for it by hub-wide id (as the hub's view holds
   * them, `View::early`). This window's own: never from a snapshot, which already shows them on the started agent. */
  early?: Map<string, EarlyV>;
}
/** The reports held for one agent not started yet: the last of each kind, in arrival order. */
interface EarlyV { producer: string; firstSeq: number; lastAtMs: number; bytes: number; events: Ev[] }
// As the hub (`EARLY_HELD_MS` and the rest): by the machine's own clock, per machine, the oldest agent out first.
const EARLY_HELD_MS = 60_000;
const EARLY_AGENTS_PER_NODE = 64;
const EARLY_BYTES_PER_NODE = 256 * 1024;
const EARLY_KINDS = new Set<string>(['agentSessionOptions', 'agentSessionConfig', 'agentCommands', 'agentSessionReported', 'agentStateChanged']);
export interface QuotaV { nodeId: string; tool: string; window: string; usedPercent: number; resetsAtMs: number; observedAtMs: number }
const MAX_QUOTA = 64; // per machine, as the hub
const QUOTA_SKEW_MS = 120_000;

/** How many Team chat messages a window holds (the Team chat place shows them all, t-4360). */
export const HELD_MESSAGES = 50;
const MAX_MESSAGES = HELD_MESSAGES;
/** ADR-0142: how many finished installs a window keeps. */
const MAX_INSTALLS_FINISHED = 20;
const MAX_SUGGESTIONS = 20;
const RESOLVED_KEPT = 256; // decided approvals remembered per machine, as the hub (`RESOLVED_APPROVALS_KEPT`)

// Match agora-core's NFC normalization and per-character lease folding.
function leaseKey(agentId: string, path: string): string {
  const folded = Array.from(path.normalize('NFC'), ch => Array.from(ch.toUpperCase(), upper => upper.toLowerCase()).join('')).join('');
  return `${agentId}\u0000${folded}`;
}

export function emptyView(): View {
  return { pos: 0, workspaces: new Map(), agentWorkspaces: new Map(), messages: [], nodes: new Map(), checkouts: new Map(), worktrees: new Map(), agents: new Map(), approvals: new Map(), tasks: new Map(), reviews: new Map(), reviewProjects: new Set(), handoffDeliveries: new Map(), leases: new Map(), withTerminal: new Set() };
}

export function fromSnapshot(s: agora.v1.Snapshot.$Properties): View {
  const v = emptyView();
  v.pos = num(s.pos);
  for (const w of s.workspaces ?? []) v.workspaces.set(w.workspaceId ?? '', { nodeId: w.nodeId ?? '', projectId: w.projectId ?? '', path: w.path ?? '', gitRoot: w.gitRoot ?? '', branch: w.branch ?? '', managed: !!w.managedWorktree, filesChanged: w.filesChanged ?? 0, changesMark: changesMarkAt(v.pos) });
  for (const a of s.agentWorkspaces ?? []) v.agentWorkspaces.set(a.agentId ?? '', a.workspaceId ?? '');
  // ADR-0176: each folder that still holds work, as the hub keeps its last event (ids already hub-wide, as `workspaces`).
  for (const h of s.workspaceHeld ?? []) {
    const w = v.workspaces.get(h.workspaceId ?? '');
    if (w) w.held = heldOf(h);
  }
  for (const n of s.nodes ?? []) {
    v.nodes.set(n.nodeId ?? '', {
      hostname: n.hostname ?? '', ...(n.displayName ? { displayName: n.displayName } : {}), os: n.os ?? '', online: !!n.online, lastEventMs: num(n.lastEventMs),
      agentsRunning: n.agentsRunning ?? 0,
      memoryBytes: Number(n.memoryUsedBytes ?? 0), build: n.build ?? '', terminalsOpen: n.terminalsOpen ?? 0,
      // ADR-0069: the node's program, only when its folder is not on that machine's PATH.
      binary: n.binary ?? '',
      machine: machineFiguresOf(n, num(n.resourcesAtMs)),
      ...(n.capabilities ? { capabilities: nodeCapabilities(n.capabilities.names ?? []) } : {}),
      releaseTarget: n.releaseTarget ?? '', updateChannel: n.updateChannel ?? '',
      takesUpdates: !!n.capabilities?.names?.includes(NODE_UPDATE_CAPABILITY),
      ...(n.hubLocal ? { hubLocal: true } : {}),
      ...(autoWord(n.updateAuto, AUTO_WORDS) ? { updateAuto: autoWord(n.updateAuto, AUTO_WORDS) } : {}),
      ...(autoWord(n.updateAutoOff, AUTO_OFF_WORDS) ? { updateAutoOff: autoWord(n.updateAutoOff, AUTO_OFF_WORDS) } : {}),
      ...(takeOverOf(n.nodeId ?? '', n.standbyGrant) ? { takeOver: takeOverOf(n.nodeId ?? '', n.standbyGrant) } : {}),
      ...(followingOf(n.standbyFollowing, num(n.standbyFollowingSinceMs)) ? { following: followingOf(n.standbyFollowing, num(n.standbyFollowingSinceMs)) } : {}),
      notReady: notReadyOf(n.standbyReady), tunnel: n.sshTunnel?.reason || undefined,
      ...(missingOf(n.missingProjects) ? { missingProjects: missingOf(n.missingProjects) } : {}),
      ...(rootStepOf(n.rootStepBuild, n.rootStepCommand) ? { rootStep: rootStepOf(n.rootStepBuild, n.rootStepCommand) } : {}),
      ...(agentNamespacesOf(n.agentNamespaces, n.agentNamespacesFix) ? { agentNamespaces: agentNamespacesOf(n.agentNamespaces, n.agentNamespacesFix) } : {}),
      ...leavesOpenField(n),
      ...(machineTypingOf(n.typing) ? { typing: machineTypingOf(n.typing) } : {}),
      ...(num(n.certEndsAtMs) > 0 ? { certEndsMs: num(n.certEndsAtMs) } : {}),
      ...(jobsOf(n.jobs) ? { jobs: jobsOf(n.jobs) } : {}),
      ...(n.agentsPause?.length ? { pauses: n.agentsPause.slice(0, 8).map((p) => pauseOf(p, (id) => id).pause) } : {}),
    });
  }
  for (const n of s.nodes ?? []) if (n.trustedDeviceIds?.length) (v.trusted ??= new Map()).set(n.nodeId ?? '', [...n.trustedDeviceIds]);
  for (const c of s.checkouts ?? []) {
    v.checkouts.set(c.checkoutId ?? '', { nodeId: c.nodeId ?? '', projectId: c.projectId ?? '', path: c.path ?? '' });
  }
  for (const w of s.worktrees ?? []) {
    v.worktrees.set(w.worktreeId ?? '', {
      checkoutId: w.checkoutId ?? '', path: w.path ?? '', branch: w.branch ?? '', filesChanged: w.filesChanged ?? 0, changesMark: changesMarkAt(v.pos),
    });
  }
  for (const a of s.agents ?? []) {
    const unread = a.running && unreadOf(a.unreadMessages, a.unreadSinceMs, Date.now(), a.unreadKeys, a.unreadWakeReason, a.unreadWakeOutcome, a.unreadBox, a.unreadWakeTurn);
    const line = a.running && a.agentId ? activityOf(a.activity, Date.now()) : undefined;
    if (line && a.agentId) (v.activity ??= new Map()).set(a.agentId, line);
    if (a.browsers?.length) v.browsers = browsersFromSnapshot(v.browsers ?? [], a.nodeId ?? '', a.agentId ?? '', a.browsers);
    v.agents.set(a.agentId ?? '', {
      launchProjectId: a.projectId ?? '',
      nodeId: a.nodeId ?? '', worktreeId: a.worktreeId ?? '', kind: a.kind ?? '', state: a.state ?? 0,
      reported: !!a.reported, running: !!a.running, sinceMs: Math.min(num(a.stateSinceMs), Date.now()),
      ...(a.running && a.runId?.length === 16 ? { runId: a.runId } : {}),
      tokens: num(a.inputTokens) + num(a.outputTokens),
      parentId: a.parentAgentId || remoteParent(a.parentNodeId, a.parentNodeAgentId),
      ...(!a.running && num(a.pausedAtMs) > 0 ? { paused: { pauseId: a.pauseId ?? '', atMs: num(a.pausedAtMs), code: a.pauseCode ?? '' } } : {}),
      ...(!a.running && !a.interrupted && a.restartable ? { restartable: { resumable: !!a.resumable } } : {}),
      ...(a.interrupted ? { interrupted: { resumable: !!a.resumable, atMs: num(a.interruptedAtMs), folder: a.folder ?? '', stillRunning: !!a.stillRunning, reasonKey: interruptionReason(a) }, sinceMs: num(a.interruptedAtMs) || Math.min(num(a.stateSinceMs), Date.now()) } : {}),
      skipsPermissions: !!a.skipsPermissions,
      resumePermissionReason: a.skipsPermissions ? undefined : resumePermissionReason(a.resumePermissionReason),
      ...confinementFields(a.confinement, a.confinementOnRestart),
      ...keptField(a.kept),
      ...accountField(a.accountId),
      // #902: how a closed agent ended (`AgentSnapshot.exit_code`), so a reloaded window still shows one that failed as failed.
      ...(!a.running && a.exitCode !== undefined && a.exitCode !== null ? { exitCode: a.exitCode } : {}),
      ...(a.running && a.alwaysAllowed?.length ? { alwaysAllowed: a.alwaysAllowed.slice(-ALWAYS_LIST_MAX).map((action) => ({ id: '', action })) } : {}),
      ...(a.running && a.runsInside && insideKind(a.runsInside) ? { runsInside: a.runsInside } : {}),
      ...(a.launchSettings?.length ? { launchSettings: a.launchSettings.slice(0, 8).map((s) => ({ id: s.id ?? '', value: s.value ?? '' })) } : {}),
      ...(a.model ? { usageModel: a.model } : {}),
      ...(a.sharedItems?.length ? { sharedItems: sharedItemsOfStart(a.sharedItems) } : {}),
      ...(runHex(a.firstRunId) ? { firstRunId: runHex(a.firstRunId) } : {}),
      ...(roleOf(a.teamRole) ? { teamRole: roleOf(a.teamRole) } : {}),
      ...(unread ? { unread } : {}),
      ...(a.running && resourcesOf(a.resources) ? { resources: withHistory(resourcesOf(a.resources), undefined) } : {}),
      // Quiet is counted from here: what came before this window opened is not known.
      ...(a.running ? { life: { signMs: Date.now(), ...(resourcesOf(a.resources) ? { cpuMs: Date.now() } : {}), ...(line || a.model ? { tells: true } : {}) } } : {}),
      ...(a.running && reachOf(a.meshReach, a.meshReachReason) ? { reach: reachOf(a.meshReach, a.meshReachReason) } : {}),
      // t-6402: a stopped agent the hub says mail may resume.
      ...(!a.running && stoppedReachOf(a.meshReach, a.meshReachReason) ? { reach: stoppedReachOf(a.meshReach, a.meshReachReason) } : {}),
    });
    const modes = optionsOf(a.modes, true), models = optionsOf(a.models, false);
    const reported = a.costMicros !== undefined && a.costMicros !== null && !!a.currency;
    if (modes.length || models.length || num(a.contextTokens) || num(a.contextWindow) || reported) {
      const agent = v.agents.get(a.agentId ?? '');
      if (agent) agent.session = {
        modes, models, currentMode: a.currentMode ?? '', currentModel: a.currentModel ?? '',
        contextTokens: num(a.contextTokens), contextWindow: num(a.contextWindow),
        ...(reported ? { costMicros: num(a.costMicros), currency: a.currency ?? '' } : {}),
      };
    }
  }
  for (const tm of s.terminals ?? []) if (tm.agentId) v.withTerminal.add(tm.agentId);
  for (const project of s.reviewEnabledProjectIds ?? []) v.reviewProjects.add(project);
  for (const board of s.localReviewBoards ?? []) recordLocalBoard(v, board.nodeId ?? '', board);
  for (const t of s.tasks ?? []) {
    if (t.localBoardNodeId) {
      const board = v.localReviewBoards?.get(localBoardKey(t.localBoardNodeId, t.projectId ?? ''));
      if (t.taskId && board && board.state !== agora.v1.LocalTaskBoardState.LOCAL_TASK_BOARD_STATE_PROMOTED) board.tasks.set(t.taskId, t);
      continue;
    }
    const key = `${t.projectId ?? ''}/${t.taskId ?? ''}`;
    v.tasks.set(key, { ...(t.reviews ? { reviews: t.reviews } : {}), projectId: t.projectId ?? '', title: t.title ?? '', ownerId: t.claimedByAgentId ?? '', done: !!t.done, ...(t.parentTaskId ? { parentTaskId: t.parentTaskId } : {}), ...(t.anchor ? { anchor: t.anchor } : {}), ...(t.fields ? { fields: t.fields } : {}),
      ...(t.ownerRedacted && !t.claimedByAgentId ? { ownerHidden: true } : {}), ...(t.pickupEligible ? { pickupEligible: true } : {}), ...(t.pickedUp?.agentId ? { pickedUp: { agentId: t.pickedUp.agentId, atMs: num(t.pickedUp.atMs) } } : {}),
      ...(t.checkpoint ? { checkpoint: t.checkpoint } : {}), ...(t.lastTransfer ? { lastTransfer: t.lastTransfer } : {}), ...withFlowRun(t.flowRun) });
    if (t.review) recordReview(v, key, t.review);
  }
  for (const row of s.team ?? []) {
    const team = teamOf(row);
    if (team && !(team.writer && handedOver(v, team.writer, team.projectId))) keepTeam(v.teams ??= new Map(), team);
    if (!row.localBoardNodeId && (row.refusedBy?.length ?? 0) > 0) keepRefusedBy(v.teamRefusals ??= new Map(), row);
  }
  // ADR-0169 (t-6005): each board's flow in force (enabled, or paused with its budget spent), as its writer's last change left it; a
  // change seen live after this snapshot moves it as usual. The statement comes in the owner's full window only.
  for (const f of s.flows ?? []) {
    const writer = f.localBoardNodeId ?? '';
    if (f.change && !(writer && handedOver(v, writer, f.change.projectId ?? ''))) {
      applyFlowChanged(v.flows ??= new Map(), writer || 'hub', f.change, 0);
      // ADR-0176: and how much of its budget it used, as its writer last counted it.
      if (f.use) applyFlowUse(v.flows, writer || 'hub', { projectId: f.change.projectId ?? '', flowSha256: f.change.flowSha256 ?? null, use: f.use });
    }
  }
  for (const l of s.leases ?? []) {
    v.leases.set(leaseKey(l.agentId ?? '', l.path ?? ''), { agentId: l.agentId ?? '', path: l.path ?? '', expiresAtMs: num(l.expiresAtMs) });
  }
  for (const p of s.approvals ?? []) {
    v.approvals.set(p.approvalId ?? '', {
      agentId: p.agentId ?? '', action: p.action ?? '', detail: p.detail ?? '', expiresAtMs: num(p.expiresAtMs), ...alwaysFields(p), ...(p.signedDetail ? { signedDetail: true } : {}),
      ...(num(p.requestedAtMs) ? { requestedAtMs: Math.min(num(p.requestedAtMs), Date.now()) } : {}),
    });
  }
  for (const row of s.taskHandoffDeliveries ?? []) recordHandoff(v, row);
  foldRecentMessages(v, s.recentMessages ?? []);
  // t-606: the pending sign-ins (the hub sends them to the owner only).
  if (s.hubRecord) v.hubRecord = s.hubRecord;
  for (const si of s.signIns ?? []) {
    const p = pendingOf(si.nodeId ?? '', si.required);
    const terminalId = si.terminalId ?? '';
    if (p && p.node) keepSignIn(v, terminalId === `t-signin-${p.agentId}` ? { ...p, terminalId } : p);
  }
  return v;
}

/** t-606: how many ended sign-ins a window remembers. */
const SIGN_INS_ENDED = 20;

function keepSignIn(v: View, p: PendingSignIn): void {
  const all = (v.signIns ??= new Map());
  const key = `${p.node}/${p.agentId}`;
  const prefix = `${p.node}/`;
  if (!all.has(key) && [...all.keys()].filter((k) => k.startsWith(prefix)).length >= SIGN_INS_PER_NODE) return;
  all.set(key, p);
}

// One mesh message, live or from the snapshot (ADR-0103), recorded by `producer` at `at`.
function postMessage(v: View, producer: string, at: number, b: agora.v1.MessagePosted.$Properties): void {
  const q = (id: string) => `${producer}/${id}`;
  const to = String(b.to ?? '');
  const from = String(b.fromAgentId ?? '');
  // #905: a message between machines is recorded by both: the sender's node (`to` is `<node>/<agent>`) and the receiver's,
  // whose `from` is already the hub-wide `<origin>/<agent>` (ADR-0031), so it is not qualified again. Message ids are per node
  // (ADR-0074), so the two copies are matched by sender, recipient and text from two machines, one with one: a message sent
  // twice stays two rows. A node may write any `from`: one that names another machine's agent is shown with the machine that
  // said so until the sender's machine or the hub (the shared board, which writes hub-wide ids) records the same message.
  const qualified = from.includes('/');
  const sender = qualified ? from : q(from);
  const vouched = !qualified || producer === 'hub' || producer === sender.split('/')[0];
  const m: MessageV = { from: sender, to: to.includes('/') || to.startsWith('#') ? to : q(to), body: b.body ?? '', atMs: at, producer, ...(vouched ? {} : { via: producer }) };
  // Two copies nobody confirmed (a receiver's and one some other node wrote) never vouch for each other.
  const twin = v.messages.find((x) => !x.paired && x.producer !== producer && (vouched || !x.via) && x.from === m.from && x.to === m.to && x.body === m.body);
  if (twin) {
    twin.paired = true;
    if (vouched) delete twin.via;
    return;
  }
  v.messages.push(m);
  if (v.messages.length > MAX_MESSAGES) v.messages.shift();
}

// Keep owner-only history separate from project conversations, unread counts and Team chat exports.
function everyoneMessage(v: View, producer: string, at: number, b: agora.v1.BroadcastRecord.$Properties) {
  if (producer !== 'hub' || !b.broadcastId || v.everyone?.some(m => m.id === b.broadcastId)) return;
  const records = v.everyone ??= [];
  records.unshift({
    id: b.broadcastId, name: b.personName ?? '', body: b.body ?? '', at, delivered: num(b.deliveredTo),
    wake: !!b.wake, deadlineMs: num(b.deadlineMs),
    scope: { projectIds: b.scope?.projectIds ?? [], nodeIds: b.scope?.nodeIds ?? [], kinds: b.scope?.kinds ?? [] },
  });
  if (records.length > MAX_MESSAGES) records.pop();
}

// t-3741: a person's Team chat message. Only the hub records one; any other producer's is dropped. It is one row (the hub sent each
// agent its copy and recorded it once), from the person, to one agent or to everyone in the project (`#team`).
function personMessage(v: View, producer: string, at: number, b: agora.v1.PersonMessagePosted.$Properties): void {
  if (producer !== 'hub') return;
  const messageId = String(b.messageId ?? '');
  if (messageId && v.messages.some((m) => m.person?.messageId === messageId)) return;
  const personId = String(b.personId ?? '');
  v.messages.push({
    from: `person:${personId}`, to: b.toAgentId ? String(b.toAgentId) : TEAM_CHANNEL, body: b.body ?? '', atMs: at, producer,
    person: { messageId, personId, name: String(b.personName ?? ''), delivered: num(b.deliveredTo), projectId: String(b.projectId ?? '') },
  });
  if (v.messages.length > MAX_MESSAGES) v.messages.shift();
}

// ADR-0103: the snapshot's newest messages, oldest first, folded in as the live ones are (pairing, `via`, the cap), but not through
// `applyEvent`'s position rule: their positions are at or before the snapshot's, which it would drop. Each position is folded once;
// one after the snapshot's is left to the live stream, which brings it. Any other body is ignored: history carries messages only.
function foldRecentMessages(v: View, recent: readonly agora.v1.PositionedEvent.$Properties[]): void {
  const folded = new Set<number>();
  const entries = recent
    .map((pe) => ({ pos: num(pe.pos), ev: pe.event }))
    .filter((x) => x.pos <= v.pos)
    .sort((a, b) => a.pos - b.pos);
  for (const { pos, ev } of entries) {
    if (!ev || folded.has(pos)) continue;
    if (ev.messagePosted) {
      folded.add(pos);
      postMessage(v, ev.producerId ?? '', num(ev.atMs), ev.messagePosted);
    } else if (ev.broadcastPosted) {
      folded.add(pos);
      everyoneMessage(v, ev.producerId ?? '', num(ev.atMs), ev.broadcastPosted);
    } else if (ev.personMessagePosted) {
      folded.add(pos);
      personMessage(v, ev.producerId ?? '', num(ev.atMs), ev.personMessagePosted);
    }
  }
}

// Applies one event at log position `pos`. An event at or before the view's position was already folded in
// (a resume replays the tail), so it is ignored: applying is idempotent.
export function applyEvent(v: View, pos: number, ev: Ev): void {
  // The hub sends session options, board metadata, tasks and leases that did not fit at the snapshot's position.
  const hubMetadata = ev.producerId === 'hub' && (
    ev.body === 'taskHandoffDeliveryChanged' || ev.body === 'taskReviewChanged' || ev.body === 'taskReviewEnabled'
    || ev.body === 'taskReviewDisabled' || ev.body === 'taskParentLinked'
    || ev.body === 'taskPickupEligible' || ev.body === 'taskPickedUp' || ev.body === 'taskAnchorChanged'
    // G020: tasks and leases that did not fit in the snapshot's frame follow it at its position.
    || ev.body === 'taskFieldsChanged' || ev.body === 'taskChanged' || ev.body === 'leaseGranted'
    // ADR-0130 Amendment B: the hub hands this hint to this person's windows only, at the position the window is at.
    || ev.body === 'personalNoticesChanged'
  );
  const replacing = pos === v.pos && (hubMetadata || ev.body === 'agentSessionConfig' || ev.body === 'agentCommands'
    || ev.body === 'agentQuotaObserved' || ev.body === 'localTaskBoardChanged');
  if (pos <= v.pos && !replacing) return;
  v.pos = pos;
  applyAt(v, pos, ev);
}

// Holds `ev`, a report about the agent `key` its machine has not started yet, in place of the one of its kind held before. That
// machine's agents held past `EARLY_HELD_MS` by this report's time go first; then its oldest, until it holds at most
// `EARLY_AGENTS_PER_NODE` agents and `EARLY_BYTES_PER_NODE` bytes.
function holdEarly(v: View, key: string, ev: Ev): void {
  const producer = ev.producerId ?? '';
  const at = num(ev.atMs);
  const early = (v.early ??= new Map());
  for (const [k, x] of early) if (x.producer === producer && x.lastAtMs + EARLY_HELD_MS < at) early.delete(k);
  const held: EarlyV = early.get(key) ?? { producer, firstSeq: num(ev.seq), lastAtMs: at, bytes: 0, events: [] };
  held.events = [...held.events.filter((x) => x.body !== ev.body), ev];
  held.bytes = held.events.reduce((n, x) => n + agora.v1.Event.encode(x).finish().length, 0);
  held.lastAtMs = at;
  early.set(key, held);
  for (;;) {
    let agents = 0, bytes = 0, oldest: [number, string] | undefined;
    for (const [k, x] of early) {
      if (x.producer !== producer) continue;
      agents += 1;
      bytes += x.bytes;
      if (!oldest || x.firstSeq < oldest[0]) oldest = [x.firstSeq, k];
    }
    if (!oldest || (agents <= EARLY_AGENTS_PER_NODE && bytes <= EARLY_BYTES_PER_NODE)) break;
    early.delete(oldest[1]);
  }
}

// Right after the start of the agent `key` at its machine's time `at`: the reports its machine made before it, in their order, as if
// they came now, unless they are older than `EARLY_HELD_MS`.
function applyEarly(v: View, pos: number, key: string, at: number): void {
  const held = v.early?.get(key);
  if (!held) return;
  v.early?.delete(key);
  if (held.lastAtMs + EARLY_HELD_MS < at) return;
  for (const ev of held.events) applyAt(v, pos, ev);
}

// One event's change to the view, at log position `pos` (`applyEvent` checked it).
function applyAt(v: View, pos: number, ev: Ev): void {
  const producer = ev.producerId ?? '';
  const q = (id: string | null | undefined) => `${producer}/${id ?? ''}`;
  // The hub's own events (the shared board) already carry `<node>/<agent>` ids.
  const qb = (id: string | null | undefined) => (producer === 'hub' ? (id ?? '') : q(id));
  const at = num(ev.atMs);
  const node = v.nodes.get(producer);
  if (node) node.lastEventMs = Math.max(node.lastEventMs, at);
  const e = ev as Record<string, any>;
  // A report about an agent its machine has not started yet is held for that start (`v.early`), not dropped.
  if (producer !== 'hub' && ev.body && EARLY_KINDS.has(ev.body)) {
    const id = String(e[ev.body]?.agentId ?? '');
    if (id && !id.includes('/') && !v.agents.has(q(id))) {
      holdEarly(v, q(id), ev);
      return;
    }
  }
  switch (ev.body) {
    // A folder is registered again for each agent started in it, with no count (#1017): the machine's Git watcher counts it and says
    // it again only when it changes, so a count already known for the folder stays.
    case 'workspaceRegistered': { const w = e.workspaceRegistered; const known = v.workspaces.get(q(w.workspaceId)); v.workspaces.set(q(w.workspaceId), { nodeId: producer, projectId: w.projectId ?? '', path: w.path ?? '', gitRoot: w.gitRoot ?? '', branch: w.branch ?? '', managed: !!w.managedWorktree, filesChanged: w.filesChanged || known?.filesChanged || 0, ...(known?.changesMark !== undefined ? { changesMark: known.changesMark } : {}) }); break; }
    case 'agentWorkspaceBound': v.agentWorkspaces.set(q(e.agentWorkspaceBound.agentId), q(e.agentWorkspaceBound.workspaceId)); break;
    case 'workspaceStatusChanged': { const w = v.workspaces.get(q(e.workspaceStatusChanged.workspaceId)); if (w) { w.filesChanged = e.workspaceStatusChanged.filesChanged ?? 0; w.changesMark = changesMark(e.workspaceStatusChanged); } break; }
    // ADR-0173 (t-5974 step 3): all zero says the folder holds nothing any more; each clock says since when.
    case 'workspaceHeldChanged': {
      const h = e.workspaceHeldChanged; const w = v.workspaces.get(q(h.workspaceId));
      if (w) w.held = heldOf(h);
      break;
    }
    // ADR-0086 step 2: only the hub's own event says which record is in force.
    case 'hubRecordPublished':
      if (producer === 'hub' && e.hubRecordPublished?.record) v.hubRecord = e.hubRecordPublished.record;
      break;
    // ADR-0086 Amendment B (t-947): only the hub's own event changes a machine's permission to take over.
    case 'standbyGrantChanged': {
      const g = e.standbyGrantChanged?.grant;
      const n = producer === 'hub' && g?.nodeId ? v.nodes.get(g.nodeId) : undefined;
      const k = n && g ? takeOverOf(g.nodeId ?? '', g) : undefined;
      if (n && k) n.takeOver = k;
      break;
    }
    // ADR-0086 step 4 (t-947 4d-4): only the hub's own event says how a standby machine follows; since when is the event's time.
    case 'standbyFollowingChanged': {
      const c = e.standbyFollowingChanged;
      const n = producer === 'hub' && c?.nodeId ? v.nodes.get(c.nodeId) : undefined;
      if (n) {
        const f = followingOf(c?.state, at);
        if (f) n.following = f; else delete n.following;
      }
      break;
    }
    case 'standbyReadyChanged': {
      const n = v.nodes.get(producer);
      if (n) n.notReady = notReadyOf(e.standbyReadyChanged);
      break;
    }
    case 'sshTunnelChanged': {
      const n = producer === 'hub' ? v.nodes.get(e.sshTunnelChanged?.nodeId ?? '') : undefined;
      if (n) n.tunnel = e.sshTunnelChanged?.reason || undefined;
      break;
    }
    // t-606: a machine speaks for its own pending sign-ins only.
    case 'agentSignInRequired': {
      const p = pendingOf(producer, e.agentSignInRequired);
      if (p) keepSignIn(v, p);
      break;
    }
    case 'agentSignInEnded': {
      const key = q(e.agentSignInEnded.agentId ?? '');
      v.signIns?.delete(key);
      v.signInsEnded = [...(v.signInsEnded ?? []).filter((x) => x.key !== key), { key, outcome: outcomeOf(e.agentSignInEnded.outcome) }].slice(-SIGN_INS_ENDED);
      break;
    }
    case 'nodeOnline': {
      const b = e.nodeOnline;
      dropBrowsers(v, b.nodeId);
      // The node's process started: what it ran before is gone, and its waiting approvals are lost.
      // F1421: an ended agent can be asked nothing; its settings and commands go, as after `agentExited` (a later snapshot has none).
      for (const a of v.agents.values()) if (a.nodeId === b.nodeId && a.running) {
        // As in the hub projection, only a new state takes the restart event's time.
        if (a.state !== 4 /* done */) a.sinceMs = at;
        a.running = false; a.runId = undefined; a.state = 4 /* done */; a.alwaysAllowed = undefined; a.runsInside = undefined; a.unread = undefined; a.reach = undefined;
        a.resources = undefined;
        if (a.session) a.session = { ...a.session, config: undefined, commands: undefined };
      }
      // t-6402: a stopped agent's `resume` too, as the hub clears it; the node says it again for each agent still dormant.
      for (const a of v.agents.values()) if (a.nodeId === b.nodeId) a.reach = undefined;
      for (const k of [...v.approvals.keys()]) if (k.startsWith(`${b.nodeId}/`)) v.approvals.delete(k);
      // t-606: its pending sign-ins lived in that process only.
      for (const k of [...(v.signIns?.keys() ?? [])]) if (k.startsWith(`${b.nodeId}/`)) v.signIns?.delete(k);
      for (const k of [...v.withTerminal]) if (k.startsWith(`${b.nodeId}/`)) v.withTerminal.delete(k);
      const was = v.nodes.get(b.nodeId);
      // The start says which program it is (`build`) and, ADR-0069, where it runs from when that folder is not on the PATH. The last
      // resources it reported stay until it reports new ones, as on the hub.
      v.nodes.set(b.nodeId, { hostname: b.hostname ?? '', ...(was?.displayName ? { displayName: was.displayName } : {}), os: b.os ?? '', online: true, lastEventMs: Math.max(at, was?.lastEventMs ?? 0), agentsRunning: was?.agentsRunning ?? 0, memoryBytes: was?.memoryBytes ?? 0, terminalsOpen: was?.terminalsOpen ?? 0, linkGen: was?.linkGen, build: b.build ?? '', binary: b.binary ?? '', machine: was?.machine, ...(was?.forgotten ? { forgotten: true } : {}),
        releaseTarget: b.releaseTarget ?? '', updateChannel: b.updateChannel ?? '', ...(was?.update ? { update: { ...was.update, startedSince: true } } : {}),
        ...(autoWord(b.updateAuto, AUTO_WORDS) ? { updateAuto: autoWord(b.updateAuto, AUTO_WORDS) } : {}),
        ...(autoWord(b.updateAutoOff, AUTO_OFF_WORDS) ? { updateAutoOff: autoWord(b.updateAutoOff, AUTO_OFF_WORDS) } : {}),
        // ADR-0132: the hub's word on the current link stays: after a restart the node's buffered start arrives after that word.
        ...(was?.capabilities ? { capabilities: was.capabilities } : {}), ...(was?.takesUpdates ? { takesUpdates: true } : {}),
        // Which machine runs from the hub's home does not change with its start: only a snapshot says it.
        ...(was?.hubLocal ? { hubLocal: true } : {}),
        // Neither does the owner's permission for it to take over, nor how its standby copy follows: only the hub's word changes them.
        ...(was?.takeOver ? { takeOver: was.takeOver } : {}), ...(was?.following ? { following: was.following } : {}),
        notReady: was?.notReady, tunnel: was?.tunnel,
        // ADR-0157 Amendment A: each start says them again, so a start that names none clears them.
        ...(missingOf(b.missingProjects) ? { missingProjects: missingOf(b.missingProjects) } : {}),
        // ADR-0151 Amendment A: so is the root step: the start that runs the new build says none.
        ...(rootStepOf(b.rootStepBuild, b.rootStepCommand) ? { rootStep: rootStepOf(b.rootStepBuild, b.rootStepCommand) } : {}),
        // ADR-0151 (t-10724): so is the word on its agents' namespaces.
        ...(agentNamespacesOf(b.agentNamespaces, b.agentNamespacesFix) ? { agentNamespaces: agentNamespacesOf(b.agentNamespaces, b.agentNamespacesFix) } : {}),
        // t-10728: so is what its confinement leaves open.
        ...leavesOpenField(b),
        // ADR-0041 Amendment C: how it gates typing is its own report, said after its start; only a new link forgets it.
        ...(was?.typing ? { typing: was.typing } : {}),
        // t-6183: when its certificate ends is the hub's word, said by a snapshot only.
        ...(was?.certEndsMs ? { certEndsMs: was.certEndsMs } : {}) });
      break;
    }
    // ADR-0070: the hub's record of a node's connection decides whether the machine is online; it never touches what the machine runs
    // (a link that goes down and up is not a process start). Only the hub writes it. A fact about a connection older than the latest
    // one that opened, or about a replaced one, changes nothing but "last seen".
    case 'nodeLink': {
      if (producer !== 'hub') break;
      const b = e.nodeLink;
      const id = b.nodeId ?? '';
      let n = v.nodes.get(id);
      if (!n) {
        if (!b.up) break;
        n = { hostname: '', os: '', online: true, lastEventMs: 0, agentsRunning: 0 };
        v.nodes.set(id, n);
      }
      n.lastEventMs = Math.max(n.lastEventMs, num(b.lastHeardMs));
      const gen = num(b.generation);
      const stale = gen < (n.linkGen ?? 0) || b.reason === agora.v1.NodeLinkReason.NODE_LINK_REASON_REPLACED;
      if (!stale) {
        for (const a of v.agents.values()) if (a.nodeId === id && a.unread) delete a.unread.reason;
        n.online = !!b.up;
        if (b.up) n.linkGen = gen;
        // ADR-0132: a new link knows nothing yet, and the current link's end leaves nothing known.
        n.capabilities = undefined;
        n.takesUpdates = undefined;
        // ADR-0041 Amendment C (t-3922): nor how it gates typing, until the machine says it again on this link; its end keeps the last
        // report, shown as last known.
        if (b.up) n.typing = n.notReady = n.tunnel = undefined;
        // ADR-0073: a forgotten machine that connects again is shown again, with what it still runs; one that stopped while it was
        // hidden stays forgotten, as the hub's `remember_node` keeps it.
        if (b.up && n.forgotten) {
          n.forgotten = false;
          for (const [key, a] of [...v.agents]) {
            if (a.nodeId !== id || !a.hidden) continue;
            if (a.running) a.hidden = false;
            else { v.agents.delete(key); v.agentWorkspaces.delete(key); v.withTerminal.delete(key); (v.forgottenAgents ??= new Set()).add(key); }
          }
        }
      }
      break;
    }
    // ADR-0073: only the hub writes it, for an offline machine. Its closed agents stay forgotten for good; what still runs there is
    // kept, hidden with the machine, and shown again if it comes back.
    // ADR-0073 Amendment A (t-6196): the owner's name for a machine; only the hub writes it, empty clears it.
    case 'nodeRenamed': {
      if (producer !== 'hub') break;
      const n = v.nodes.get(e.nodeRenamed.nodeId ?? '');
      if (n) { if (e.nodeRenamed.displayName) n.displayName = e.nodeRenamed.displayName; else delete n.displayName; }
      break;
    }
    case 'nodeForgotten': {
      if (producer !== 'hub') break;
      const id = e.nodeForgotten.nodeId ?? '';
      const n = v.nodes.get(id);
      if (n) { n.forgotten = true; delete n.displayName; delete n.jobs; }
      v.resolved?.delete(id); // #1150: its decisions are not remembered for it, as in the hub's view
      for (const [k, x] of v.early ?? []) if (x.producer === id) v.early?.delete(k); // nor the reports it made before its agents' starts
      for (const [key, a] of [...v.agents]) {
        if (a.nodeId !== id) continue;
        if (a.running) a.hidden = true;
        else { v.agents.delete(key); v.agentWorkspaces.delete(key); v.withTerminal.delete(key); (v.forgottenAgents ??= new Set()).add(key); }
      }
      break;
    }
    // ADR-0157 Amendment B: only the hub writes it. The machine's checkouts (with their worktrees) and workspaces at exactly that path
    // go; a later announcement of the same folder lists it again.
    case 'knownFolderForgotten': {
      if (producer !== 'hub') break;
      const node = e.knownFolderForgotten.nodeId ?? '';
      const path = e.knownFolderForgotten.path ?? '';
      for (const [key, c] of [...v.checkouts]) {
        if (c.nodeId !== node || c.path !== path) continue;
        v.checkouts.delete(key);
        for (const [w, wt] of [...v.worktrees]) if (wt.checkoutId === key) v.worktrees.delete(w);
      }
      for (const [key, w] of [...v.workspaces]) if (w.nodeId === node && w.path === path) v.workspaces.delete(key);
      break;
    }
    case 'nodeTrustedDevices': (v.trusted ??= new Map()).set(producer, [...(e.nodeTrustedDevices.deviceIds ?? [])]); break;
    // ADR-0041 Amendment C (t-3922): the producer's own machine (the event names none, so no machine reports another); one that says
    // nothing leaves a known report as it is.
    case 'nodeTyping': {
      const n = producer === 'hub' ? undefined : v.nodes.get(producer);
      const said = machineTypingOf(e.nodeTyping);
      if (n && said) n.typing = said;
      break;
    }
    case 'nodeOffline': {
      const n = v.nodes.get(e.nodeOffline.nodeId);
      if (n) n.online = false;
      break;
    }
    case 'checkoutDiscovered': {
      const b = e.checkoutDiscovered;
      v.checkouts.set(q(b.checkoutId), { nodeId: b.nodeId ?? '', projectId: b.projectId ?? '', path: b.path ?? '' });
      break;
    }
    case 'projectNoticesChanged': {
      // ADR-0130: only the hub's word; it says nothing but which project's notices to read again.
      const project = e.projectNoticesChanged.projectId;
      if (producer === 'hub' && project) (v.noticeHints ??= new Map()).set(project, pos);
      break;
    }
    case 'personalNoticesChanged': {
      // ADR-0130 Amendment B: only the hub's word; it says nothing but "read your own notices again".
      if (producer === 'hub') v.personalHint = (v.personalHint ?? 0) + 1;
      break;
    }
    case 'nodeCapabilitiesChanged': {
      // ADR-0132: the hub's word on the node's current link only.
      if (producer !== 'hub') break;
      const b = e.nodeCapabilitiesChanged;
      const n = v.nodes.get(b.nodeId ?? '');
      if (n && n.online && num(b.generation) === (n.linkGen ?? 0)) {
        n.capabilities = b.capabilities ? nodeCapabilities(b.capabilities.names ?? []) : undefined;
        n.takesUpdates = !!b.capabilities?.names?.includes(NODE_UPDATE_CAPABILITY);
      }
      break;
    }
    // ADR-0019 Amendment A (t-645): how an update of the producer's machine goes; the latest one is kept.
    case 'nodeUpdateProgress': {
      const b = e.nodeUpdateProgress;
      const n = v.nodes.get(producer);
      const stage = String(b.stage ?? '');
      if (n && UPDATE_STAGES.has(stage)) {
        n.update = { version: visible(String(b.version ?? '')).slice(0, 64), stage, code: visible(String(b.code ?? '')).slice(0, 64), atMs: num(b.atMs) || at, ...(b.byPolicy ? { byPolicy: true } : {}) };
      }
      break;
    }
    case 'nodeResources': {
      const n = v.nodes.get(e.nodeResources.nodeId);
      if (n) { n.agentsRunning = e.nodeResources.agentsRunning ?? 0; n.memoryBytes = Number(e.nodeResources.memoryUsedBytes ?? 0); n.terminalsOpen = e.nodeResources.terminalsOpen ?? n.terminalsOpen; n.machine = machineFiguresOf(e.nodeResources, at) ?? n.machine; }
      break;
    }
    case 'worktreeCreated': {
      const b = e.worktreeCreated;
      v.worktrees.set(q(b.worktreeId), { checkoutId: q(b.checkoutId), path: b.path ?? '', branch: b.branch ?? '', filesChanged: 0 });
      break;
    }
    case 'worktreeRemoved':
      v.worktrees.delete(q(e.worktreeRemoved.worktreeId));
      break;
    case 'gitStatusChanged': {
      const w = v.worktrees.get(q(e.gitStatusChanged.worktreeId));
      if (w) { w.filesChanged = e.gitStatusChanged.filesChanged ?? 0; w.changesMark = changesMark(e.gitStatusChanged); }
      break;
    }
    case 'agentStarted': {
      const b = e.agentStarted;
      // ADR-0197 (t-12005): an id started again in another project takes none of its jobs there, as the hub drops them.
      const before = v.agents.get(q(b.agentId));
      dropBrowsers(v, q(b.agentId));
      if (before?.launchProjectId !== undefined && before.launchProjectId !== (b.projectId ?? '')) dropJobs(v, q(b.agentId));
      if (b.worktreeId) v.agentWorkspaces.delete(q(b.agentId));
      // A new run of an id: whether it has a terminal is told again by the `terminalOpened` that follows (or not at all).
      v.withTerminal.delete(q(b.agentId));
      v.forgottenAgents?.delete(q(b.agentId));
      // ADR-0104 (#930): the node re-states a process it announced before under this id (taken up from the holder after its restart,
      // or in a resync). Its tokens, context level, own cost and start time stay, for that machine's own agent only; a new start, a
      // resume, a restart after a crash and an older node's start begin again from 0. The rest starts again as for any start (the
      // node re-states modes, settings, commands and always answers).
      const was = b.sameProcess ? v.agents.get(q(b.agentId)) : undefined;
      const kept = was && was.nodeId === producer ? was : undefined;
      const s = kept?.session;
      const session = s && (s.contextTokens || s.contextWindow || s.currency)
        ? { ...emptySession(), contextTokens: s.contextTokens, contextWindow: s.contextWindow, ...(s.currency ? { costMicros: s.costMicros, currency: s.currency } : {}) }
        : undefined;
      v.agents.set(q(b.agentId), {
      launchProjectId: b.projectId ?? '',
        nodeId: b.nodeId ?? '', worktreeId: q(b.worktreeId), kind: b.kind ?? '', state: 3 /* idle */,
        reported: false, running: true, tokens: kept ? kept.tokens : 0, startedMs: kept ? kept.startedMs : at,
        // The same process said again: an idle one keeps its time; any other state keeps it for the report that says it back.
        ...(kept?.running && kept.sinceMs && kept.state === 3 ? { sinceMs: kept.sinceMs } : { sinceMs: at }),
        ...(kept?.running && kept.sinceMs && kept.state !== 3 ? { resumed: { state: kept.state, sinceMs: kept.sinceMs } } : {}),
        runId: b.runId?.length === 16 ? b.runId : kept?.runId,
        parentId: b.parentAgentId ? q(b.parentAgentId) : remoteParent(b.parentNodeId, b.parentNodeAgentId),
        skipsPermissions: !!b.skipsPermissions,
        resumePermissionReason: b.skipsPermissions ? undefined : resumePermissionReason(b.resumePermissionReason),
        ...confinementFields(b.confinement, b.confinementOnRestart),
        ...keptField(b.kept),
        ...accountField(b.accountId),
        ...(session ? { session } : {}),
        // ADR-0123 Amendment A: the model it reported is kept with the same process, as the hub keeps it.
        ...(kept?.usageModel ? { usageModel: kept.usageModel } : {}),
        ...(b.launchSettings?.length ? { launchSettings: b.launchSettings.slice(0, 8).map((s: { id?: string | null; value?: string | null }) => ({ id: s.id ?? '', value: s.value ?? '' })) } : {}),
        ...(b.sharedItems?.length ? { sharedItems: sharedItemsOfStart(b.sharedItems) } : {}),
        // ADR-0155: the first run never changes for the agent; a start that does not say it keeps it only when it re-states the same process.
        // The hub states it to the owner's full window only, here and in that window's snapshot (`AgentSnapshot.first_run_id`, t-2980).
        ...((runHex(b.firstRunId) ?? kept?.firstRunId) ? { firstRunId: runHex(b.firstRunId) ?? kept?.firstRunId } : {}),
      });
      // Its reports its machine made before this start, as if they came now.
      applyEarly(v, pos, q(b.agentId), at);
      break;
    }
    case 'teamChanged': {
      const writer = e.teamChanged.localBoardNodeId ?? '';
      if (!(writer && handedOver(v, writer, e.teamChanged.projectId ?? ''))) applyTeamChanged(v.teams ??= new Map(), producer, e.teamChanged);
      break;
    }
    // ADR-0174: a machine refusing the hub's shared team, or no longer; only the hub writes it, to the owner's full window only.
    case 'teamStatementRefused':
      applyTeamStatementRefused(v.teamRefusals ??= new Map(), producer, e.teamStatementRefused, at);
      break;
    // ADR-0155 Amendment B: a give carried for a leader that the target machine refused until the owner allows typing there.
    case 'teamGiveRefused':
      applyTeamGiveRefused(v.giveRefusals ??= new Map(), producer, e.teamGiveRefused, at);
      break;
    // ADR-0169: a board's flow, from its writer: a machine for its own board (once handed over, the hub's board has its own), the hub
    // for the shared one. Only the owner's windows get it.
    case 'flowChanged': {
      if (!(producer !== 'hub' && handedOver(v, producer, e.flowChanged.projectId ?? ''))) applyFlowChanged(v.flows ??= new Map(), producer, e.flowChanged, at);
      break;
    }
    // ADR-0176: how much of its budget a board's flow used, from the same writer; kept only under the flow held in force there.
    case 'flowUseChanged': {
      if (v.flows && !(producer !== 'hub' && handedOver(v, producer, e.flowUseChanged.projectId ?? ''))) applyFlowUse(v.flows, producer, e.flowUseChanged);
      break;
    }
    // ADR-0147 Amendment A: kept only for a running agent of the machine that says it, as the hub keeps it; a start, an end and
    // the machine's own start clear it (the machine says the counts again after its start).
    // ADR-0197: what a running agent uses, from the machine that runs it; a reading with no process clears it.
    case 'agentResources': {
      const a = v.agents.get(q(e.agentResources.agentId));
      if (a && a.running && a.nodeId === producer) {
        a.resources = withHistory(resourcesOf(e.agentResources), a.resources);
        a.background = a.resources && heardBackground(a.background, Date.now(), a.resources.cpuPermille, v.nodes.get(producer)?.machine?.cpuCount ?? 0);
        a.life = a.resources ? heardCpu(a.life, Date.now(), a.resources.cpuPermille, v.nodes.get(producer)?.machine?.cpuCount ?? 0) : a.life && { ...a.life, cpuMs: undefined };
      }
      break;
    }
    // ADR-0197 (t-12005): a job of an agent the window knows on the machine that runs it, by the hub's rules.
    case 'jobChanged': {
      const job = jobOf(e.jobChanged);
      const a = job && v.agents.get(q(job.agentId));
      const n = v.nodes.get(producer);
      if (job && a && a.nodeId === producer && n && !n.forgotten) n.jobs = withJob(n.jobs, job);
      break;
    }
    case 'jobResources': {
      const n = v.nodes.get(producer);
      if (n) n.jobs = withFigures(n.jobs, e.jobResources);
      break;
    }
    case 'agentUnreadChanged': {
      const b = e.agentUnreadChanged;
      const a = v.agents.get(q(b.agentId));
      if (a && a.running && a.nodeId === producer) a.unread = unreadOf(b.count, b.oldestAtMs, Date.now(), b.keys, b.wakeReason, b.wakeOutcome, b.box, b.wakeTurn);
      break;
    }
    // ADR-0175 decision 6 (t-6332 slice C): as the hub keeps it, for a running agent of the machine that says it; anything but words
    // clears it. t-6402: for a stopped one after its own end (`agentExited`), only `resume`, which anything else clears.
    case 'agentReachChanged': {
      const b = e.agentReachChanged;
      const a = v.agents.get(q(b.agentId));
      if (a && a.nodeId === producer) {
        if (a.running) a.reach = reachOf(b.reach, b.reason);
        else a.reach = a.exitCode !== undefined && !a.interrupted ? stoppedReachOf(b.reach, b.reason) : undefined;
      }
      break;
    }
    case 'agentStateChanged': {
      const a = v.agents.get(q(e.agentStateChanged.agentId));
      if (a) {
        const state = e.agentStateChanged.state ?? 0;
        // The time the agent entered its state, as the hub's snapshot keeps it: a report that repeats the state, or only says
        // who reported it, keeps the time (a window that does not know it yet takes this one); the state its process had before its
        // machine said it again keeps the time it had.
        if (a.resumed && a.resumed.state === state) a.sinceMs = a.resumed.sinceMs;
        else if (state !== a.state || !a.sinceMs) a.sinceMs = at;
        a.resumed = undefined;
        if (a.running && state !== a.state) { a.life = signed(a.life, Date.now()); a.background = restedBackground(a.background, Date.now()); }
        a.state = state;
        a.reported = !!e.agentStateChanged.reported;
      }
      break;
    }
    case 'agentUsageReported': {
      const a = v.agents.get(q(e.agentUsageReported.agentId));
      if (a) {
        a.tokens += num(e.agentUsageReported.inputTokens) + num(e.agentUsageReported.outputTokens); addUsage(a, e.agentUsageReported);
        // Only a report that counted tokens names the model (a "<synthetic>" line of no tokens never does), as the hub does.
        const used = num(e.agentUsageReported.inputTokens) + num(e.agentUsageReported.outputTokens) > 0;
        if (a.running) a.life = signed(a.life, Date.now(), true);
        if (e.agentUsageReported.model && used) a.usageModel = e.agentUsageReported.model;
      }
      break;
    }
    case 'agentSessionOptions': {
      const b = e.agentSessionOptions;
      const a = v.agents.get(q(b.agentId));
      if (a) {
        const s = a.session ?? emptySession();
        a.session = { ...s, modes: optionsOf(b.modes, true), models: optionsOf(b.models, false), currentMode: b.currentMode ?? '', currentModel: b.currentModel ?? '' };
      }
      break;
    }
    case 'agentSessionConfig': {
      const a = v.agents.get(q(e.agentSessionConfig.agentId));
      if (a) a.session = { ...(a.session ?? emptySession()), config: configOf(e.agentSessionConfig.options) };
      break;
    }
    // ADR-0166: how a run of an agent's own updater on this machine ended. Bounded, newest last.
    case 'agentSelfUpdateFinished': {
      const b = e.agentSelfUpdateFinished;
      if (!b.updateId) break;
      const done: SelfUpdateFinished = {
        node: producer,
        updateId: visible(String(b.updateId)).slice(0, 64),
        kind: visible(String(b.kind ?? '')).slice(0, 64),
        check: !!b.check,
        from: visible(String(b.fromVersion ?? '')).slice(0, 64),
        to: visible(String(b.toVersion ?? '')).slice(0, 64),
        ...(b.checkedProgramSha256 && /^[0-9a-f]{64}$/.test(b.checkedProgramSha256) ? { programHash: b.checkedProgramSha256 } : {}),
        ...(b.latestVersion && b.latestVersion.length <= 32 ? { latest: b.latestVersion } : {}),
        code: visible(String(b.errorCode ?? '')).slice(0, 64),
        detail: visible(String(b.detail ?? '')).slice(0, 64),
        exitCode: Number(b.exitCode ?? 0) | 0,
      };
      v.selfUpdatesFinished = [...(v.selfUpdatesFinished ?? []).filter((x) => !(x.node === producer && x.updateId === done.updateId)), done].slice(-MAX_INSTALLS_FINISHED);
      break;
    }
    // ADR-0142: how an install a person started on this machine ended. Bounded, newest last.
    case 'agentInstallFinished': {
      const b = e.agentInstallFinished;
      if (!b.installId) break;
      const done: InstallFinished = {
        node: producer,
        installId: visible(String(b.installId)).slice(0, 64),
        name: visible(String(b.name ?? '')).slice(0, 64),
        version: visible(String(b.version ?? '')).slice(0, 64),
        previous: visible(String(b.previousVersion ?? '')).slice(0, 64),
        code: visible(String(b.errorCode ?? '')).slice(0, 64),
        detail: visible(String(b.detail ?? '')).slice(0, 64),
      };
      v.installsFinished = [...(v.installsFinished ?? []).filter((x) => !(x.node === producer && x.installId === done.installId)), done].slice(-MAX_INSTALLS_FINISHED);
      break;
    }
    // ADR-0088: a machine speaks for itself only.
    case 'previewChanged': {
      v.forwards = applyForward(v.forwards ?? [], producer, e.previewChanged.forward);
      const f = e.previewChanged.forward;
      if (f?.forwardId && f.state !== 1) (v.forwardsEnded ??= new Set()).add(`${producer}/${f.forwardId}`);
      break;
    }
    case 'previewSuggested': {
      const b = e.previewSuggested;
      const port = num(b.port);
      if (port < 1 || port > 65535) break;
      const agentId = b.agentId ? q(b.agentId) : '';
      const old = (v.previewSuggestions ?? []).find((x) => x.node === producer && x.port === port);
      const list = (v.previewSuggestions ?? []).filter((x) => x !== old);
      // One card per machine and port. The node's own notice (ADR-0088 Amendment B) has no note: it keeps the words the same agent
      // gave for that port, whichever came first.
      const said = visible(String(b.note ?? '')).slice(0, 200);
      const note = said || (old && old.agentId === agentId ? old.note : '');
      list.push({ node: producer, agentId, port, note, atMs: num(ev.atMs) || Date.now() });
      v.previewSuggestions = list.slice(-MAX_SUGGESTIONS);
      break;
    }
    // ADR-0088 Amendment B (`preview.suggest_gone.v1`): the machine says the port it suggested stopped listening. The card is that
    // machine's and that port's (the producer decides, never the event's own words); one no card matches changes nothing.
    case 'previewSuggestionGone': {
      const port = num(e.previewSuggestionGone.port);
      const list = v.previewSuggestions ?? [];
      if (list.some((x) => x.node === producer && x.port === port)) {
        v.previewSuggestions = list.filter((x) => !(x.node === producer && x.port === port));
      }
      break;
    }
    case 'openUrlOffered':
      v.openUrlOffers = applyOffer(v.openUrlOffers ?? [], producer, e.openUrlOffered, num(ev.atMs) || Date.now());
      break;
    case 'browserSeen':
      v.browsers = applyBrowserSeen(v.browsers ?? [], producer, e.browserSeen, num(ev.atMs) || Date.now());
      break;
    case 'browserGone':
      v.browsers = applyBrowserGone(v.browsers ?? [], producer, e.browserGone);
      break;
    // ADR-0091: a machine speaks for itself only; the newest observation of a window wins; the table is bounded (the oldest goes).
    case 'agentQuotaObserved': {
      const b = e.agentQuotaObserved;
      if ((b.nodeId ?? '') !== producer || !b.tool || !b.window) break;
      const key = `${b.tool}\u0000${b.window}`;
      const table = ((v.quota ??= new Map()).get(producer) ?? new Map<string, QuotaV>());
      v.quota.set(producer, table);
      // Never newer than this window's own clock (plus skew): a machine whose clock runs ahead cannot win a window for good. The
      // comparison with the stored reading is made on the cut time.
      const observedAtMs = Math.min(num(b.observedAtMs), Date.now() + QUOTA_SKEW_MS);
      const old = table.get(key);
      if (old && old.observedAtMs > observedAtMs) break;
      table.set(key, { nodeId: producer, tool: b.tool, window: b.window, usedPercent: Math.min(100, num(b.usedPercent)), resetsAtMs: num(b.resetsAtMs), observedAtMs });
      if (table.size > MAX_QUOTA) {
        let oldest: string | undefined;
        for (const [k, x] of table) if (oldest === undefined || x.observedAtMs < (table.get(oldest)?.observedAtMs ?? 0)) oldest = k;
        if (oldest !== undefined) table.delete(oldest);
      }
      break;
    }
    case 'agentCommands': {
      const a = v.agents.get(q(e.agentCommands.agentId));
      if (a) a.session = { ...(a.session ?? emptySession()), commands: commandsOf(e.agentCommands.commands) };
      break;
    }
    // ADR-0053: the hub stopped listing a closed agent (its id is already the hub-wide key).
    case 'agentForgotten': {
      const id = e.agentForgotten.agentId ?? '';
      dropJobs(v, id);
      v.agents.delete(id);
      v.early?.delete(id);
      v.agentWorkspaces.delete(id);
      v.withTerminal.delete(id);
      (v.forgottenAgents ??= new Set()).add(id);
      break;
    }
    // ADR-0060: kept with the closed agents, offering Resume (its own session) or Start again; one never seen is listed from the event.
    case 'agentInterrupted': {
      const b = e.agentInterrupted;
      const key = q(b.agentId);
      if (!v.agents.has(key) && v.forgottenAgents?.has(key)) break; // the hub keeps it forgotten (ADR-0053)
      const previous = v.agents.get(key);
      // A refused automatic resume is a second report about the same stop. It cannot stop a later run.
      if (previous && b.notBroughtBack === 'refused') {
        if (previous.interrupted && previous.interrupted.atMs === num(b.interruptedAtMs)) {
          previous.interrupted = { ...previous.interrupted, reasonKey: interruptionReason(b) };
          previous.kept = keptField(b.kept).kept;
        }
        break;
      }
      const a: AgentV = previous ?? {
        nodeId: producer, worktreeId: q(''), kind: b.kind ?? '', state: 4, reported: false, running: false, sinceMs: 0, tokens: 0,
        parentId: b.parentAgentId ? q(b.parentAgentId) : remoteParent(b.parentNodeId, b.parentNodeAgentId),
      };
      dropBrowsers(v, key);
      a.running = false;
      a.runId = undefined;
      a.state = 4 /* done */;
      a.alwaysAllowed = undefined; // ADR-0101: the hub clears it too
      a.runsInside = undefined; // ADR-0094: the same
      a.unread = undefined; // ADR-0147 Amendment A: the hub clears it too
      a.reach = undefined; // ADR-0175 decision 6: so does this
      a.resources = undefined;
      a.sinceMs = num(b.interruptedAtMs) || at;
      a.resumed = undefined;
      a.interrupted = { resumable: !!b.resumable, atMs: num(b.interruptedAtMs), folder: b.folder ?? '', stillRunning: !!b.stillRunning, reasonKey: interruptionReason(b) };
      a.kept = keptField(b.kept).kept;
      a.restartable = undefined;
      if (a.session) a.session = { ...a.session, config: undefined, commands: undefined }; // F1421: ended, as the hub drops them
      v.agents.set(key, a);
      dropSkipCards(v, key);
      break;
    }
    case 'agentExited': {
      dropSkipCards(v, q(e.agentExited.agentId));
      dropBrowsers(v, q(e.agentExited.agentId));
      const a = v.agents.get(q(e.agentExited.agentId));
      if (a) {
        // Office state time: an end said twice (an agent already done) keeps the first end's time, as the hub's projection does.
        if (a.state !== 4 || !a.sinceMs) a.sinceMs = at;
        a.resumed = undefined;
        a.running = false; a.runId = undefined; a.state = 4 /* done */; a.exitCode = e.agentExited.exitCode ?? 0;
        a.paused = e.agentExited.paused ? { pauseId: e.agentExited.pauseId ?? '', atMs: at, code: '' } : undefined; // ADR-0210
        a.restartable = e.agentExited.restartable ? { resumable: !!e.agentExited.resumable } : undefined; // ADR-0060 Amendment C
        // ADR-0101: an always answer lives in the agent's process.
        a.alwaysAllowed = undefined;
        a.runsInside = undefined; // ADR-0094: and so does the program run inside it
        a.unread = undefined; // ADR-0147 Amendment A: an ended agent is told nothing more
        a.resources = undefined; // ADR-0197: nothing of it runs any more
        a.reach = undefined; // ADR-0175 decision 6: nor reached
        // ADR-0090: an ended agent can be asked nothing; its settings and commands are gone (the hub drops them too).
        if (a.session) a.session = { ...a.session, config: undefined, commands: undefined };
      }
      break;
    }
    // ADR-0210: a pause of the machine's agents, whole each time.
    case 'agentsPauseChanged': {
      const n = v.nodes.get(producer);
      if (!n) break;
      const said = pauseOf(e.agentsPauseChanged, q);
      n.pauses = withPause(n.pauses, said);
      if (said.end) n.pauseEnded = { id: said.pause.id, end: said.end };
      for (const r of said.pause.rows) {
        const a = v.agents.get(r.agentId);
        if (a?.paused && r.state === 'paused') a.paused = { ...a.paused, code: r.code };
      }
      break;
    }
    // ADR-0101: an agent that runs holds one more "always" answer (one it holds already, said again after a restart, changes nothing).
    case 'agentAlwaysAllowed': {
      const b = e.agentAlwaysAllowed;
      const a = v.agents.get(q(b.agentId));
      if (!a?.running) break;
      const held = a.alwaysAllowed ?? [];
      const id = b.approvalId ?? '';
      if (id && held.some((h) => h.id === id)) break;
      a.alwaysAllowed = [...held, { id, action: b.action ?? '' }].slice(-ALWAYS_LIST_MAX);
      break;
    }
    // ADR-0094: what a person runs by hand in a running Shell, as its machine found it (empty: it ended). Anything but a plain kind id is
    // left out, as the hub leaves it.
    case 'agentRunsInside': {
      const b = e.agentRunsInside;
      const a = v.agents.get(q(b.agentId));
      if (!a?.running) break;
      const kind = b.kind ?? '';
      if (!kind) a.runsInside = undefined;
      else if (insideKind(kind)) a.runsInside = kind;
      break;
    }
    case 'terminalOpened':
      if (e.terminalOpened.agentId) v.withTerminal.add(q(e.terminalOpened.agentId));
      break;
    case 'approvalRequested': {
      const b = e.approvalRequested;
      if (v.resolved?.get(producer)?.has(b.approvalId ?? '')) break;
      v.approvals.set(q(b.approvalId), { agentId: q(b.agentId), action: b.action ?? '', detail: b.detail ?? '', expiresAtMs: num(b.expiresAtMs), ...alwaysFields(b), ...(b.signedDetail ? { signedDetail: true } : {}), ...(at ? { requestedAtMs: at } : {}) });
      break;
    }
    case 'approvalResolved': {
      const id = e.approvalResolved.approvalId ?? '';
      v.approvals.delete(q(id));
      v.resolved ??= new Map();
      const ids = v.resolved.get(producer) ?? new Map<string, Resolved>();
      // A decision said again (an announcement restates recent ones) keeps its place.
      if (!ids.has(id)) {
        ids.set(id, e.approvalResolved.approved ? 'allowed' : e.approvalResolved.signerDeviceId ? 'denied' : 'ended');
        if (ids.size > RESOLVED_KEPT) ids.delete(ids.keys().next().value as string);
      }
      v.resolved.set(producer, ids);
      break;
    }
    case 'messagePosted':
      postMessage(v, producer, at, e.messagePosted);
      break;
    case 'broadcastPosted':
      everyoneMessage(v, producer, at, e.broadcastPosted);
      break;
    case 'personMessagePosted':
      personMessage(v, producer, at, e.personMessagePosted);
      break;
    // The hub writes board events with ids that are already `<node>/<agent>`.
    case 'taskHandoffDeliveryChanged':
      if (producer === 'hub') recordHandoff(v, e.taskHandoffDeliveryChanged);
      break;
    case 'taskReviewEnabled':
      if (producer === 'hub' && e.taskReviewEnabled.projectId) v.reviewProjects.add(e.taskReviewEnabled.projectId);
      break;
    // ADR-0125 Amendment C: the owner turned the shared board's Review off.
    case 'taskReviewDisabled':
      if (producer === 'hub' && e.taskReviewDisabled.projectId) v.reviewProjects.delete(e.taskReviewDisabled.projectId);
      break;
    case 'localTaskBoardChanged':
      if (ev.localTaskBoardChanged) recordLocalBoard(v, producer, ev.localTaskBoardChanged, num(ev.atMs));
      break;
    case 'taskReviewChanged': {
      const b = e.taskReviewChanged;
      if (producer === 'hub' && b.review) recordReview(v, `${b.projectId ?? ''}/${b.taskId ?? ''}`, b.review);
      break;
    }
    case 'taskHistoryRecorded': {
      if (producer !== 'hub') break;
      const b = e.taskHistoryRecorded;
      const key = `${b.projectId ?? ''}/${b.taskId ?? ''}`;
      const task = v.tasks.get(key);
      if (!task) break;
      // ADR-0156 slice 3 (t-3704): the hub's TRANSFERRED line, right after the move, is the card's last hand-on, as the hub's own view
      // keeps it: only onto the agent that holds the card now. The owner's own line has no text; a leader's (t-3205 S11b) names the
      // leader in it (`leader:machine/agent`, read strictly) and the owner it acted for as its person. Its claim revision comes with the
      // next snapshot; the card's Moved line does not need it.
      const entry = b.entry;
      const moved = entry?.kind === agora.v1.TaskHistoryKind.TASK_HISTORY_KIND_TRANSFERRED && !task.done && !!task.ownerId
        && entry.assigneeAgentId === task.ownerId && !!entry.actorAgentId && entry.actorAgentId !== entry.assigneeAgentId;
      const leader = moved && entry.actorUserId ? leaderOfLine(entry.text) : undefined;
      v.tasks.set(key, { ...task, shared: true, historyPos: pos,
        ...(moved ? { lastTransfer: { by: leader ? `leader:${leader}` : 'owner', ...(leader ? { forOwner: entry.actorUserId ?? '' } : {}),
          fromAgentId: entry.actorAgentId, toAgentId: entry.assigneeAgentId, atMs: entry.atMs } } : {}) });
      break;
    }
    case 'taskFieldsChanged': {
      const b = e.taskFieldsChanged;
      if (producer !== 'hub') break;
      const key = `${b.projectId ?? ''}/${b.taskId ?? ''}`;
      if (b.fields?.archived) {
        v.tasks.delete(key);
        v.reviews.delete(key);
      } else {
        const task = v.tasks.get(key);
        if (task && b.fields) v.tasks.set(key, { ...task, shared: true, fields: b.fields });
      }
      break;
    }
    case 'taskAnchorChanged': {
      const b = e.taskAnchorChanged;
      const key = `${b.projectId ?? ''}/${b.taskId ?? ''}`;
      const task = v.tasks.get(key);
      if (producer !== 'hub' || !task) break;
      const { anchor: _prior, ...rest } = task;
      v.tasks.set(key, b.anchor ? { ...rest, anchor: b.anchor } : rest);
      break;
    }
    case 'taskParentLinked': {
      const b = e.taskParentLinked;
      if (producer !== 'hub' || !b.projectId || !b.taskId || !b.parentTaskId || b.taskId === b.parentTaskId) break;
      const key = `${b.projectId}/${b.taskId}`;
      const task = v.tasks.get(key);
      if (task) v.tasks.set(key, { ...task, parentTaskId: b.parentTaskId });
      break;
    }
    case 'taskPickupEligible': {
      // ADR-0131: the hub's word only.
      const b = e.taskPickupEligible;
      const key = `${b.projectId ?? ''}/${b.taskId ?? ''}`;
      const task = v.tasks.get(key);
      if (producer !== 'hub' || !task) break;
      const { pickupEligible: _was, ...rest } = task;
      v.tasks.set(key, b.eligible ? { ...rest, pickupEligible: true } : rest);
      break;
    }
    case 'taskPickedUp': {
      const b = e.taskPickedUp;
      const key = `${b.projectId ?? ''}/${b.taskId ?? ''}`;
      const task = v.tasks.get(key);
      if (producer !== 'hub' || !task || !b.agentId) break;
      v.tasks.set(key, { ...task, pickedUp: { agentId: b.agentId, atMs: num(b.atMs) } });
      break;
    }
    case 'taskChanged': {
      const b = e.taskChanged;
      const key = `${b.projectId ?? ''}/${b.taskId ?? ''}`;
      const parentTaskId = v.tasks.get(key)?.parentTaskId;
      if (producer !== 'hub' && (parentTaskId || v.reviews.has(key) || v.tasks.get(key)?.anchor || v.tasks.get(key)?.fields || v.tasks.get(key)?.shared)) break;
      const before = v.tasks.get(key);
      const ownerId = b.claimedByAgentId ? qb(b.claimedByAgentId) : '';
      // ADR-0169 Amendment A: the hub states a shared card's run with each change of it (absent: in none), and states it again, the card
      // otherwise as it stands, when only its run moved. That restatement moves the run only: the card's checkpoint and anchor stay.
      const flowRun = producer === 'hub' ? flowRunOf(b.flowRun) : before?.flowRun;
      if (producer === 'hub' && before && restatesCard(b, before) && !sameFlowRun(before.flowRun, flowRun)) {
        const { flowRun: _old, flowAtMs: _oldTime, ...rest } = before;
        v.tasks.set(key, { ...rest, ...(flowRun ? { flowRun, flowAtMs: num(ev.atMs) } : {}) });
        break;
      }
      const assigned = producer === 'hub' && !!ownerId && !b.done && before?.ownerId !== ownerId;
      // ADR-0049 Amendment B addendum: held by an agent out of this person's sight. The card stays held, and what was known of the
      // earlier owner's context (its anchor) goes.
      const hidden = producer === 'hub' && !!b.ownerRedacted && !ownerId;
      v.tasks.set(key, { ...(producer === 'hub' && b.reviews ? { reviews: b.reviews } : {}), projectId: b.projectId ?? '', title: b.title ?? '', ownerId, done: !!b.done, ...(hidden ? { ownerHidden: true } : {}), ...(producer === 'hub' ? { shared: true, historyPos: before?.historyPos } : {}), ...(parentTaskId ? { parentTaskId } : {}),
        ...(before?.fields ? { fields: before.fields } : {}), ...(!assigned && !hidden && before?.anchor ? { anchor: before.anchor } : {}), ...(before?.pickupEligible ? { pickupEligible: true } : {}), ...(before?.pickedUp ? { pickedUp: before.pickedUp } : {}),
        // ADR-0156 slice 3: a write of the task moves its claim revision, so its checkpoint goes (the hub's projection drops it too);
        // its last transfer stays.
        ...(before?.lastTransfer ? { lastTransfer: before.lastTransfer } : {}),
        // ADR-0169 Amendment A: the hub's change says where the card stands in its flow; a machine's never moves a shared card's run.
        ...(flowRun ? { flowRun, flowAtMs: producer === 'hub' && !sameFlowRun(before?.flowRun, flowRun) ? num(ev.atMs) : before?.flowAtMs } : {}) });
      break;
    }
    case 'taskCheckpointChanged': {
      // ADR-0156 slice 3 (t-3205 S8): the hub's record of the holder's checkpoint on the shared board, for a task this window shows.
      const b = e.taskCheckpointChanged;
      const key = `${b.projectId ?? ''}/${b.taskId ?? ''}`;
      const task = v.tasks.get(key);
      if (producer !== 'hub' || !task) break;
      const { checkpoint: _dropped, ...rest } = task;
      v.tasks.set(key, b.checkpoint && task.ownerId && !task.done ? { ...rest, checkpoint: b.checkpoint } : rest);
      break;
    }
    case 'leaseGranted': {
      const b = e.leaseGranted;
      v.leases.set(leaseKey(qb(b.agentId), b.path ?? ''), { agentId: qb(b.agentId), path: b.path ?? '', expiresAtMs: num(b.expiresAtMs) });
      break;
    }
    case 'leaseReleased':
      v.leases.delete(leaseKey(qb(e.leaseReleased.agentId), e.leaseReleased.path ?? ''));
      break;
    default:
      break; // terminals, usage and files do not change what the fleet screen shows
  }
}

// An agent's colour is a variable per name (design/tokens.css `--agent-*`), so each theme draws it in a shade that shows on it.
const ACCENT_NAMES = AGENT_COLOUR_NAMES;
const ACCENTS = ACCENT_NAMES.map((n) => `var(--agent-${n})`);

function hash(s: string): number {
  let h = 0;
  for (let i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) >>> 0;
  return h;
}

const chatResumeOf = (runs: 'terminal' | 'chat' | 'adapter' | undefined): { chatResume?: boolean } => (runs ? { chatResume: runs !== 'terminal' } : {});

/** What tells an agent apart from another of the same name: its local id's number ("white/agent-2" → "2"), else its local id. */
export function twinNumber(id: string): string {
  const local = visible(id.slice(id.indexOf('/') + 1));
  return local.startsWith('agent-') && local.length > 6 ? local.slice(6) : local;
}

function lastSegment(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? '';
}

// The project's folder name; a branch the machine made for the agent (`agent/...`) is internal, so it is not shown.
function workspaceName(v: View, wt: WorktreeV): string {
  const folder = lastSegment(v.checkouts.get(wt.checkoutId)?.path ?? '');
  const branch = wt.branch.startsWith('agent/') ? '' : wt.branch;
  if (folder) return branch ? `${folder} (${branch})` : folder;
  return branch || lastSegment(wt.path);
}

// What Home renders. A waiting approval makes its agent "needs you" even if the agent has not said so.
/** ADR-0094: a kind id the window keeps from `AgentRunsInside` (the hub's rule): 1 to 64 of a-z, 0-9, `-`, `_`, `.`. */
export const insideKind = (kind: string): boolean => /^[a-z0-9._-]{1,64}$/.test(kind);

/** ADR-0094: the name a kind is shown by when nothing better is known: its id's words, each with a capital ("claude-code" → "Claude Code"). */
export const kindWords = (kind: string): string => kind.split(/[-_.]+/).filter(Boolean).map((w) => w.charAt(0).toUpperCase() + w.slice(1)).join(' ');

/** `kindName`: the display name a machine reported for one of its kinds (Settings → Agents keeps the last list), when this window has it. */
/** ADR-0123: an agent's provider: its kind's, as its machine's manifest names it, else the first part of a `provider/model` model id
 *  (a kind that uses many providers, such as opencode); empty when neither says. */
const PROVIDER_WORD = /^[a-z0-9-]{1,32}$/;
// ADR-0190 Amendment A: the provider an agent says it runs now (a host's `provider` option, category `model_config`), else the one it was
// started with (its `provider` launch setting): the first that is a plain provider word, '' when neither is.
export function chosenProvider(a: Pick<AgentV, 'session' | 'launchSettings'>): string {
  const reported = a.session?.config?.find((o) => o.id === 'provider' && o.category === 'model_config')?.current;
  return [reported, a.launchSettings?.find((s) => s.id === 'provider')?.value].find((p) => p && PROVIDER_WORD.test(p)) ?? '';
}
export function providerOf(kindProvider: string | undefined, model: string, chosen = ''): string {
  if (chosen && PROVIDER_WORD.test(chosen)) return chosen;
  if (kindProvider && PROVIDER_WORD.test(kindProvider)) return kindProvider;
  const at = model.indexOf('/');
  const first = at > 0 ? model.slice(0, at).toLowerCase() : '';
  return PROVIDER_WORD.test(first) ? first : '';
}

// `ended`: ended, and its terminal was not seen on this page: nothing to attach to, only its history to read (not for a chat).
const surfaceFields = (surface: Surface, ended: boolean) => ({ terminal: surface !== 'chat', ...(surface === 'unknown' ? { surfaceUnknown: true as const } : {}),
  ...(ended && surface !== 'chat' ? { terminalEnded: true as const } : {}) });

/** t-19505: what the passing time decided about agents busy in the background: whether a word changed, and when to look again. */
export function settleBackground(v: View, now: number): { changed: boolean; nextAt?: number } {
  let changed = false, nextAt: number | undefined;
  for (const a of v.agents.values()) {
    if (!a.background || !a.running || uiState(a.state) !== 'idle') continue;
    const b = settledBackground(a.background, now);
    if (b !== a.background) { a.background = b; changed = true; }
    const at = nextBackground(b);
    if (at !== undefined && (nextAt === undefined || at < nextAt)) nextAt = at;
  }
  return { changed, nextAt };
}

// `kindRuns`: how a kind runs on a machine (`runsAs` of its reported level), when the window knows it.
export function tiles(v: View, kindName?: (node: string, kind: string) => string | undefined, kindProvider?: (node: string, kind: string) => string | undefined, kindRuns?: (node: string, kind: string) => 'terminal' | 'chat' | 'adapter' | undefined): AgentTileModel[] {
  const waiting = new Set([...v.approvals.values()].map((a) => a.agentId));
  const sharingCounts = new Map<string, number>();
  for (const [id, agent] of v.agents) { const workspace = v.agentWorkspaces.get(id); if (agent.running && workspace) sharingCounts.set(workspace, (sharingCounts.get(workspace) ?? 0) + 1); }
  // A project's name as people know it: the folder of a checkout or an opened workspace, never a worktree the node made for one agent
  // (its folder is named after that agent). An agent in such a worktree shows its project's name, so it reads as the same project.
  // The same machine's name for it first (a project may sit in differently named folders on two machines).
  const projectNames = new Map<string, string>();
  const nameProject = (nodeId: string, projectId: string, path: string) => {
    if (!projectId || !path) return;
    for (const key of [`${nodeId}\0${projectId}`, projectId]) if (!projectNames.has(key)) projectNames.set(key, lastSegment(path));
  };
  for (const w of v.workspaces.values()) if (!w.managed) nameProject(w.nodeId, w.projectId, w.gitRoot || w.path);
  for (const c of v.checkouts.values()) nameProject(c.nodeId, c.projectId, c.path);
  // The name made from an agent's kind and colour; two agents that would read the same get their number after it ("shell · rose 2"),
  // as the terminal client names them (`agora-tui` `board::agent_name`), so both clients tell them apart the same way.
  const baseName = (id: string, a: AgentV) => `${visible((a.running ? a.runsInside : undefined) ?? a.kind)} · ${ACCENT_NAMES[hash(id) % ACCENTS.length]}`;
  const baseCount = new Map<string, number>();
  for (const [id, a] of v.agents) { const b = baseName(id, a); baseCount.set(b, (baseCount.get(b) ?? 0) + 1); }
  const list = [...v.agents.entries()].map(([id, a]) => {
    const i = hash(id) % ACCENTS.length;
    const node = v.nodes.get(a.nodeId);
    const wt = v.worktrees.get(a.worktreeId);
    const workspaceId = v.agentWorkspaces.get(id);
    const selected = workspaceId ? v.workspaces.get(workspaceId) : undefined;
    const sharing = !!workspaceId && (sharingCounts.get(workspaceId) ?? 0) > 1;
    const workspace = selected ? selected.path : wt ? workspaceName(v, wt) : a.interrupted?.folder ?? '';
    const project = selected
      ? (selected.managed ? projectNames.get(`${selected.nodeId}\0${selected.projectId}`) ?? projectNames.get(selected.projectId) : undefined)
        ?? lastSegment(selected.gitRoot || selected.path)
      : wt ? lastSegment(v.checkouts.get(wt.checkoutId)?.path ?? '') : '';
    // A new folder can be bound before AgentStarted drops the previous worktree.
    const branch = selected?.branch || (wt && (!selected || selected.path === wt.path) ? wt.branch : '');
    // A closed agent is finished, whatever state it had when its machine lost it (a blocked one that ended is not waiting for anyone).
    const known = uiState(a.state);
    // F518971: a plain shell has no state for its machine to know. A new one is shown as idle (the hub starts every run there), so one its
    // machine spoke of again after a restart is too (the terminal client's `state_of` as well).
    const state = !a.running ? 'finished' : waiting.has(id) ? 'needs-you' : known === 'unknown' && a.kind === 'shell' && !a.runsInside ? 'idle' : known;
    const activity = shownActivity(v.activity, id, a.running, state);
    // ADR-0094: while a person runs an agent by hand in this Shell, the Shell is shown as that agent (its name and avatar), in its colour.
    const inside = a.running ? a.runsInside : undefined;
    const shownKind = inside ?? a.kind;
    const me = modelAndEffort(a);
    // The name the person gave this agent in this window (net/agentNames.ts), else the one made from its kind and colour.
    const base = baseName(id, a);
    const autoName = (baseCount.get(base) ?? 0) > 1 ? `${base} ${twinNumber(id)}` : base;
    const own = agentNameOf(id);
    return {
      id,
      name: own ?? autoName,
      ...(own ? { autoName } : {}),
      ...(shownKind ? { kind: shownKind } : {}),
      ...(inside && a.kind ? { hostKind: a.kind } : {}),
      accent: ACCENTS[i] as string,
      machine: visible(node?.displayName || node?.hostname || a.nodeId),
      machineId: a.nodeId,
      workspace: visible(workspace),
      shared: sharing, git: selected ? !!selected.gitRoot : true, projectId: selected?.projectId ?? (wt ? v.checkouts.get(wt.checkoutId)?.projectId : undefined),
      state,
      ...(a.running && node && !node.online ? { away: true } : {}),
      preview: '',
      ...(activity && saysWhat(activity) ? { activity } : {}),
      ...(activity?.plan ? { plan: activity.plan } : {}),
      since: a.sinceMs || undefined,
      tokens: a.tokens,
      reportedBy: a.reported ? 'agent' : 'screen',
      ...((selected?.path || wt?.path) ? { worktree: { path: selected?.path || wt?.path || '', branch } } : {}),
      workspaceRef: selected && workspaceId ? { node: a.nodeId, id: workspaceId.slice(workspaceId.indexOf('/') + 1), directory: true } : wt ? { node: a.nodeId, id: a.worktreeId.slice(a.worktreeId.indexOf('/') + 1) } : undefined,
      project: project ? visible(project) : undefined,
      // t-13780 (F519130): an ended agent whose terminal is no longer in the snapshot is decided by what else is known; `unknown` is
      // drawn as an ended terminal (its history), never as an empty chat.
      ...surfaceFields(agentSurface({ terminalSeen: v.withTerminal.has(id), running: a.running,
        chatSession: !!(a.session?.modes.length || a.session?.models.length), kindRuns: kindRuns?.(a.nodeId, a.kind), kind: a.kind }),
        !a.running && !v.withTerminal.has(id)),
      ...(node?.online && node.capabilities?.includes('chat.history.earlier.v1') ? { chatEarlierHistory: true } : {}),
      ...(node?.capabilities?.includes(CHAT_IMAGE_READ_CAPABILITY) ? { chatPictures: true } : {}),
      branch: branch ? visible(branch) : undefined,
      filesChanged: selected?.filesChanged ?? wt?.filesChanged ?? 0,
      changesMark: selected ? selected.changesMark : wt?.changesMark,
      ...(selected?.held ? { heldTooLong: { ...selected.held } } : {}),
      closed: !a.running,
      ...(a.running && a.runId ? { runId: a.runId } : {}),
      ...(a.firstRunId ? { firstRunId: a.firstRunId } : {}),
      exitCode: a.exitCode,
      startedMs: a.startedMs,
      endedMs: a.running ? undefined : a.sinceMs || undefined,
      session: a.session,
      ...(a.resources ? { resources: a.resources } : {}),
      ...(a.running && a.life ? { life: a.life } : {}),
      ...(a.running && state === 'idle' && shownKind !== 'shell' && node?.online && a.background?.on ? { background: true as const } : {}),
      ...(a.running && agentJobs(v, id, a.nodeId) ? { jobs: agentJobs(v, id, a.nodeId) } : {}),
      parentId: a.parentId,
      ...(a.restartable && !a.running && !a.interrupted ? { restartable: a.restartable } : {}),
      ...(a.paused && !a.running ? { paused: true } : {}),
      interrupted: a.interrupted ? { resumable: a.interrupted.resumable, stillRunning: !!a.interrupted.stillRunning, reasonKey: a.interrupted.reasonKey, ...(a.interrupted.stillRunning && a.kept ? { kept: true } : {}), ...chatResumeOf(kindRuns?.(a.nodeId, a.kind)) } : undefined,
      skipsPermissions: !!a.skipsPermissions,
      resumePermissionReason: a.resumePermissionReason,
      ...(a.running && a.kept !== undefined ? { kept: a.kept } : {}),
      ...(a.confinement ? { confinement: a.confinement } : {}),
      ...(a.confinement && a.confinement !== 'off' && node?.leavesOpen ? { leavesOpen: node.leavesOpen } : {}),
      ...(a.confinementOnRestart ? { confinementOnRestart: a.confinementOnRestart } : {}),
      ...(a.account ? { account: a.account } : {}),
      ...(a.launchSettings?.length ? { launchSettings: a.launchSettings.map((s): [string, string] => [s.id, s.value]) } : {}),
      ...me,
      provider: providerOf(shownKind ? kindProvider?.(a.nodeId, shownKind) : undefined, me.model, chosenProvider(a)),
      ...(a.running && a.alwaysAllowed?.length ? { alwaysAllowed: a.alwaysAllowed.map((h) => h.action) } : {}),
      ...(a.sharedItems?.some((i) => !i.notGiven) ? { sharedItems: a.sharedItems.filter((i) => !i.notGiven).map((i) => i.name) } : {}),
      ...(a.sharedItems?.some((i) => i.notGiven) ? { notGivenItems: a.sharedItems.flatMap((i) => (i.notGiven ? [{ name: i.name, code: i.notGiven }] : [])) } : {}),
      ...(a.running && a.runsInside ? { runsInside: { kind: a.runsInside, name: kindName?.(a.nodeId, a.runsInside) || kindWords(a.runsInside) } } : {}),
      ...(a.running && a.unread ? { unreadMessages: a.unread.count, unreadSinceMs: a.unread.sinceMs, unreadWakeReason: a.unread.reason, unreadWakeOutcome: a.unread.outcome, ...(a.unread.keys ? { unreadKeys: a.unread.keys } : {}) } : {}),
      ...(a.reach && (a.running || a.reach.reach === 'resume') ? { meshReach: a.reach } : {}),
    } as AgentTileModel;
  });
  const names = new Map(list.map((t) => [t.id, t.name]));
  for (const t of list) if (t.parentId) t.parentName = names.get(t.parentId) ?? t.parentId.slice(t.parentId.indexOf('/') + 1);
  // ADR-0197 section 3 (t-12691): how many of an agent's own helpers run now, those on other machines included.
  const helpers = new Map<string, number>();
  for (const t of list) if (t.parentId && !t.closed) helpers.set(t.parentId, (helpers.get(t.parentId) ?? 0) + 1);
  for (const t of list) if (!t.closed && helpers.has(t.id)) t.helpers = helpers.get(t.id);
  return list;
}

export function machinesOnline(v: View): number {
  return [...v.nodes.values()].filter((n) => n.online).length;
}

export interface ApprovalModel {
  id: string; // hub-wide key `<node>/<local id>`
  node: string;
  localId: string;
  agentId: string;
  agentName: string; // the agent's display name; empty when this window does not know the agent (never an id)
  machineName?: string; // the machine's display name; empty or missing when unknown (never a node id)
  action: string;
  detail: string;
  expiresAtMs: number;
  start?: StartRequest; // ADR-0057: what an `agent.start` request asks for
  skip?: SkipRequest; // ADR-0090 Amendment A: what an `agent.skip_permissions` request says, read strictly
  skipUnknown?: boolean; // the action is that kind but the card is not the shape this window expects: nothing is signed
  always?: AlwaysOffer; // ADR-0101: the request offers an answer the agent remembers (and maybe only that)
  signedDetail?: boolean; // ADR-0028 Amendment A: a single decision is signed over `agora-approval-v2` (the action and the detail as shown)
  requestedAtMs?: number; // when the agent asked (the request event's time, the machine's clock, never after this window's now on a snapshot); none when unknown
}

// An agent's request to start another (ADR-0057), read from the approval's detail. Every field is the asking agent's text: shown, never
// interpreted. The detail itself is what the decision is signed over, so it is kept as it came.
export interface StartRequest { agent: string; agentKind: string; node: string; kind: string; folder: string; prompt: string; inside: boolean; worktree: boolean; depth: number; grantAllowed: boolean; settings: StartSetting[]; options: StartOption[]; remote?: RemoteStart }
// ADR-0119: a start another machine asked this one for (`agent.start.remote`): the asking machine (the hub's word) and its agent and that
// agent's kind (the asking machine's word).
export interface RemoteStart { originNode: string; originAgent: string; originAgentKind: string }
// ADR-0066: a launch setting the request asks for (`label` is the machine's Fluent id for it, `value` the agent's text: shown, never interpreted).
export interface StartSetting { id: string; label: string; value: string }

/** ADR-0066: the `settings` of a start request's detail, read the way the node reads them (a list of `{id, label, value}`; anything that is
 * not a string is an empty string, so a request is signed over exactly what it shows). */
export function startSettings(raw: unknown): StartSetting[] {
  if (!Array.isArray(raw)) return [];
  return raw.map((x) => {
    const o = (typeof x === 'object' && x !== null ? x : {}) as Record<string, unknown>;
    const str = (k: string) => (typeof o[k] === 'string' ? (o[k] as string) : '');
    return { id: str('id'), label: str('label'), value: str('value') };
  });
}

/** ADR-0119 decision 10: a helper another machine asked for hangs under its parent there (the hub-wide key `<machine>/<agent>`); its own
 *  `parent_agent_id` stays empty so an older window shows it at the top level, never under a wrong local agent. */
function remoteParent(node: string | null | undefined, agent: string | null | undefined): string | undefined {
  return node && agent && !node.includes('/') && !agent.includes('/') ? `${node}/${agent}` : undefined;
}

export function startRequest(action: string, detail: string): StartRequest | undefined {
  if (action === 'agent.start.remote') {
    try {
      const d = JSON.parse(detail) as Record<string, unknown>;
      const s = (k: string) => (typeof d[k] === 'string' ? (d[k] as string) : '');
      // The folder is a full path on this machine, named by the asker: never "outside" anything here, and the depth is the asker's.
      return { agent: s('origin_agent'), agentKind: s('origin_agent_kind'), node: s('node'), kind: s('kind'), folder: s('folder'), prompt: s('prompt'), inside: true, worktree: d.worktree === true, depth: typeof d.depth === 'number' ? d.depth : 0, grantAllowed: d.grant_allowed === true, settings: startSettings(d.settings), options: detailLaunchOptions(detail), remote: { originNode: s('origin_node'), originAgent: s('origin_agent'), originAgentKind: s('origin_agent_kind') } };
    } catch {
      return undefined;
    }
  }
  if (action !== 'agent.start') return undefined;
  try {
    const d = JSON.parse(detail) as Record<string, unknown>;
    const s = (k: string) => (typeof d[k] === 'string' ? (d[k] as string) : '');
    // `grant_allowed` (a scoped grant may be given: not for a shell or plain terminal program); a node that does not say so offers none.
    return { agent: s('agent'), agentKind: s('agent_kind'), node: s('node'), kind: s('kind'), folder: s('folder'), prompt: s('prompt'), inside: d.inside === true, worktree: d.worktree === true, depth: typeof d.depth === 'number' ? d.depth : 1, grantAllowed: d.grant_allowed === true, settings: startSettings(d.settings), options: detailLaunchOptions(detail) };
  } catch {
    return undefined;
  }
}

const skipFields = (r: ReturnType<typeof skipOf>): Pick<ApprovalModel, 'skip' | 'skipUnknown'> => (r === undefined ? {} : 'ok' in r ? { skip: r.ok } : { skipUnknown: true });

// ADR-0090 Amendment A: a card for a switch to a mode that skips permissions belongs to the agent's run; when the agent ends the node
// withdraws it, and the window drops it at once too, so a stale card is never left to answer.
function dropSkipCards(v: View, agentKey: string): void {
  for (const [id, a] of v.approvals) if (a.agentId === agentKey && a.action === SKIP_ACTION) v.approvals.delete(id);
}

// What the approvals section shows: soonest to expire first.
/** `made`: the agents of this view when the caller has them; making them again for every list was half of a change's work (t-17994). */
export function approvalList(v: View, made?: readonly AgentTileModel[]): ApprovalModel[] {
  if (v.approvals.size === 0) return [];
  const names = new Map((made ?? tiles(v)).map((t) => [t.id, t.name]));
  return [...v.approvals.entries()]
    .map(([id, a]) => {
      const at = id.indexOf('/');
      return {
        id,
        node: at < 0 ? '' : id.slice(0, at),
        localId: at < 0 ? id : id.slice(at + 1),
        agentId: a.agentId,
        agentName: names.get(a.agentId) ?? '',
        machineName: (() => { const n = v.nodes.get(at < 0 ? '' : id.slice(0, at)); return n?.displayName || n?.hostname || ''; })(),
        action: a.action,
        detail: a.detail,
        expiresAtMs: a.expiresAtMs,
        start: startRequest(a.action, a.detail),
        ...(a.scopes ? (() => { const o = alwaysOffer(a.action, a.scopes, a.alwaysLabel ?? '', a.alwaysOptionId ?? ''); return o ? { always: o } : {}; })() : {}),
        ...skipFields(skipOf(a.action, a.detail, at < 0 ? '' : id.slice(0, at), a.agentId)),
        ...(a.signedDetail ? { signedDetail: true } : {}),
        ...(a.requestedAtMs ? { requestedAtMs: a.requestedAtMs } : {}),
      };
    })
    .sort((a, b) => a.expiresAtMs - b.expiresAtMs);
}

// ADR-0073: a machine not seen for a day is shown as old (the hub's `agora hub machines` uses the same threshold).
export const OLD_AFTER_MS = 24 * 60 * 60 * 1000;

export function isOld(m: { online: boolean; lastSeenMs: number }, now: number): boolean {
  return !m.online && now - m.lastSeenMs >= OLD_AFTER_MS;
}

// ADR-0073: the view as people see it: a forgotten machine and everything that belongs to it (its folders, worktrees, terminals,
// approvals and agents) are left out. A new object either way, so React sees the change.
export function shown(v: View): View {
  const hidden = new Set([...v.nodes].filter(([, n]) => n.forgotten).map(([id]) => id));
  if (hidden.size === 0) return { ...v };
  const under = (key: string) => hidden.has(key.split('/')[0] ?? '');
  const keep = <T,>(m: Map<string, T>, ok: (k: string, x: T) => boolean) => new Map([...m].filter(([k, x]) => ok(k, x)));
  return {
    ...v,
    nodes: keep(v.nodes, (id) => !hidden.has(id)),
    checkouts: keep(v.checkouts, (k, c) => !under(k) && !hidden.has(c.nodeId)),
    workspaces: keep(v.workspaces, (k, w) => !under(k) && !hidden.has(w.nodeId)),
    worktrees: keep(v.worktrees, (k) => !under(k)),
    agents: keep(v.agents, (k, a) => !under(k) && !hidden.has(a.nodeId)),
    agentWorkspaces: keep(v.agentWorkspaces, (k) => !under(k)),
    approvals: keep(v.approvals, (k) => !under(k)),
    withTerminal: new Set([...v.withTerminal].filter((k) => !under(k))),
    trusted: v.trusted && keep(v.trusted, (id) => !hidden.has(id)),
    localReviewBoards: v.localReviewBoards && keep(v.localReviewBoards, (_, board) => !hidden.has(board.writer)),
    flows: v.flows && keep(v.flows, (_, flow) => !hidden.has(flow.writer)),
    quota: v.quota && keep(v.quota, (node) => !hidden.has(node)),
  };
}

/** ADR-0091: the plan-limit observations the window holds, for the Usage panel, the cards and the start window. */
export function quotaObs(v: View): QuotaObs[] {
  return [...(v.quota?.values() ?? [])].flatMap((m) => [...m.values()]).map((q) => ({ machineId: q.nodeId, tool: q.tool, window: q.window, usedPercent: q.usedPercent, resetsAtMs: q.resetsAtMs, observedAtMs: q.observedAtMs }));
}

export interface MachineModel { id: string; name: string; /** ADR-0070: the generation of its latest link up, when known (a restart's new link is newer). */ linkGen?: number; /** ADR-0073 Amendment A: its host name, when the owner's name for it differs, and that name. */ hostname?: string; displayName?: string; os: string; online: boolean; agentsRunning: number; lastSeenMs: number; memoryBytes?: number; build?: string; terminalsOpen?: number; binary?: string; machine?: MachineFigures; capabilities?: string[]; releaseTarget?: string; updateChannel?: string; takesUpdates?: boolean; update?: NodeUpdateState; hubLocal?: boolean; updateAuto?: string; updateAutoOff?: string; takeOver?: TakeOver; following?: StandbyFollowing; notReady?: string; tunnel?: string; missingProjects?: string[]; rootStep?: RootStep; agentNamespaces?: AgentNamespaces; typing?: MachineTyping; /** ADR-0197 (t-12005): the jobs it runs for its agents; none when it reports none. */ jobs?: readonly JobV[];
  /** ADR-0210: as `NodeV`. */
  pauses?: readonly PauseV[]; pauseEnded?: { id: string; end: PauseEnd };
  /** ADR-0174: the shared projects whose team this machine refuses, keeping a newer one (the owner's full window only). */
  keptTeams?: TeamRefusalV[];
  /** t-6183 (M7.3): when its certificate ended, set only while it needs to join again (`net/certLapse.ts`): offline since before that
   * end, and the end the hub's word after it. */
  certEndedMs?: number;
  /** t-6766: when its certificate ends, set only while the hub's snapshot shows it within 28 days of its end and not renewed
   * (`net/certLapse.ts`); the window checks it is still to come. */
  certEndingMs?: number }

function certEndingOf(n: NodeV, snapshotAtMs: number | undefined): { certEndingMs?: number } {
  const ending = certEnding(n, snapshotAtMs);
  return ending === undefined ? {} : { certEndingMs: ending };
}

function certEndedOf(n: NodeV, snapshotAtMs: number | undefined): { certEndedMs?: number } {
  const ended = certEnded(n, snapshotAtMs);
  return ended === undefined ? {} : { certEndedMs: ended };
}

function keptTeamsOf(v: View, id: string): { keptTeams?: TeamRefusalV[] } {
  const kept = refusedOnMachine(v.teamRefusals, id);
  return kept.length > 0 ? { keptTeams: kept } : {};
}

// Online machines first, then by name.
export function machines(v: View): MachineModel[] {
  return [...v.nodes.entries()]
    .map(([id, n]) => ({ id, name: visible(n.displayName || n.hostname || id), ...(n.displayName ? { displayName: visible(n.displayName) } : {}), ...(n.displayName && n.hostname && n.hostname !== n.displayName ? { hostname: visible(n.hostname) } : {}), os: visible(n.os), online: n.online, agentsRunning: n.agentsRunning, lastSeenMs: n.lastEventMs, memoryBytes: n.memoryBytes, build: n.build === undefined ? undefined : visible(n.build), terminalsOpen: n.terminalsOpen, binary: n.binary === undefined ? undefined : visible(n.binary), ...(n.machine ? { machine: { ...n.machine, disks: n.machine.disks.map((d) => ({ ...d, mount: visible(d.mount) })) } } : {}), ...(n.capabilities ? { capabilities: n.capabilities } : {}), ...(n.releaseTarget ? { releaseTarget: visible(n.releaseTarget) } : {}), ...(n.updateChannel ? { updateChannel: visible(n.updateChannel) } : {}), ...(n.takesUpdates ? { takesUpdates: true } : {}), ...(n.update ? { update: n.update } : {}), ...(n.hubLocal ? { hubLocal: true } : {}), ...(n.updateAuto ? { updateAuto: n.updateAuto } : {}), ...(n.updateAutoOff ? { updateAutoOff: n.updateAutoOff } : {}), ...(n.takeOver ? { takeOver: n.takeOver } : {}), ...(n.following ? { following: n.following } : {}), ...(n.takeOver?.allowed && n.notReady !== undefined ? { notReady: n.notReady } : {}), ...(!n.online && n.tunnel ? { tunnel: n.tunnel } : {}), ...(n.missingProjects ? { missingProjects: n.missingProjects } : {}), ...(n.rootStep && n.rootStep.build !== n.build ? { rootStep: { build: visible(n.rootStep.build), command: n.rootStep.command } } : {}), ...(n.agentNamespaces ? { agentNamespaces: n.agentNamespaces } : {}), ...(n.typing ? { typing: n.typing } : {}), ...(n.jobs ? { jobs: n.jobs } : {}), ...(n.linkGen ? { linkGen: n.linkGen } : {}), ...(n.pauses ? { pauses: n.pauses } : {}), ...(n.pauseEnded ? { pauseEnded: n.pauseEnded } : {}), ...keptTeamsOf(v, id), ...certEndedOf(n, v.snapshotAtMs), ...certEndingOf(n, v.snapshotAtMs) }))
    .sort((a, b) => Number(b.online) - Number(a.online) || a.name.localeCompare(b.name));
}

export interface ProjectChoice { node: string; projectId: string; label: string; path?: string }

export interface ProjectLocation { node: string; projectId: string; name: string }

/** A project can have a floor even before anything starts there. One location per project and machine. */
export function projectLocations(v: Pick<View, 'checkouts' | 'workspaces'>): ProjectLocation[] {
  const locations = new Map<string, ProjectLocation>();
  const add = (node: string, projectId: string, path: string) => {
    if (!node || !projectId) return;
    const key = JSON.stringify([node, projectId]);
    if (!locations.has(key)) locations.set(key, { node, projectId, name: lastSegment(path) || projectId });
  };
  for (const checkout of v.checkouts.values()) add(checkout.nodeId, checkout.projectId, checkout.path);
  for (const workspace of v.workspaces.values()) {
    if (!workspace.managed) add(workspace.nodeId, workspace.projectId, workspace.gitRoot || workspace.path);
  }
  return [...locations.values()];
}

/** ADR-0136: a disk of an online machine that runs low, most urgent first (critical, then the least free). */
export interface DiskAlert { machine: string; machineName: string; mount: string; free: number; total: number; level: 'low' | 'critical' }
export function diskAlerts(list: readonly MachineModel[]): DiskAlert[] {
  const out: DiskAlert[] = [];
  for (const m of list) {
    if (!m.online || !m.machine) continue;
    for (const d of m.machine.disks) {
      const level = diskLevel(d);
      if (level !== 'ok') out.push({ machine: m.id, machineName: m.name, mount: d.mount, free: d.free, total: d.total, level });
    }
  }
  return out.sort((a, b) => Number(b.level === 'critical') - Number(a.level === 'critical') || a.free - b.free);
}

// Where an agent can be started: every project checked out on a machine that is online.
export function projectChoices(v: View): ProjectChoice[] {
  const choices = new Map<string, ProjectChoice>();
  for (const c of [...v.checkouts.values(), ...v.workspaces.values()]) {
    if (v.nodes.get(c.nodeId)?.online) choices.set(`${c.nodeId}/${c.path}`, { node: c.nodeId, projectId: c.projectId, path: c.path,
      label: visible(`${v.nodes.get(c.nodeId)?.displayName || v.nodes.get(c.nodeId)?.hostname || c.nodeId} · ${lastSegment(c.path) || c.projectId}`) });
  }
  return [...choices.values()].sort((a, b) => a.label.localeCompare(b.label));
}

// `via`: the machine whose word alone says who sent it, when that is not the sender's machine (see `MessageV.via`). It is the
// machine's id, which the hub checked against its certificate, never the host name the machine reports for itself: a node could
// call itself after the sender's machine.
// `fromId` is the sender's key, so the team chat can draw its avatar; `toMachine` names the recipient's machine on a message between machines.
// `toIds`: on a row that folds a channel post's copies, the agents it reached (`toId` names the one agent of any other row).
export interface MessageModel { from: string; to: string; body: string; atMs: number; crossMachine: boolean; via?: string; fromId?: string; toId?: string; toMachine?: string; toIds?: readonly string[]; person?: PersonV }

/** Whether `m` was written to agent `id`: to it alone, or a channel post that reached it (t-2314). */
export function messageFor(m: MessageModel, id: string): boolean {
  return m.toId === id || (m.toIds?.includes(id) ?? false);
}

// t-979 F4: in a shared project the hub hands a `#channel` post to each receiving agent as a copy of its own, its body `[#name] text`
// (ADR-0039), and each receiving machine records its own agents' copies; such copies from one sender with the same body within this
// span are one post. Each machine gives its copy an id of its own (ADR-0074), so no id ties them together.
const CHANNEL_COPY = /^\[(#[a-z0-9_-]{1,32})\] /;
const CHANNEL_COPY_MS = 5_000;

// The newest messages first, with agent names instead of ids. A message between two machines says so. Two or more copies of one channel
// post are one row "to #name", its text without the prefix; a lone copy stays as it came (to its one agent, prefix and all).
// `made`: as for `approvalList`.
export function recentMessages(v: View, limit = 5, made?: readonly AgentTileModel[]): MessageModel[] {
  if (v.messages.length === 0) return [];
  const byId = new Map((made ?? tiles(v)).map((t) => [t.id, t]));
  let names: Map<string, string> | undefined;
  const label = (id: string) => byId.get(id)?.name ?? id;
  const machine = (id: string) => id.split('/')[0];
  const out: MessageModel[] = [];
  // A row that heads copies of a channel post: its channel, its whole body and the agents it already counts.
  const heads = new Map<MessageModel, { channel: string; body: string; to: Set<string> }>();
  // Every held message is looked at (at most MAX_MESSAGES), so a post's copies fold even when other messages came between them.
  for (let i = v.messages.length - 1; i >= 0; i--) {
    const m = v.messages[i]!;
    // t-3741: a person's post is one row as it came: from the person (no agent of this window), to an agent or to `#team`. A post to
    // everyone is for each agent of its project this window lists (an agent's unread chip counts it), named as the window names it.
    if (m.person) {
      const p = m.person;
      if (m.to === TEAM_CHANNEL) {
        names ??= projectNames(byId.values());
        const of = [...byId.values()].filter((a) => !!a.projectId && sameProject(a.projectId, p.projectId));
        // The hub may still name the project by its address before a repository move.
        const project = names.get(foldProjectId(p.projectId)) ?? (of[0]?.projectId && names.get(foldProjectId(of[0].projectId)));
        out.push({ from: p.name, to: TEAM_CHANNEL, toIds: of.map((a) => a.id), body: m.body, atMs: m.atMs, crossMachine: false,
          person: { ...p, project: project ?? p.projectId } });
      } else {
        out.push({ from: p.name, to: label(m.to), toId: m.to, body: m.body, atMs: m.atMs, crossMachine: false, person: p });
      }
      continue;
    }
    const crossMachine = m.to.includes('/') && machine(m.from) !== machine(m.to);
    const copy = CHANNEL_COPY.exec(m.body);
    if (copy) {
      // A copy only its receiving machine reports (`via`) folds into a row the sender's machine vouches for, as one more agent the
      // post reached, or with copies the same machine reports, the row keeping that machine's mark; never with another machine's
      // unconfirmed copies. A copy the sender's machine vouches for confirms the row, as a twin does (#905).
      const head = [...heads.entries()].find(([row, h]) => row.fromId === m.from && h.body === m.body && !h.to.has(m.to)
        && Math.abs(row.atMs - m.atMs) <= CHANNEL_COPY_MS && (!m.via || !row.via || row.via === m.via));
      if (head) {
        const [row, h] = head;
        h.to.add(m.to);
        Object.assign(row, { to: h.channel, body: m.body.slice(copy[0].length), crossMachine: row.crossMachine || crossMachine, toIds: [...h.to] });
        delete row.toId;
        delete row.toMachine;
        if (!m.via) delete row.via;
        continue;
      }
    }
    const row: MessageModel = {
      from: label(m.from), to: label(m.to), body: m.body, atMs: m.atMs, crossMachine, fromId: m.from, toId: m.to,
      ...(crossMachine ? { toMachine: byId.get(m.to)?.machine ?? machine(m.to) } : {}),
      ...(m.via ? { via: m.via } : {}),
    };
    if (copy) heads.set(row, { channel: copy[1]!, body: m.body, to: new Set([m.to]) });
    out.push(row);
  }
  return out.slice(0, limit);
}

// ADR-0130 Amendment A: a project's existing channels, the `#name`s its agents wrote to in the messages this window holds (at most
// `MAX_MESSAGES`), newest first. A copy only a third machine vouches for (`via`) does not count, nor a sender this window cannot place
// in the project by its folded id (ADR-0115).
const CHANNEL = /^#[a-z0-9_-]{1,32}$/;
export function projectChannels(v: View, projectId: string): string[] {
  const byId = new Map(tiles(v).map((t) => [t.id, t]));
  const seen: string[] = [];
  for (let i = v.messages.length - 1; i >= 0; i--) {
    const m = v.messages[i]!;
    if (m.via || !CHANNEL.test(m.to) || seen.includes(m.to)) continue;
    if (sameProject(byId.get(m.from)?.projectId ?? '', projectId)) seen.push(m.to);
  }
  return seen;
}

// `id` is the board's key (`<project>/<task>`); `taskId` is the id the board and the node know.
interface SubtaskProgress { accepted: number; total: number }
// ADR-0131: `pickup` is the owner's mark on the task; `pickedUp` is set only while the task's claim (or the claim it was finished
// under) is the one a rule made: the last pickup's agent is its owner now. A pickup released and claimed again by hand is not one.
export interface BoardAnchorContext {
  node: string;
  machine: string;
  workspaceRef?: AgentTileModel['workspaceRef'];
  head: string;
  conversationId?: Uint8Array;
}

interface BoardTaskContext {
  anchor?: BoardAnchorContext;
  agentId: string;
  path: string;
  branch: string;
  online: boolean;
  conversation: boolean;
}
export interface BoardTaskModel {
  id: string;
  taskId?: string;
  title: string;
  status: 'open' | 'claimed' | 'review' | 'done';
  fields?: agora.v1.TaskFields.$Properties;
  historyPos?: number;
  owner: string;
  ownerId?: string;
  /** Held by an agent on a machine this person does not hold the project on: no owner, and the card shows it as held. */
  ownerHidden?: boolean;
  ownerAvatar?: { kind: string; accent: string };
  /** The agent that holds it now (claimed, or waiting for a review), for its logo in its state's ring. */
  ownerTile?: AgentTileModel;
  ownerState?: UiState;
  ownerSince?: number;
  claimAt?: number;
  ownerReportedState?: UiState;
  ownerEnded?: boolean;
  ownerSkips?: boolean;
  machine?: { id: string; name: string };
  context?: BoardTaskContext;
  review?: TaskReviewModel;
  pickup?: boolean;
  pickedUp?: { atMs: number };
  held?: string[];
  handoffs?: HandoffDeliveryModel[];
  parent?: { id?: string; title: string };
  subtasks?: SubtaskProgress;
  waitsOnArchived?: boolean;
  /** ADR-0156 slice 3 (t-3205): the holder's checkpoint at the current claim (its summary is the holder's untrusted words), and the last
   *  hand-on. A machine's own board carries them; the shared board from S8. */
  checkpoint?: agora.v1.TaskCheckpoint.$Properties;
  lastTransfer?: agora.v1.TaskTransferRecord.$Properties;
  /** ADR-0169 decision 7 (t-6005): the task's place in a flow (`TaskSnapshot.flow_run`); absent when it is in none. */
  flowRun?: TaskFlowRun;
  /** The review carries a copy of the work card's run, even before either report. */
  flowReview?: boolean;
  flowAtMs?: number;
}
export interface BoardLeaseModel { path: string; holder: string; expiresAtMs: number; /** t-3339: the holder's agent id (the Office matches its close-up by it). */ holderId?: string }
export interface BoardFolderModel { nodeId: string; machine: string; path: string }
/**
 * `teamWriter` (t-2981), set by `boards()` on the hub's copy of a project only: the node whose board writes the team this copy shows, when
 * the project's team is on its machine's board for the team alone (Review off: the window has no board of that machine to show it on);
 * `null` when the window shows that machine's own board, which then has the Team tab. Absent: the team of the board's own writer.
 */
export interface BoardModel { teamWriter?: string | null; shared?: boolean;
  /** t-6238: a machine's own board that holds the project's team alone (Review off); see `projectBoard`. */
  teamOnly?: boolean; machineIds?: readonly string[]; projectId: string; project: string; writer?: { id: string; name: string }; frozen?: boolean; reviewEnabled?: boolean; folders: BoardFolderModel[]; tasks: BoardTaskModel[]; leases: BoardLeaseModel[] }

export function boardKey(board: BoardModel): string {
  return boardWriterKey(board.projectId, board.writer?.id);
}

export function boardWriterKey(projectId: string, writer?: string): string {
  return JSON.stringify([foldProjectId(projectId), writer ?? '']);
}

function anchoredContext(v: View, projectId: string, anchor: agora.v1.TaskAnchor.$Properties, workspaceIds: ReadonlyMap<string, string>): BoardTaskContext | undefined {
  const agentId = anchor.agentId ?? '';
  const i = agentId.indexOf('/');
  if (i <= 0) return;
  const nodeId = agentId.slice(0, i);
  const node = v.nodes.get(nodeId);
  const id = workspaceIds.get(anchor.context?.workspaceId ?? '') ?? '';
  const workspace = id ? v.workspaces.get(id) : undefined;
  const worktree = workspace || !id ? undefined : v.worktrees.get(id);
  const location = workspace ?? (worktree && v.checkouts.get(worktree.checkoutId));
  const path = location?.nodeId === nodeId && location.projectId !== undefined && sameProject(location.projectId, projectId) ? workspace?.path ?? worktree?.path ?? '' : '';
  const conversationId = anchor.context?.conversationId;
  const agent = v.agents.get(agentId);
  return {
    agentId,
    path,
    branch: anchor.context?.branch ?? '',
    online: !!node?.online && !node.forgotten,
    conversation: !!agent && !agent.hidden && !v.forgottenAgents?.has(agentId) && conversationId?.length === 16,
    anchor: {
      node: nodeId,
      machine: node?.displayName || node?.hostname || nodeId,
      ...(path && id.startsWith(`${nodeId}/`) ? { workspaceRef: { node: nodeId, id: id.slice(nodeId.length + 1), directory: !!workspace } } : {}),
      head: anchor.context?.head ?? '',
      ...(conversationId?.length === 16 ? { conversationId } : {}),
    },
  };
}

// A selected workspace is authoritative. If its record goes away, the worktree on the tile cannot stand in for it.
function taskContext(v: View, projectId: string, owner: AgentTileModel | undefined): BoardTaskContext | undefined {
  if (!owner || !owner.projectId || !sameProject(owner.projectId, projectId) || v.forgottenAgents?.has(owner.id)) return;
  const agent = v.agents.get(owner.id);
  if (!agent || agent.hidden) return;
  const node = v.nodes.get(agent.nodeId);
  if (!node || node.forgotten) return;

  const workspaceId = v.agentWorkspaces.get(owner.id);
  const workspace = workspaceId ? v.workspaces.get(workspaceId) : undefined;
  const worktree = workspaceId ? undefined : v.worktrees.get(agent.worktreeId);
  const checkout = worktree && v.checkouts.get(worktree.checkoutId);
  const location = workspace ?? checkout;
  const path = workspace?.path ?? worktree?.path;
  if (!path || location?.nodeId !== agent.nodeId || !location.projectId || !sameProject(location.projectId, projectId)) return;

  return {
    agentId: owner.id,
    path,
    branch: workspace ? (workspace.gitRoot ? workspace.branch : '') : worktree?.branch ?? '',
    online: node.online && !owner.closed,
    conversation: owner.terminal === false,
  };
}

/** A machine names who gave a card back with its own name before it, also when that was its flow (`desk/flow`); the hub's board says `flow`.
 *  The window reads one word, so the card says "Set aside by the flow" and offers the way back on both boards. */
const localFields = (fields: agora.v1.TaskFields.$Properties | null | undefined, writer: string) =>
  (fields?.releasedBy === `${writer}/flow` ? { ...fields, releasedBy: 'flow' } : fields ?? undefined);

// A project has a board even before its first task or file lock. Agent names replace ids in its rows.
// `made`: as for `approvalList`.
export function boards(v: View, workspaceIds: ReadonlyMap<string, string> = new Map(), made?: readonly AgentTileModel[]): BoardModel[] {
  const agents = new Map((made ?? tiles(v)).map((t) => [t.id, t]));
  const machineIds = [...v.nodes].filter(([, node]) => !node.forgotten).map(([id]) => id);
  const label = (id: string) => agents.get(id)?.name ?? id;
  // Index once by logical identity; selected subdirectories in a Git checkout describe the same project root.
  const contexts = new Map<string, { project: string; folders: Map<string, BoardFolderModel> }>();
  const addFolder = (project: string, nodeId: string, path: string) => {
    if (!project || !nodeId || !path) return;
    let context = contexts.get(project);
    if (!context) contexts.set(project, (context = { project: lastSegment(path) || project, folders: new Map() }));
    context.folders.set(`${nodeId}\u0000${path}`, { nodeId, machine: v.nodes.get(nodeId)?.hostname || nodeId, path });
  };
  const projects = new Set<string>();
  const workspaceFolders = new Set<string>();
  for (const c of v.checkouts.values()) addFolder(c.projectId, c.nodeId, c.path);
  for (const w of v.workspaces.values()) {
    const path = w.gitRoot || w.path;
    if (w.managed || !w.projectId || !w.nodeId || !path) continue;
    addFolder(w.projectId, w.nodeId, path);
    workspaceFolders.add(`${w.nodeId}\u0000${path}`);
    projects.add(w.projectId);
  }
  // An inspected workspace can carry a portable id while discovery of the same folder reported a git id.
  // Prefer the workspace for empty projects, and keep both contexts available for existing boards.
  for (const c of v.checkouts.values()) {
    if (c.projectId && c.nodeId && c.path && !workspaceFolders.has(`${c.nodeId}\u0000${c.path}`)) projects.add(c.projectId);
  }
  const by = new Map<string, BoardModel>();
  const board = (id: string) => {
    let b = by.get(id);
    if (!b) {
      const context = contexts.get(id);
      const folders = [...(context?.folders.values() ?? [])].sort((a, b) => a.nodeId.localeCompare(b.nodeId) || a.path.localeCompare(b.path));
      by.set(id, (b = { machineIds, projectId: id, project: context?.project || id, ...(v.reviewProjects.has(id) ? { reviewEnabled: true } : {}), folders, tasks: [], leases: [] }));
    }
    return b;
  };
  for (const id of projects) board(id);
  const projectNodes = new Map<string, Set<string>>();
  for (const [id, context] of contexts) projectNodes.set(id, new Set([...context.folders.values()].filter(folder => v.nodes.get(folder.nodeId)?.online).map(folder => folder.nodeId)));
  for (const agent of agents.values()) {
    if (!agent.projectId || !agent.machineId || !v.nodes.get(agent.machineId)?.online || agent.closed || agent.interrupted) continue;
    const nodes = projectNodes.get(agent.projectId) ?? new Set<string>();
    nodes.add(agent.machineId);
    projectNodes.set(agent.projectId, nodes);
  }
  for (const [id, nodes] of projectNodes) if (nodes.size >= 2 && by.has(id)) board(id).shared = true;
  const heldBy = new Map<string, string[]>();
  for (const l of v.leases.values()) { const list = heldBy.get(l.agentId); if (list) list.push(l.path); else heldBy.set(l.agentId, [l.path]); }
  const handoffsByTask = new Map<string, HandoffDeliveryModel[]>();
  for (const delivery of v.handoffDeliveries.values()) {
    const row = { ...delivery, receiverId: delivery.receiver, receiver: label(delivery.receiver) };
    const list = handoffsByTask.get(delivery.taskKey);
    if (list) list.push(row);
    else handoffsByTask.set(delivery.taskKey, [row]);
  }
  const subtasks = new Map<string, SubtaskProgress>();
  for (const [id, task] of v.tasks) {
    if (!task.parentTaskId) continue;
    const parentKey = `${task.projectId}/${task.parentTaskId}`;
    const progress = subtasks.get(parentKey) ?? { accepted: 0, total: 0 };
    progress.total += 1;
    // ADR-0163 Amendment A: a subtask a person marked done (done, no agent) counts as accepted for its parent.
    if (v.reviews.get(id)?.state === 'accepted' || (task.done && !task.ownerId && !task.ownerHidden)) progress.accepted += 1;
    subtasks.set(parentKey, progress);
  }
  for (const [id, t] of v.tasks) {
    const owner = t.ownerId ? agents.get(t.ownerId) : undefined;
    const context = t.anchor ? anchoredContext(v, t.projectId, t.anchor, workspaceIds) : taskContext(v, t.projectId, owner);
    const pending = v.reviews.get(id);
    const target = pending?.state === 'pending' && t.fields?.createdBy === 'flow' && t.reviews ? `${t.projectId}/${t.reviews}` : undefined;
    const work = target && target !== id ? v.tasks.get(target) : undefined;
    const review = pending && target && work && work.projectId === t.projectId && !work.fields?.archived && v.reviews.get(target)?.state === 'pending'
      ? { ...pending, reviews: t.reviews } : pending;
    const parentId = t.parentTaskId ? `${t.projectId}/${t.parentTaskId}` : undefined;
    const parent = parentId ? v.tasks.get(parentId) : undefined;
    const machineId = context?.anchor?.node ?? owner?.machineId;
    const machineName = context?.anchor?.machine ?? owner?.machine;
    const progress = subtasks.get(id);
    const projectBoard = board(t.projectId);
    if (t.shared || t.anchor || review || t.fields || (projectNodes.get(t.projectId)?.size ?? 0) >= 2) projectBoard.shared = true;
    const ownerAgent = v.agents.get(t.ownerId);
    projectBoard.tasks.push({ fields: t.fields, historyPos: t.historyPos, ownerSince: owner?.since, claimAt: t.anchor ? num(t.anchor.capturedAtMs) : undefined,
      ownerReportedState: ownerAgent ? uiState(ownerAgent.state) : undefined, ownerEnded: owner?.closed && !owner.interrupted, ...(context ? { context } : {}), ...(machineId ? { machine: { id: machineId, name: machineName || machineId } } : {}), ...(owner?.kind ? { ownerAvatar: { kind: owner.kind, accent: owner.accent } } : {}), ...(owner && !t.done ? { ownerTile: owner } : {}), id, taskId: id.slice(t.projectId.length + 1), title: t.title, status: review?.state === 'pending' ? 'review' : t.done ? 'done' : t.ownerId || t.ownerHidden ? 'claimed' : 'open', ...(review ? { review } : {}), owner: t.ownerId ? label(t.ownerId) : '', ...(t.ownerId ? { ownerId: t.ownerId } : {}), ...(t.ownerHidden && !t.ownerId ? { ownerHidden: true } : {}), ownerState: owner?.state, ownerSkips: owner?.skipsPermissions, held: t.ownerId ? heldBy.get(t.ownerId) ?? [] : [], handoffs: handoffsByTask.get(id)?.reverse(), ...(parent ? { parent: { id: parentId, title: parent.title } } : {}), ...(progress ? { subtasks: progress } : {}),
      ...(t.fields?.waitsOnArchived ? { waitsOnArchived: true } : {}), ...(t.pickupEligible ? { pickup: true } : {}), ...(t.pickedUp && t.ownerId && t.pickedUp.agentId === t.ownerId ? { pickedUp: { atMs: t.pickedUp.atMs } } : {}),
      ...(t.checkpoint && t.ownerId && !t.done ? { checkpoint: t.checkpoint } : {}), ...(t.lastTransfer ? { lastTransfer: t.lastTransfer } : {}), ...(t.flowRun ? { flowRun: t.flowRun, ...(t.flowAtMs ? { flowAtMs: t.flowAtMs } : {}), ...(t.reviews && t.fields?.createdBy === 'flow' ? { flowReview: true } : {}) } : {}) });
  }
  // A lease belongs to its holder's project.
  for (const l of v.leases.values()) {
    const project = agents.get(l.agentId)?.projectId;
    if (!project) continue; // a holder this window does not know (yet) has no project to show it under
    board(project).leases.push({ path: l.path, holder: label(l.agentId), holderId: l.agentId, expiresAtMs: l.expiresAtMs });
  }
  const localModels: BoardModel[] = [];
  const hostNames = new Map<string, number>();
  if (v.localReviewBoards?.size) for (const [id, node] of v.nodes) {
    if (!node.forgotten) {
      const name = node.hostname || id;
      hostNames.set(name, (hostNames.get(name) ?? 0) + 1);
    }
  }
  for (const local of v.localReviewBoards?.values() ?? []) {
    const states = agora.v1.LocalTaskBoardState;
    const node = v.nodes.get(local.writer);
    if (node?.forgotten || local.state === states.LOCAL_TASK_BOARD_STATE_PROMOTED) continue;
    const context = contexts.get(local.projectId);
    const name = node?.hostname || local.writer;
    const machine = { id: local.writer, name: (hostNames.get(name) ?? 0) > 1 ? deviceLabel(name, local.writer) : name };
    const keyOf = (taskId: string) => JSON.stringify([local.projectId, local.writer, taskId]);
    const progress = new Map<string, SubtaskProgress>();
    for (const row of local.tasks.values()) {
      if (!row.parentTaskId) continue;
      const count = progress.get(row.parentTaskId) ?? { accepted: 0, total: 0 };
      count.total += 1;
      if (row.review?.state === agora.v1.TaskReviewState.TASK_REVIEW_STATE_ACCEPTED) count.accepted += 1;
      progress.set(row.parentTaskId, count);
    }
    const tasks: BoardTaskModel[] = [];
    for (const [taskId, row] of local.tasks) {
      const ownerId = row.claimedByAgentId ?? '';
      const owner = agents.get(ownerId);
      const review = row.review && reviewOf(row.review);
      if (review?.state === 'pending' && row.fields?.createdBy === 'flow' && row.reviews && row.reviews !== taskId) {
        const work = local.tasks.get(row.reviews);
        if (work?.review && !work.fields?.archived && reviewOf(work.review)?.state === 'pending') review.reviews = row.reviews;
      }
      if (review && row.review?.reportRevision != null) review.reportRevision = row.review.reportRevision;
      const context = row.anchor ? anchoredContext(v, local.projectId, row.anchor, workspaceIds) : taskContext(v, local.projectId, owner);
      const parent = row.parentTaskId && local.tasks.get(row.parentTaskId);
      tasks.push({
        id: keyOf(taskId), taskId, title: row.title ?? '', context, fields: localFields(row.fields, local.writer),
        status: review?.state === 'pending' ? 'review' : row.done ? 'done' : ownerId ? 'claimed' : 'open',
        ...(review ? { review } : {}), owner: ownerId ? label(ownerId) : '',
        ...(ownerId ? { ownerId, held: heldBy.get(ownerId) ?? [] } : {}),
        ...(owner?.kind ? { ownerAvatar: { kind: owner.kind, accent: owner.accent } } : {}), ...(owner && !row.done ? { ownerTile: owner } : {}),
        ownerState: owner?.state, ownerSkips: owner?.skipsPermissions,
        ...(parent && row.parentTaskId ? { parent: { id: keyOf(row.parentTaskId), title: parent.title ?? '' } } : {}),
        subtasks: progress.get(taskId),
        ...(row.checkpoint && ownerId && !row.done ? { checkpoint: row.checkpoint } : {}),
        ...(row.lastTransfer ? { lastTransfer: row.lastTransfer } : {}),
        // A row from the snapshot is the TaskSnapshot itself (its flow run there); one from LocalTaskBoardChanged carries its own
        // (`LocalTaskBoardRow.flow_run`, t-6003 S3b-3c).
        ...withFlowRun(row.flowRun),
        ...(row.flowAtMs ? { flowAtMs: row.flowAtMs } : {}),
        ...(row.flowRun && row.reviews && row.fields?.createdBy === 'flow' ? { flowReview: true } : {}),
      });
    }
    localModels.push({
      machineIds, projectId: local.projectId, project: context?.project || local.projectId,
      writer: machine, reviewEnabled: !local.teamOnly, ...(local.teamOnly ? { teamOnly: true } : {}),
      frozen: local.state === states.LOCAL_TASK_BOARD_STATE_FROZEN,
      folders: [...(context?.folders.values() ?? [])].filter(folder => folder.nodeId === local.writer),
      tasks, leases: [],
    });
  }
  // t-6238 (t-2981's leftover): a machine's board that holds the project's team alone (Review off) is the project's one board. The
  // hub's copy beside it is left out when it holds nothing of its own (no card, not shared), and its held files go with the board. Two
  // machines' boards of one project, or a copy with cards, are both shown: the window does not guess.
  const locals = new Map<string, number>();
  for (const m of localModels) locals.set(m.projectId, (locals.get(m.projectId) ?? 0) + 1);
  for (const m of localModels) {
    const copy = by.get(m.projectId);
    if (!m.teamOnly || locals.get(m.projectId) !== 1 || !copy || copy.tasks.length > 0 || copy.shared) continue;
    m.leases = copy.leases;
    by.delete(m.projectId);
  }
  const shownLocal = new Set(localModels.map((m) => m.projectId));
  for (const b of by.values()) {
    const writer = hubCopyTeamWriter(v, b.projectId, shownLocal.has(b.projectId));
    if (writer !== undefined) b.teamWriter = writer;
  }
  return [...by.values(), ...localModels].sort((a, b) => a.project.localeCompare(b.project)
    || a.projectId.localeCompare(b.projectId) || (a.writer?.id ?? '').localeCompare(b.writer?.id ?? ''));
}

/**
 * t-6238: the board that is the project's own: the hub's copy, else the one machine board that holds the project's team alone (Review
 * off), which `boards` lets stand in for an empty copy. A Review board of a machine is never the project's board (as before).
 */
export function projectBoard<B extends Pick<BoardModel, 'projectId' | 'writer' | 'teamOnly'>>(list: readonly B[], projectId: string): B | undefined {
  const copy = list.find((b) => sameProject(b.projectId, projectId) && !b.writer);
  if (copy) return copy;
  const alone = list.filter((b) => sameProject(b.projectId, projectId) && b.teamOnly);
  return alone.length === 1 ? alone[0] : undefined;
}

/**
 * t-2981: the team the hub's copy of a project shows. The hub's own team first (the project is shared, or became so). Else, when the
 * window shows a machine's own board of the project, that board has the team and this copy none (`null`). Else the one machine whose
 * board holds the project's team alone (Review off, ADR-0155): its node writes it, at the version the window holds under that node.
 * With none, or more than one, the hub's (`undefined`): the first change goes to the hub, which routes it as before.
 */
function hubCopyTeamWriter(v: View, projectId: string, localShown: boolean): string | null | undefined {
  if (v.teams?.has(teamKey(projectId, ''))) return undefined;
  if (localShown) return null;
  let only: string | undefined;
  for (const team of v.teams?.values() ?? []) {
    if (!sameProject(team.projectId, projectId) || !team.writer || v.nodes.get(team.writer)?.forgotten) continue;
    if (only !== undefined) return undefined;
    only = team.writer;
  }
  return only;
}

export interface ProjectCost { label: string; microUsd: number }

// Estimated spend per project (the folder name of its checkout or selected folder), biggest first. Only agents the hub had a price for
// count; `perAgent` is the hub's answer keyed by agent. Agents whose project is not known add to no row.
export function costByProject(v: View, perAgent: ReadonlyMap<string, number>): ProjectCost[] {
  const byProject = new Map<string, ProjectCost>();
  for (const [id, a] of v.agents) {
    const micro = perAgent.get(id);
    if (micro === undefined) continue;
    // F1420: an agent started in a folder belongs to that folder's project, as its tile says; one in a worktree, to its checkout's.
    const ws = v.workspaces.get(v.agentWorkspaces.get(id) ?? '');
    const checkout = ws ? undefined : v.checkouts.get(v.worktrees.get(a.worktreeId)?.checkoutId ?? '');
    const project = ws ? { projectId: ws.projectId, path: ws.gitRoot || ws.path } : checkout;
    if (!project) continue;
    const key = foldProjectId(project.projectId);
    const row = byProject.get(key) ?? { label: lastSegment(project.path) || project.projectId, microUsd: 0 };
    row.microUsd += micro;
    byProject.set(key, row);
  }
  return [...byProject.values()].sort((a, b) => b.microUsd - a.microUsd || a.label.localeCompare(b.label));
}

// "1.2 GB": what the agents on a machine hold in memory. Units are the same in every language.
export function bytesLabel(n: number): string {
  if (!(n > 0)) return '';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0, v = n;
  while (v >= 1024 && i < units.length - 1) { v /= 1024; i++; }
  return `${v >= 10 || i === 0 ? Math.round(v) : oneDecimal(v)} ${units[i]}`;
}
