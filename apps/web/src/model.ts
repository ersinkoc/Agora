// Client-side view model. Components render this; rendering never mutates state (AGENTS.md: render is pure).
import type { ActivityV, PlanCount } from './net/activity';

// ADR-0058: one mode or model an agent offers. Name and description are the agent's own words.
export interface SessionOptionModel { id: string; name: string; description: string; skipsPermissions: boolean }
// What an agent reported about its session: the modes and models it offers and the ones in use, how full its context is, and its own
// cost (in micro-units of `currency`). Absent parts were never reported.
// ADR-0090: one setting of the session the agent lets the user change (the model, the mode, the reasoning effort, ...). Every word in it is
// the agent's own and untrusted. `skipsPermissions` is the node's own judgement (a choice, or for a boolean the option as a whole): it is
// shown, never sent from the window.
export type ConfigCategory = 'mode' | 'model' | 'model_config' | 'thought_level' | 'custom' | '';
export interface ConfigOptionModel { id: string; name: string; description: string; category: ConfigCategory; type: 'select' | 'boolean'; current: string; choices: SessionOptionModel[]; skipsPermissions: boolean }
// A slash command the agent offers; `inputHint` says what follows its name (empty when nothing does).
export interface CommandModel { name: string; description: string; inputHint: string }
export interface SessionModel {
  /** ADR-0090: the agent's own list of settings (`AgentSessionConfig`), when its node offers one; absent from an old node. */
  config?: ConfigOptionModel[];
  /** ADR-0090: the slash commands the agent offers (`AgentCommands`). */
  commands?: CommandModel[];
  modes: SessionOptionModel[];
  models: SessionOptionModel[];
  currentMode: string;
  currentModel: string;
  contextTokens: number;
  contextWindow: number;
  costMicros?: number;
  currency?: string;
}

export type UiState = 'working' | 'needs-you' | 'finished' | 'idle' | 'unknown';

export type ResumePermissionReason = 'policy_forbids' | 'restore_disabled' | 'option_unavailable';

export interface AgentTileModel {
  chatEarlierHistory?: boolean;
  /** ADR-0199 Amendment C: its machine keeps the conversation's pictures for the windows that may read it; also while it is away, so that
   *  what was drawn stays as it is. */
  chatPictures?: boolean;
  id: string;
  name: string; // generated short name, e.g. "claude · amber"
  autoName?: string; // the generated name, when the person gave the agent one of their own (net/agentNames.ts)
  accent: string; // CSS color for this instance
  kind?: string; // what kind of agent it is ("claude", "codex"), as the node reported it
  machine: string;
  machineId?: string; // Enrollment identity; host names are display labels and need not be unique.
  workspace: string;
  state: UiState;
  /** F518535: it runs on a machine that is not connected now, so `state` is only the last one heard (`shownState` says so). */
  away?: boolean;
  preview: string; // last lines of the terminal, from a cell snapshot
  since?: number; // when the current state began (ms since epoch); orders the attention flow
  tokens?: number; // tokens used so far (input + output); the estimated cost comes separately from the hub (`usage.report`, ADR-0033)
  reportedBy?: 'agent' | 'screen'; // where the state came from, shown by "why?"
  branch?: string; // the workspace's branch, when it has one
  terminal?: boolean; // false for a chat agent: it has no terminal, only prompts
  projectId?: string;
  shared?: boolean;
  git?: boolean;
  project?: string; // the project's folder name, to group agents by project
  workspaceRef?: { node: string; id: string; directory?: boolean }; // where to ask the node about this workspace (`git.diff`)
  // ADR-0064 decision 3: the folder and branch exactly as the machine reported them (never a display form), to find this agent's own
  // workspace in the machine's clean-up listing by exact match.
  worktree?: { path: string; branch: string };
  filesChanged?: number; // files with uncommitted changes in the agent's workspace
  changesMark?: string; // moves when the lines of those files or the last commit do, also while their number stays (never shown)
  // ADR-0173 (t-5974 step 3): of those, the files no lease covers that the shared folder has held past its machine's threshold, and its
  // commits not pushed that long (`WorkspaceHeldChanged`, the latest this window saw); absent when it holds nothing.
  heldTooLong?: { files: number; commits: number; filesSinceMs?: number; commitsSinceMs?: number };
  closed?: boolean; // its process is gone; the list keeps it until the user clears it
  /** t-13780: an ended agent the window cannot tell as terminal or chat (`terminal` is then true: its history, never an empty chat). */
  surfaceUnknown?: true;
  /** t-13780: ended, and its terminal was not open on this page (after a reload): its history is read, there is nothing to attach to. */
  terminalEnded?: true;
  exitCode?: number;
  runId?: Uint8Array; // From the machine, for commands tied to this live run.
  firstRunId?: string; // ADR-0155: the run of its first start in its node's ledger (hex), owner's window only; with the id, which agent it is
  startedMs?: number;
  endedMs?: number;
  session?: SessionModel; // ADR-0058, for agents whose adapter reported it
  resources?: import('./net/agentResources').AgentResourcesV; // ADR-0197: what it uses on its machine, while it runs and its node measures
  background?: true; // t-19505: it is idle, and programs it started still compute
  life?: import('./net/agentLife').LifeV; // t-13513: when this window last heard a sign of work from it
  jobs?: { running: number; waiting: number }; // ADR-0197 (t-12005): its jobs running and waiting on its machine, while it runs; none: no such job
  helpers?: number; // ADR-0197 section 3 (t-12691): the agents it started that run now; none: no such agent
  parentId?: string; // ADR-0057: the agent that started this one (hub-wide key)
  skipsPermissions?: boolean; // ADR-0059: started with an option that lets it act without asking (the "does not ask" badge)
  resumePermissionReason?: ResumePermissionReason;
  confinement?: 'off' | 'worktree' | 'worktree-offline'; // t-577: how its run is confined, when its machine said
  leavesOpen?: import('./net/view').LeavesOpen; // t-10728: what its machine says that confinement leaves open there; none: nothing said
  confinementOnRestart?: 'off' | 'worktree' | 'worktree-offline'; // t-577: the level a new start would get now, when it differs
  kept?: boolean; // ADR-0202 decision 3: whether its run goes on when its machine's Agora restarts, while it runs and its machine said
  account?: string; // ADR-0134 decision 4 (M3.10): the machine's account its run started with (an opaque id), owner's window only
  launchSettings?: [string, string][]; // ADR-0123: the launch settings it was started with, as its machine applied them (t-4126: Restart…)
  model?: string; // ADR-0123: the model it runs on (`modelAndEffort`), empty when not known; the agent's own words
  effort?: string; // ADR-0123: its reasoning effort, empty when not known
  provider?: string; // ADR-0123: the provider id (`anthropic`, …) from its kind's manifest, else from a `provider/model` model id; empty when not known
  // ADR-0147 Amendment A: the Team chat messages waiting unread for it, as its machine counts them (`AgentSnapshot.unread_messages`,
  // `AgentUnreadChanged`), and since when the oldest of them waits (ms since epoch); unset or 0: none. A count only, never who or what.
  unreadMessages?: number;
  unreadWakeOutcome?: 1 | 2; // UnreadWakeOutcome: started or accepted and waiting.
  unreadWakeReason?: number; // UnreadWakeReason (1 to 5), or UnreadBox + 5 (t-14604); omitted when unknown.
  unreadSinceMs?: number;
  // ADR-0147 Amendment B: an opaque key for each of the newest unread items (at most 64), the same for every copy of one post on any
  // machine, so Team chat's total counts a post once (`teamUnread`); none from a node without `mesh.unread_keys.v1`.
  unreadKeys?: readonly string[];
  // ADR-0175 decision 6 (t-6332 slice C): how mail reaches it while it runs, as its machine says it (`net/view.ts` `reachOf`): `none`
  // shows "Can't receive mail" (`NoMailChip`), with why (`no_mesh_tool`, ...).
  meshReach?: { reach: string; reason: string };
  // ADR-0161: what it is doing now, in one line, while it runs and works (net/activity.ts): the agent's own path, tool or step.
  activity?: ActivityV;
  // ADR-0161 Amendment A: steps done of all in the plan it reported this turn, while it runs and works. Absent: it reported none.
  plan?: PlanCount;
  sharedItems?: string[]; // ADR-0122 decision 7: the names of the shared items (Settings → Shared with agents) it was started with
  notGivenItems?: { name: string; code: string }[]; // ADR-0122 Amendment B decision 7: the shared items its machine did not give it, and why (its code)
  alwaysAllowed?: string[]; // ADR-0101: the actions of the "always" answers it holds (the "Asks less" chip), newest last
  runsInside?: { kind: string; name: string }; // ADR-0094: the agent a person runs by hand in this Shell (its kind and display name), while it runs
  // ADR-0094: the agent's own kind (`shell`) while another agent runs inside it; `kind` and `name` then show that agent, so the Shell is
  // listed, tabbed and drawn as Claude Code while Claude Code runs in it. What the agent can do (take a task, ...) follows this one.
  hostKind?: string;
  parentName?: string;
  // ADR-0060: it was running when its machine stopped. `resumable`: it can continue its own conversation (Resume); otherwise only Start
  // again (a new session in the same folder).
  // `stillRunning`: its process from before the restart still runs; it must be stopped before it can be resumed.
  // `chatResume`: its kind runs as a chat agent (ACP, or an adapter process), whose Resume continues the conversation only when the
  // agent can load it; a terminal kind with a resume command always continues it. Unset when this window does not know the kind.
  // `kept`: what keeps it runs on too, so its machine takes it up at its next start.
  interrupted?: { resumable: boolean; stillRunning?: boolean; kept?: boolean; chatResume?: boolean; reasonKey?: string };
  // ADR-0060 Amendment C: it ended (a person stopped it, or it ended by itself) and its machine still keeps it: Resume brings it back
  // under the same name in the same folder, continuing its own conversation when `resumable` (otherwise the machine offers no Resume).
  restartable?: { resumable: boolean };
  // ADR-0210: a pause of its machine or project stopped it, and it comes back with Resume all, a Resume of its own, or by itself.
  paused?: boolean;
}

// ADR-0060: what to do with an interrupted agent: continue its conversation, start a new one in its folder, or stop its process that
// outlived the restart.
export type ResumeAction = 'resume' | 'again' | 'stop';

// ADR-0057: each helper right after the agent that started it, with how deep it sits. A helper whose parent is not in `list` stays in
// its place at depth 0.
export function helperTree<T extends { id: string; parentId?: string }>(list: readonly T[], joins: (child: T, parent: T) => boolean = () => true): { agent: T; depth: number }[] {
  const out: { agent: T; depth: number }[] = [];
  const agents = new Map(list.map(a => [a.id, a]));
  const children = new Map<string, T[]>();
  const parents = new Map<string, string>();
  for (const a of agents.values()) {
    const parent = a.parentId ? agents.get(a.parentId) : undefined;
    if (!parent || !joins(a, parent)) continue;
    parents.set(a.id, parent.id);
    const siblings = children.get(parent.id);
    if (siblings) siblings.push(a); else children.set(parent.id, [a]);
  }
  const seen = new Set<string>();
  const add = (root: T) => {
    const stack = [{ agent: root, depth: 0 }];
    while (stack.length) {
      const row = stack.pop()!; // The length guard above makes pop infallible.
      if (seen.has(row.agent.id)) continue;
      seen.add(row.agent.id);
      out.push(row);
      const next = children.get(row.agent.id) ?? [];
      for (let i = next.length - 1; i >= 0; i--) stack.push({ agent: next[i]!, depth: row.depth + 1 });
    }
  };
  for (const a of agents.values()) if (!parents.has(a.id)) add(a);
  // A malformed cycle has no root. Break it at its first member, keeping every member once.
  for (const a of agents.values()) if (!seen.has(a.id)) add(a);
  return out;
}

// Protocol AgentState (schema/agora/v1/common.proto) → what the user sees.
export function uiState(s: number | undefined): UiState {
  switch (s) {
    case 1: return 'working';
    case 2: return 'needs-you';
    case 3: return 'idle';
    case 4: return 'finished';
    default: return 'unknown';
  }
}

// What the node reports as an agent's exit code (crates/agora-node/src/daemon/mod.rs, `AgentExited`):
//   0 or more     the program's own exit status;
//   -N            the program died of signal N (the node sends SIGTERM, SIGKILL and SIGHUP itself when it stops or restarts agents);
//   -1            it ended and neither a status nor a signal was known;
//   i32::MIN      stopped on request, or never known (the node re-announcing an agent it only remembers).
// On Windows the code is `GetExitCodeProcess` (a u32) cast to i32 (crates/agora-platform/src/conpty.rs): a crash is an NTSTATUS error,
// 0xC0000005 (access violation), 0xC0000409 (stack buffer overrun), 0xE06D7363 (an unhandled C++ exception) and so on, which arrives
// as a large negative number. The node's own kill there is `TerminateProcess(.., 1)`, but a stop requested through the node goes through
// the supervisor's stop path and is reported as i32::MIN, never as 1.
export const EXIT_UNKNOWN = -2147483648;
// Signals that mean the program itself crashed: illegal instruction, abort, bus error, arithmetic error, segmentation fault.
const CRASH_SIGNALS = new Set([4, 6, 7, 8, 11]);

// A closed agent that genuinely failed: its program exited with a non-zero status, or crashed. A stop (i32::MIN), a signal the node
// sends itself, an unknown status and an agent interrupted with its machine are not failures. Interim (no state token for it yet): it
// is drawn with a neutral cross and the words "Ended with an error", never as finished.
// The kind an agent's avatar takes its letter from: what the node reported, else the first part of its generated name ("claude · amber").
export const agentKind = (a: { kind?: string; name: string }): string => a.kind || a.name.split(' · ')[0] || '?';

/** ADR-0060: an agent its machine's restart interrupted: listed apart, under its machine, with Resume or Start again (the wide window's
 *  Explorer and, since t-14016, the phone's Home through this same test). */
export const interruptedNow = (a: { closed?: boolean; interrupted?: unknown }): boolean => !!a.closed && !!a.interrupted;

export function endedWithError(a: { closed?: boolean; exitCode?: number; interrupted?: unknown; paused?: boolean }): boolean {
  if (!a.closed || a.interrupted || a.paused || a.exitCode === undefined) return false;
  const code = a.exitCode;
  return code > 0 || CRASH_SIGNALS.has(-code) || isWindowsCrash(code);
}

// An NTSTATUS error or an exception code as a Windows process exit status: 0xC0000000 to 0xEFFFFFFF, i.e. -0x40000000 to -0x10000001 as an
// i32. That leaves out i32::MIN (0x80000000, a stop) and the small negatives -1 to -N (0xFFFFFFxx, which on Unix are signals and "unknown").
// One value in the range is a normal ending and not a failure: STATUS_CONTROL_C_EXIT (0xC000013A), what a program that was interrupted
// with Ctrl+C, or whose console was closed, exits with.
const STATUS_CONTROL_C_EXIT = -1073741510;
export const isWindowsCrash = (code: number): boolean => code >= -0x40000000 && code <= -0x10000001 && code !== STATUS_CONTROL_C_EXIT;

// The exit status worth showing: only a program's own non-zero status.
export const shownExitCode = (a: { exitCode?: number }): number | undefined => (a.exitCode !== undefined && a.exitCode > 0 ? a.exitCode : undefined);

// A machine's name, and its id as well only where two machines share that name (the id tells them apart, so it is shown when it is
// needed and not otherwise). `others` is every machine in the list, this one included.
export function sharesName(m: { id: string; name: string }, others: Iterable<{ id: string; name: string }>): boolean {
  for (const o of others) if (o.id !== m.id && o.name === m.name) return true;
  return false;
}

// The attention strip lists everything that needs the user.
export function needsAttention(agents: readonly AgentTileModel[]): AgentTileModel[] {
  return agents.filter((a) => a.state === 'needs-you');
}

// Most urgent first: needs you, working, idle, finished, unknown; stable inside a group.
const ORDER: Record<UiState, number> = { 'needs-you': 0, working: 1, idle: 2, finished: 3, unknown: 4 };
export function sortFleet(agents: readonly AgentTileModel[]): AgentTileModel[] {
  return agents
    .map((a, i) => [a, i] as const)
    .sort(([a, i], [b, j]) => ORDER[a.state] - ORDER[b.state] || i - j)
    .map(([a]) => a);
}

// Attention flow ("next that needs me"): oldest waiting first, then the one after `currentId` in that order, so
// repeated presses cycle through everything that needs the user. `undefined` when nothing needs them.
export function nextNeedingMe(agents: readonly AgentTileModel[], currentId?: string): AgentTileModel | undefined {
  const waiting = needsAttention(agents)
    .map((a, i) => [a, i] as const)
    .sort(([a, i], [b, j]) => (a.since ?? Infinity) - (b.since ?? Infinity) || i - j)
    .map(([a]) => a);
  if (waiting.length === 0) return undefined;
  const at = waiting.findIndex((a) => a.id === currentId);
  return waiting[(at + 1) % waiting.length];
}

// Demo models may omit identity; every wire-backed agent has it.
export const machineKey = (agent: AgentTileModel): string => agent.machineId ?? agent.workspaceRef?.node ?? agent.machine;
