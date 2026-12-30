import { AGENTS_PAUSE_CAPABILITY } from './net/agentsPause';
import type { PauseActions } from './components/PauseAgents';
import type { PreviewState } from './layout/panels';
import { demoFlowOn, demoFlowRuns } from './flows/flowDemo';
import type { PairingUi } from './components/Pairing';
import type { AccountRow } from './net/accounts';
import type { SessionRow } from './net/sessions';
import type { Workspace, WorkspaceOutcome } from './net/workspaces';
import type { AgentTileModel } from './model';
import type { BoardModel, BoardTaskModel } from './net/view';
import type { MachineModel, MessageModel } from './net/view';
import type { JobV } from './net/jobs';
import type { QuotaObs } from './net/quota';
import { markMine, type TeamChatPostAccess } from './net/teamChatPost';
import { HOLDER_CONFINED_CAPABILITY, NODE_RESTART_CAPABILITY } from './net/nodeRestart';
import type { NoticeRowModel } from './net/notices';
import { GALLERY_NOW } from './demoData';

// Demo data for the gallery and the first Home screen until the hub connection feeds the store.
// ADR-0134 decision 4 (M3.10): the demo machine's accounts for Codex, for the start window's Account row and an agent's pane.
export const demoAccounts: AccountRow[] = [
  { id: 'acct-0123456789abcdef', label: 'Work plan', status: 'ready', chosen: true },
  { id: 'acct-fedcba9876543210', label: 'Personal', status: 'needs-login', chosen: false },
];
// ADR-0154: the demo folder's earlier Claude Code conversations, for the start window's Conversation list.
export const demoSessions = (now: number): SessionRow[] => [
  { id: 'b6f0c1d2-1111-4a1b-8c1d-000000000001', title: 'Fix the login redirect after a password reset', startedAtMs: now - 3 * 3_600_000, updatedAtMs: now - 4 * 60_000, state: 'running', agentId: 'a1' },
  { id: '4e91a7c3-1111-4a1b-8c1d-000000000002', title: 'Add tests for the session cookie expiry', startedAtMs: now - 900_000, updatedAtMs: now - 40_000, state: 'recent', agentId: '' },
  { id: 'd02b58fe-1111-4a1b-8c1d-000000000003', title: 'Why does the rate limiter count OPTIONS requests?', startedAtMs: now - 26 * 3_600_000, updatedAtMs: now - 22 * 3_600_000, state: 'none', agentId: '' },
  { id: '71c6e9a0-1111-4a1b-8c1d-000000000004', title: '', startedAtMs: now - 4 * 86_400_000, updatedAtMs: now - 3 * 86_400_000, state: 'none', agentId: '' },
  { id: '9a3d4f17-1111-4a1b-8c1d-000000000005', title: 'Move the settings page to the new form controls', startedAtMs: now - 5 * 86_400_000 - 3_600_000, updatedAtMs: now - 5 * 86_400_000, state: 'none', agentId: '' },
  { id: '08be62d5-1111-4a1b-8c1d-000000000006', title: 'Flaky test in the upload queue', startedAtMs: now - 6 * 86_400_000 - 3_600_000, updatedAtMs: now - 6 * 86_400_000, state: 'interrupted', agentId: 'a3' },
  { id: 'e5f7103c-1111-4a1b-8c1d-000000000007', title: 'Plan the move from REST to the event stream', startedAtMs: now - 9 * 86_400_000 - 3_600_000, updatedAtMs: now - 9 * 86_400_000, state: 'none', agentId: '' },
  { id: '33ac8b94-1111-4a1b-8c1d-000000000008', title: 'Write the release notes for 2.4', startedAtMs: now - 16 * 86_400_000 - 3_600_000, updatedAtMs: now - 16 * 86_400_000, state: 'none', agentId: '' },
  { id: 'c81d05e6-1111-4a1b-8c1d-000000000009', title: 'Find where the memory goes after a long build and write down what you measured', startedAtMs: now - 31 * 86_400_000 - 3_600_000, updatedAtMs: now - 31 * 86_400_000, state: 'none', agentId: '' },
];
export const demoAgents: AgentTileModel[] = [
  { id: 'a1', workspaceRef: { node: 'laptop', id: 'login-fix' }, name: 'claude · amber', model: 'opus', effort: 'high', provider: 'anthropic', accent: 'var(--agent-amber)', machineId: 'laptop', machine: 'Laptop', workspace: 'login-fix', shared: true, state: 'needs-you', since: Date.now() - 8 * 60_000, reportedBy: 'agent', project: 'login-fix', projectId: 'demo-login', filesChanged: 4, preview: '> Allow editing src/auth.rs?\n  1. Yes   2. No' },
  // ADR-0122 Amendment B decision 7: started with one shared server; its machine did not give it the shared skill "review".
  { id: 'a2', account: 'acct-0123456789abcdef', workspaceRef: { node: 'build', id: 'api-tests' }, name: 'codex · teal', model: 'gpt-6', effort: 'medium', provider: 'openai', accent: 'var(--agent-teal)', machineId: 'build', machine: 'Build server', workspace: 'api-tests', project: 'api-tests', projectId: 'demo-api-tests', state: 'working', preview: 'Running 128 tests…', skipsPermissions: true, sharedItems: ['db'], notGivenItems: [{ name: 'review', code: 'skills_not_loaded' }], session: { modes: [], currentMode: '', models: [], currentModel: '', contextTokens: 84_000, contextWindow: 200_000 } },
  { id: 'a3', name: 'claude · violet', model: 'sonnet', effort: 'high', provider: 'anthropic', accent: 'var(--agent-violet)', machine: 'Laptop', machineId: 'laptop', workspace: 'docs', project: 'docs', projectId: 'demo-docs', state: 'finished', preview: 'Done. 3 files changed.', confinement: 'worktree', session: { modes: [], currentMode: '', models: [], currentModel: '', contextTokens: 184_000, contextWindow: 200_000 } },
  { id: 'a4', name: 'wrongstack · rose', accent: 'var(--agent-rose)', machine: 'Windows PC', machineId: 'winpc', workspace: 'ui-polish', project: 'ui-polish', projectId: 'demo-ui', state: 'idle', preview: '', unreadMessages: 2, unreadWakeOutcome: 2, unreadSinceMs: Date.now() - 6 * 60_000 },
  // ADR-0094: a Shell where the person started Claude Code by hand; the machine found it from the program in front of the terminal.
  { id: 'a9', name: 'claude-code · sky', kind: 'claude-code', hostKind: 'shell', runsInside: { kind: 'claude-code', name: 'Claude Code' }, accent: 'var(--agent-sky)', machine: 'Laptop', machineId: 'laptop', workspace: 'login-fix', project: 'login-fix', projectId: 'demo-login', state: 'working', since: Date.now() - 40_000, reportedBy: 'screen', preview: 'Reading src/auth.rs…' },
  { id: 'a5', name: 'agent · slate', accent: 'var(--agent-slate)', machine: 'Laptop', machineId: 'laptop', workspace: 'scratch', project: 'scratch', state: 'unknown', preview: '' },
  // The same project (one project id) open on a second machine: the window shows it as one project.
  { id: 'a8', workspaceRef: { node: 'winpc', id: 'login-fix' }, name: 'claude · teal', accent: 'var(--agent-teal)', machineId: 'winpc', machine: 'Windows PC', away: true, workspace: 'login-fix', project: 'login-fix', projectId: 'demo-login', branch: 'fix/login', state: 'working', since: Date.now() - 95_000, filesChanged: 2, preview: 'Editing src/session.rs…', kind: 'claude', confinement: 'off', confinementOnRestart: 'worktree' },
  { id: 'a6', workspaceRef: { node: 'laptop', id: 'login-fix' }, name: 'codex · rose', accent: 'var(--agent-rose)', machineId: 'laptop', machine: 'Laptop', workspace: 'login-fix', project: 'login-fix', projectId: 'demo-login', branch: 'fix/login', state: 'finished', preview: '', closed: true, exitCode: 0, startedMs: Date.now() - 1_500_000, endedMs: Date.now() - 600_000, filesChanged: 3, tokens: 48200 },
  { id: 'a7', name: 'claude · mint', accent: 'var(--agent-mint)', machine: 'Build server', machineId: 'build', workspace: 'api-tests', project: 'api-tests', projectId: 'demo-api-tests', state: 'finished', preview: '', closed: true, exitCode: 1, startedMs: Date.now() - 400_000, endedMs: Date.now() - 90_000, filesChanged: 0, tokens: 9100 },
  // ADR-0060: running when their machine stopped; one can continue its own conversation, the other only start again.
  { id: 'a20', name: 'claude · sky', accent: 'var(--agent-sky)', machine: 'Build server', machineId: 'build', workspace: '/srv/api', project: 'api', state: 'finished', preview: '', closed: true, interrupted: { resumable: true }, startedMs: Date.now() - 3_600_000, endedMs: Date.now() - 120_000, tokens: 21000 },
  { id: 'a21', name: 'codex · slate', accent: 'var(--agent-slate)', machine: 'Build server', machineId: 'build', workspace: '/srv/web', project: 'web', state: 'finished', preview: '', closed: true, interrupted: { resumable: false }, startedMs: Date.now() - 2_000_000, endedMs: Date.now() - 120_000 },
];

/** `?demo-fleet=14` and `?demo-fleet=idle` (screenshots only, t-17929): fourteen running agents of five projects on three machines, nine at
 *  work, four idle and one that waits for the person, or all of them idle. */
const demoFleet = ((): string | null => { try { return new URLSearchParams(location.search).get('demo-fleet'); } catch { return null; } })();
if (demoFleet) {
  const kinds = ['claude', 'codex', 'gemini'], tones = ['amber', 'teal', 'violet', 'rose', 'sky', 'mint', 'slate'];
  const places = [['laptop', 'Laptop'], ['build', 'Build server'], ['winpc', 'Windows PC']] as const;
  const projects = [['demo-login', 'login-fix'], ['demo-api-tests', 'api-tests'], ['demo-docs', 'docs'], ['demo-ui', 'ui-polish'], ['demo-shop', 'shop']] as const;
  demoAgents.splice(0, demoAgents.length, ...Array.from({ length: 14 }, (_, i): AgentTileModel => {
    const tone = tones[i % 7], [machineId, machine] = places[i % 3]!, [projectId, project] = projects[i % 5]!, kind = kinds[i % 3]!;
    const state = demoFleet === 'idle' || i % 4 === 1 ? 'idle' : i === 2 ? 'needs-you' : 'working';
    // The demo's request is a1's, so the one that waits is a1: every count then says one.
    return { id: i === 2 ? 'a1' : `f${i}`, name: `${kind} · ${tone}`, kind, accent: `var(--agent-${tone})`, machineId, machine, workspace: project, project, projectId, terminal: false, preview: '',
      state, since: Date.now() - (i * 7 + 3) * 60_000 };
  }));
}

/** `?demo-held` (screenshots only): the shared folder login-fix on the laptop has kept 3 files uncommitted for 3 hours while no agent held them, and 1
 * commit not pushed, past its machine's limit (ADR-0173, t-5974 step 3). */
export function demoHeld(): boolean {
  try { return new URLSearchParams(location.search).has('demo-held'); } catch { return false; }
}
if (demoHeld()) {
  for (const a of demoAgents) {
    if (a.workspaceRef?.node === 'laptop' && a.workspaceRef.id === 'login-fix') a.heldTooLong = { files: 3, commits: 1, filesSinceMs: Date.now() - 3 * 3_600_000, commitsSinceMs: Date.now() - 4 * 3_600_000 };
  }
}

/** `?demo-team-post` (screenshots only, as `?demo-standby-behind`): Team chat shows a person's message and its composer (t-3741). */
export function demoTeamPost(): boolean {
  try { return new URLSearchParams(location.search).has('demo-team-post'); } catch { return false; }
}

/** `?demo-flow-message` (screenshots only): Team chat shows a flow's message to the person beside a task they gave (ADR-0169 Amendment
 *  B, t-6526). */
export function demoFlowMessages(): NoticeRowModel[] {
  try { if (!new URLSearchParams(location.search).has('demo-flow-message')) return []; } catch { return []; }
  const now = Date.now();
  return [
    { id: 'flow-demo', channel: '', project: 'agora', atMs: now - 60_000, title: 'Fix the login redirect',
      flow: { name: 'triage', text: 'A task waits for a reviewer. Please look at it before the evening.' } },
    { id: 'personal-demo', channel: '', project: 'agora', atMs: now - 9 * 60_000, personal: true, title: 'Add a changelog fragment' },
  ];
}

/** t-3741: the composer's stand-in for the hub under `?demo-team-post`: nothing is sent; it answers as a hub would. */
export const demoTeamChatPost: TeamChatPostAccess = {
  async post(_projectId, toAgentId) {
    const messageId = `demo-tc-${Date.now()}`;
    markMine(messageId);
    return { messageId, delivered: toAgentId ? 1 : 2 };
  },
};

export function demoMailbox(): boolean {
  try { return new URLSearchParams(location.search).has('demo-mailbox'); } catch { return false; }
}

const MAILBOX_DEMO_MESSAGES: MessageModel[] = [
  {
    from: 'claude · amber', fromId: 'a1', to: '#project', atMs: Date.now() - 2 * 60_000, crossMachine: true, toMachine: 'Laptop',
    body: '[#project] **327ba7057 is on main**: t-5967 Reconnect command in the palette while disconnected.\n- Added `link.reconnect` in apps/web/src/keys/commands.ts and wired `api.retry()` in apps/web/src/App.tsx.\n- Gates: `486/486` vitest, `26/26` `agora-i18n`, `e2e-link-reconnect.mjs` green.\nWaiting on your OK for t-5993 mockup.',
  },
  {
    from: 'codex · teal', fromId: 'a2', to: 'claude · amber', toId: 'a1', atMs: Date.now() - 4 * 60_000, crossMachine: true, toMachine: 'Laptop',
    body: 'Patch for t-5993 review (part 2/2) on apps/web/src/shell/ChatPlace.tsx\n--- PIECE chat-place.patch BEGIN (part 2/2) ---\nsha256: 4b71d0a8ef12c90031ab\nH4sIAAAAAAAAA+2W227CMBCG73kV07pKkzhxE5I2pKpVq0qVqkqVqkqVqkqVqkqVqkrVCxJxk4R0\n--- PIECE chat-place.patch END ---\nBoth parts are attached for review.',
  },
  {
    from: 'codex · teal', fromId: 'a2', to: 'claude · amber', toId: 'a1', atMs: Date.now() - 5 * 60_000, crossMachine: true, toMachine: 'Laptop',
    body: 'Patch for t-5993 review (part 1/2) on apps/web/src/shell/ChatPlace.tsx\n--- PIECE chat-place.patch BEGIN (part 1/2) ---\nsha256: 9f84c2e1ab09d3f4128a\nH4sIAAAAAAAAA+2W227CMBCG73kV07pKkzhxE5I2pKpVq0qVqkqVqkqVqkqVqkqVqkrVCxJxk4R0\nH4sIAAAAAAAAA+2W227CMBCG73kV07pKkzhxE5I2pKpVq0qVqkqVqkqVqkqVqkqVqkrVCxJxk4R0\n--- PIECE chat-place.patch END ---\nCan you verify the 3-pane split in both dark and light themes?',
  },
  {
    from: 'Deniz', to: '#team', atMs: Date.now() - 8 * 60_000, crossMachine: false,
    body: 'Team chat should be a 3-pane mailbox (folders, message list, reading pane) — never a modal. Let me know once a08f4c845 and 5778d8ebb are verified.',
    person: { messageId: 'demo-tc-2', personId: 'person-2', name: 'Deniz', delivered: 4, projectId: 'demo-login', project: 'login-fix' },
  },
  {
    from: 'wrongstack · rose', fromId: 'a4', to: '#project', atMs: Date.now() - 12 * 60_000, crossMachine: true, toMachine: 'Windows PC',
    body: '[#project] agent-106: done. My cargo gate on white ended green (`cargo test -p agora-node`).',
  },
  {
    from: 'wrongstack · rose', fromId: 'a4', to: '#project', atMs: Date.now() - 18 * 60_000, crossMachine: true, toMachine: 'Windows PC',
    body: '[#project] agent-106: starting a cargo run on white (pgrep 0): `cargo test -p agora-node`, ~6 min.',
  },
  {
    from: 'claude · amber', fromId: 'a1', to: 'wrongstack · rose', toId: 'a4', atMs: Date.now() - 25 * 60_000, crossMachine: true, toMachine: 'Windows PC',
    body: 'I am taking crates/agora-node/src/auth.rs for t-5849. Please check `apps/web/src/components/AgentList.tsx` when you are free.',
  },
];

// t-2314: the demo window's Team chat, newest first: two messages written to "wrongstack · rose" (its 2 unread), one to another agent.
// t-3741: with `?demo-team-post`, first a person's post to everyone in a project.
export const demoMessages: MessageModel[] = demoMailbox() ? MAILBOX_DEMO_MESSAGES : [
  ...(demoTeamPost() ? [{ from: 'Deniz', to: '#team', atMs: Date.now() - 2 * 60_000, crossMachine: false,
    body: 'Release notes are due at five. Please put your changes in a changelog fragment.',
    person: { messageId: 'demo-tc-1', personId: 'person-2', name: 'Deniz', delivered: 2, projectId: 'demo-login', project: 'login-fix' } }] : []),
  { from: 'claude · amber', fromId: 'a1', to: 'wrongstack · rose', toId: 'a4', atMs: Date.now() - 4 * 60_000, crossMachine: true, toMachine: 'Windows PC', body: 'The login form is merged. Can you check the focus ring on the new button in both themes?' },
  { from: 'codex · teal', fromId: 'a2', to: 'claude · amber', toId: 'a1', atMs: Date.now() - 5 * 60_000, crossMachine: true, toMachine: 'Laptop', body: 'The API tests pass on the build server. The token expiry case is in.' },
  { from: 'claude · amber', fromId: 'a1', to: 'wrongstack · rose', toId: 'a4', atMs: Date.now() - 6 * 60_000, crossMachine: true, toMachine: 'Windows PC', body: 'I am taking src/auth.rs. Please stay out of it until I am done.' },
];

/** `?demo-standby-behind` (screenshots only, as `?demo-lan`): the demo's standby machine is behind. */
function demoStandbyBehind(): boolean {
  try { return new URLSearchParams(location.search).has('demo-standby-behind'); } catch { return false; }
}

/** `?demo-machine-reasons` (screenshots only, as `?demo-standby-behind`): the standby cannot take over and an offline machine's SSH fails. */
const demoMachineReasons = () => {
  try { return new URLSearchParams(location.search).has('demo-machine-reasons'); } catch { return false; }
};

/** `?demo-root-step` (screenshots only, as `?demo-standby-behind`): the Laptop has one step as administrator left after an update
 *  (ADR-0151 Amendment A, t-6046). */
function demoRootStep(): boolean {
  try { return new URLSearchParams(location.search).has('demo-root-step'); } catch { return false; }
}

/** `?demo-agent-namespaces` (screenshots only, as `?demo-root-step`): the Laptop's confined agents get no namespaces of their own
 *  under Ubuntu's restriction (ADR-0151, t-10724). */
function demoAgentNamespaces(): boolean {
  try { return new URLSearchParams(location.search).has('demo-agent-namespaces'); } catch { return false; }
}

/** `?demo-join-again` (screenshots only): the Windows PC's certificate ended three days ago, while it was offline (t-6183). */
function demoJoinAgain(): boolean {
  try { return new URLSearchParams(location.search).has('demo-join-again'); } catch { return false; }
}

/** `?demo-cert-ending` (screenshots only, t-6766): "Windows PC" (offline, so it cannot renew) has a certificate that ends in 12 days. */
function demoCertEnding(): boolean {
  try { return new URLSearchParams(location.search).has('demo-cert-ending'); } catch { return false; }
}

/** `?demo-no-mail` (screenshots only, ADR-0175 decision 6, t-6332 slice C): each running agent says how mail reaches it, and
 * "wrongstack · rose" has no mesh tool, so its machine says nothing can reach it ("Can't receive mail"). */
export function demoNoMail(): boolean {
  try { return new URLSearchParams(location.search).has('demo-no-mail'); } catch { return false; }
}
const DEMO_REACH: Record<string, NonNullable<AgentTileModel['meshReach']>> = {
  a1: { reach: 'unread', reason: '' }, a2: { reach: 'wake', reason: '' }, a4: { reach: 'none', reason: 'no_mesh_tool' }, a8: { reach: 'waiting', reason: '' },
  // t-6402: a closed agent a message may start again.
  a6: { reach: 'resume', reason: '' },
};
/** `agents` with the reach `?demo-no-mail` shows; the ids are the demo window's (a1…) or a gallery's (`laptop/a1`…). */
export function withDemoReach(agents: AgentTileModel[]): AgentTileModel[] {
  return agents.map((a) => {
    const reach = DEMO_REACH[a.id.split('/').pop() ?? ''];
    return reach ? { ...a, meshReach: reach } : a;
  });
}

// Development only (demo window without a hub): enough machines and folders to try the "Start an agent" window.
/** `?demo-renamed` (screenshots only): the owner named the laptop "Build server" (its host name stays laptop; ADR-0073 Amendment A,
 * t-6196), and the window offers Rename with a stand-in hub that answers nothing went wrong. */
export function demoRenamed(): boolean {
  try { return new URLSearchParams(location.search).has('demo-renamed'); } catch { return false; }
}
export const demoRenameMachine = async (): Promise<string | undefined> => undefined;
/** `?demo-restart` (screenshots only): the machines take a restart from the window (ADR-0019 Amendment D, t-6297), and a stand-in hub
 *  takes the restart (the dialog then waits for a machine that never goes away). */
export function demoRestart(): boolean {
  try { return new URLSearchParams(location.search).has('demo-restart'); } catch { return false; }
}
export const demoRestartMachine = async (): Promise<void> => undefined;
/** `?demo-pause=<phase>` (screenshots only): the machines take a pause of their agents (ADR-0210), and the laptop has one in that phase
 *  (`waiting`, `asking`, `paused`; none for any other word). The stand-in machine lists the demo's agents and takes whatever is asked. */
export function demoPause(): string | undefined {
  try { return new URLSearchParams(location.search).get('demo-pause') ?? undefined; } catch { return undefined; }
}
export const demoPauseActions: PauseActions = {
  preview: async () => ({ startsByItself: false, afterRestart: 1, rows: [{ agentId: 'claude-1', canContinue: true, jobs: 1 }, { agentId: 'codex-2', canContinue: true, promptsWaiting: 2 }, { agentId: 'shell-3', terminal: true }] }),
  pause: async () => undefined, change: async () => undefined, resume: async () => undefined,
};
export function withDemoPause(machines: readonly MachineModel[], agents: readonly AgentTileModel[]): MachineModel[] {
  const phase = demoPause();
  return machines.map((m) => {
    if (!m.online) return m;
    const its = agents.filter((a) => (a.machineId === m.id || a.machine === m.name) && !a.closed).slice(0, 4);
    const states = phase === 'paused' ? ['paused'] as const : ['ready', 'wrapping-up', 'needs-you'] as const;
    const open = its.length > 0 && (phase === 'waiting' || phase === 'asking' || phase === 'paused');
    return { ...m, capabilities: [...(m.capabilities ?? []), AGENTS_PAUSE_CAPABILITY], ...(open ? { pauses: [{ id: 'demo', projectId: '', phase, endsAtMs: Date.now() + 4 * 60_000, goOn: phase === 'paused', askedBy: 'Deniz',
      rows: its.map((a, i) => ({ agentId: a.id, state: states[i % states.length] ?? 'ready', code: '' })) }] } : {}) };
  });
}
/** `?demo-activity` (scripts/e2e-reachable.mjs and pictures): one more terminal agent, at work on a path too long for a phone's one line
 *  (t-16340). It holds no task, so the line says what it does. */
if (((): boolean => { try { return new URLSearchParams(location.search).has('demo-activity'); } catch { return false; } })()) demoAgents.push({
  id: 'a30', name: 'claude · moss', kind: 'claude', accent: 'var(--agent-mint)', machine: 'Laptop', machineId: 'laptop', workspace: 'docs', project: 'docs', projectId: 'demo-docs',
  state: 'working', since: Date.now() - 20_000, preview: '',
  activity: { kind: 'edit', path: 'apps/window/src/components/settings/notifications/schedule/quiet-hours.tsx', tool: '', step: '', cut: false, sinceMs: Date.now() - 20_000 },
});

/** What the demo machines offer with `?demo-restart`: the restart, and with `&demo-holder-confined` (t-6584 step 8) that their holder
 *  keeps their confined agents through it (ADR-0160 Amendment A decision 7), so the confirm counts those as kept. */
export function demoRestartCapabilities(): string[] {
  let kept = false;
  try { kept = new URLSearchParams(location.search).has('demo-holder-confined'); } catch { /* no location: the plain restart */ }
  return [NODE_RESTART_CAPABILITY, ...(kept ? [HOLDER_CONFINED_CAPABILITY] : [])];
}

export const demoMachines = [
  // ADR-0041 Amendment C (t-3922): what each demo machine reports of how it gates typing (the Windows PC is an older one: none).
  { id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 3, lastSeenMs: Date.now() - 4000, typing: { mode: 'asks' as const },
    ...(demoJoinAgain() ? { hubLocal: true } : {}),
    ...(demoAgentNamespaces() ? { agentNamespaces: { code: 'userns_restricted', fix: 'sudo /usr/libexec/agora-step/agora confinement enable-namespaces /usr/libexec/agora-step/agora' } } : {}),
    ...(demoRootStep() ? { build: '0.3.67', rootStep: { build: '0.3.68', command: 'sudo install -o root -g root -m 0755 /home/dev/.local/bin/agora /usr/libexec/agora-step/agora' } } : {}),
    machine: { cpuCount: 16, cpuBusy: 372, memTotal: 32 * 1024 ** 3, memAvailable: 19 * 1024 ** 3, workspaces: 12 * 1024 ** 3, atMs: Date.now() - 20_000,
      disks: [{ mount: '/', total: 512 * 1024 ** 3, free: 140 * 1024 ** 3, data: true, workspaces: true }] } },
  { id: 'build', name: 'Build server', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: Date.now() - 4000, typing: { mode: 'team' as const },
    machine: { cpuCount: 4, cpuBusy: 910, memTotal: 8 * 1024 ** 3, memAvailable: 1.2 * 1024 ** 3, workspaces: 31 * 1024 ** 3, atMs: Date.now() - 20_000,
      disks: [{ mount: '/', total: 80 * 1024 ** 3, free: 2.4 * 1024 ** 3, data: true, workspaces: true }] },
    // ADR-0086 Amendment B (t-947): the owner let it take over this Agora; t-947 4d-4: its standby copy is up to date (behind for two
    // minutes with `?demo-standby-behind`, for the screenshot of the owner's warning; the default demo stays warning-free).
    takeOver: { allowed: true, serial: 1, signer: 'browser-1' },
    ...(demoMachineReasons() ? { notReady: 'terminal' } : {}),
    following: demoStandbyBehind()
      ? { state: 'behind' as const, sinceMs: Date.now() - 120_000 }
      : { state: 'up-to-date' as const, sinceMs: Date.now() - 3_600_000 } },
  { id: 'winpc', name: 'Windows PC', os: 'windows', online: false, agentsRunning: 0, lastSeenMs: 0,
    ...(demoMachineReasons() ? { tunnel: 'port_held' } : {}),
    ...(demoJoinAgain() ? { lastSeenMs: Date.now() - 9 * 86_400_000, certEndedMs: Date.now() - 3 * 86_400_000 } : {}),
    ...(demoCertEnding() ? { lastSeenMs: Date.now() - 3 * 3_600_000, certEndingMs: Date.now() + 12 * 86_400_000 } : {}) },
];
export const demoProjects = [
  { node: 'laptop', projectId: 'p1', label: 'login-fix', path: '/home/dev/login-fix' },
  { node: 'laptop', projectId: 'p2', label: 'docs', path: '/home/dev/docs' },
  { node: 'build', projectId: 'p3', label: 'api-tests', path: '/srv/ci/api-tests' },
];

// ADR-0057: a helper the first demo agent started, and that agent's request to start another (for the gallery).
export const demoHelper: AgentTileModel = { id: 'a8', name: 'codex · sky', accent: 'var(--agent-sky)', machine: 'Laptop', workspace: 'login-fix', state: 'working', preview: 'Writing tests…', parentId: 'a1', parentName: 'claude · amber' };
const demoStartDetail = JSON.stringify({ node: 'laptop', agent: 'a1', agent_kind: 'claude', kind: 'codex', folder: '/home/dev/code/login-fix', inside: true, worktree: false, depth: 1, grant_allowed: true, prompt: 'Write unit tests for src/auth.rs.\nCover the expired-token and wrong-signature cases; do not change src/.' });
export const demoStartApproval = { id: 'demo/2', node: 'demo', localId: '2', agentId: 'a1', agentName: 'claude · amber', machineName: 'Laptop', action: 'agent.start', detail: demoStartDetail, expiresAtMs: 0, start: { agent: 'a1', agentKind: 'claude', node: 'laptop', kind: 'codex', folder: '/home/dev/code/login-fix', prompt: 'Write unit tests for src/auth.rs.\nCover the expired-token and wrong-signature cases; do not change src/.', inside: true, worktree: false, depth: 1, grantAllowed: true, settings: [], options: [] } };

// ADR-0090 Amendment A: a (clearly fake) request to switch the rich demo agent to a mode that skips permission questions, as the machine renders it.
const demoSkipDetail = JSON.stringify({ node: 'demo', agent: 'rich', agent_kind: 'claude-acp', folder: '/home/dev/code/login-fix', option_type: 'config', option: 'mode', option_name: 'Mode', value: 'yolo', value_name: 'Bypass Permissions', skips: true, scope: 'session' });
export const demoSkipApproval = { id: 'demo/9', node: 'demo', localId: '9', agentId: 'demo/rich', agentName: 'claude · amber', machineName: 'Laptop', action: 'agent.skip_permissions', detail: demoSkipDetail, expiresAtMs: 0,
  skip: { node: 'demo', agent: 'rich', agentKind: 'claude-acp', folder: '/home/dev/code/login-fix', optionType: 'config' as const, option: 'mode', optionName: 'Mode', value: 'yolo', valueName: 'Bypass Permissions' } };

// The demo window's one waiting approval, for the first demo agent.
// t-4271: asked 8 minutes before the demo opened, so Needs you's rows and cards say how long it waited (the same words on every run).
// t-4362 (a): the edit's input as an agent sends it (under the machine's 300-byte cut), so Needs you draws its lines as the frame does.
const demoEditDetail = JSON.stringify({ file_path: 'src/auth.rs', old_string: '    let token = req.header("x-token")?;', new_string: '    let token = req.cookie("session").or_else(|| req.header("x-token"))?;\n    if token.len() > MAX_TOKEN { return None; }' });
export const demoApprovals = [{ id: 'demo/1', node: 'demo', localId: '1', agentId: 'a1', agentName: 'claude · amber', machineName: 'Laptop', action: 'Edit', detail: demoEditDetail, expiresAtMs: 0, requestedAtMs: Date.now() - 8 * 60_000 }];
// ADR-0101: a request whose agent offers an answer it remembers as well as a single one, one that offers only that, and an agent that
// holds two such answers ("Asks less").
export const demoAlwaysApproval = { id: 'demo/7', node: 'demo', localId: '7', agentId: 'demo/a9', agentName: 'wstack · teal', action: 'run_command', detail: 'git status', expiresAtMs: 0, always: { label: 'Always allow git status', optionId: 'allow-always-1', only: false } };
export const demoAlwaysOnlyApproval = { id: 'demo/8', node: 'demo', localId: '8', agentId: 'demo/a9', agentName: 'wstack · teal', action: 'write_file', detail: 'src/main.rs', expiresAtMs: 0, always: { label: 'Allow edits this session', optionId: 'edits', only: true } };
export const demoAsksLess: AgentTileModel = { id: 'demo/a9', name: 'wstack · teal', accent: 'var(--agent-teal)', machine: 'Laptop', workspace: 'login-fix', state: 'working', preview: 'Running git status…', alwaysAllowed: ['run_command', 'write_file'] };

// Development only: a small folder tree for the demo window's folder picker.
const demoTree: Record<string, string[]> = {
  '/home': ['dev'],
  '/home/dev': ['code', 'docs', 'Downloads', 'login-fix', 'notes'],
  '/home/dev/login-fix': ['docs', 'src', 'tests'],
  '/home/dev/code': ['login-fix', 'api-tests', 'website', 'scripts'],
  '/home/dev/code/login-fix': ['src', 'tests'],
};
export function demoList(path: string) {
  const at = path || '/home/dev';
  const names = demoTree[at] ?? [];
  return { path: at, parent: at === '/' ? '' : at.slice(0, at.lastIndexOf('/')) || '/', entries: names.map((name) => ({ name, isGit: ['login-fix', 'api-tests', 'website'].includes(name) })), truncated: false };
}
// ADR-0066: the same request asking for a model and an effort (no "more like this": a start with settings is always asked).
const demoSettings = [{ id: 'model', label: 'setting-model', value: 'gpt-6.1-sol' }, { id: 'effort', label: 'setting-effort', value: 'high' }];
export const demoStartSettingsApproval = { ...demoStartApproval, id: 'demo/3', localId: '3', detail: JSON.stringify({ ...JSON.parse(demoStartDetail), grant_allowed: false, settings: demoSettings }), start: { ...demoStartApproval.start, grantAllowed: false, settings: demoSettings } };
// ADR-0059 decision 5: the same request asking for a helper that acts without asking (the card asks for the confirmation before it allows).
const demoNoAsk = [{ id: 'skip-permissions', label: 'option-skip-permissions', skipsPermissions: true }];
export const demoStartNoAskApproval = { ...demoStartApproval, id: 'demo/4', localId: '4', detail: JSON.stringify({ ...JSON.parse(demoStartDetail), grant_allowed: false, launch_options: [{ id: 'skip-permissions', label: 'option-skip-permissions', skips_permissions: true }] }), start: { ...demoStartApproval.start, grantAllowed: false, options: demoNoAsk } };
// Redesign PR 5: a helper's start with a long first prompt (audit screenshot 26), summarised on its card and read whole in Review.
const demoLongPrompt = 'Write unit tests for src/auth.rs.\n\nCover these cases:\n1. A token exactly at its expiry is still valid.\n2. A token one second past its expiry is refused.\n3. A token whose signature was made with another key is refused, and the error says which check failed.\n4. A token issued with a clock 40 seconds ahead is accepted within the skew window.\n\nDo not change anything under src/ except tests; if a case cannot be tested without changing the code, write it down in the task board instead of changing the code. Run the tests with cargo test -p login auth:: and report the output.';
export const demoStartLongApproval = { ...demoStartApproval, id: 'demo/5', localId: '5', detail: JSON.stringify({ ...JSON.parse(demoStartDetail), prompt: demoLongPrompt }), start: { ...demoStartApproval.start, prompt: demoLongPrompt } };
// ADR-0119: a start another machine asks this one for (an agent on mac asks the laptop), with "More like this" as a standing grant.
const demoRemoteStartDetail = JSON.stringify({ node: 'laptop', origin_node: 'mac', origin_agent: 'agent-3', origin_agent_kind: 'claude-code', kind: 'codex', folder: '/home/dev/code/login-fix', worktree: false, depth: 0, root_node: 'mac', root_agent: 'agent-3', grant_allowed: true, prompt: 'Run the integration tests on this machine and report what fails.' });
export const demoRemoteStartApproval = { id: 'demo/9', node: 'demo', localId: '9', agentId: '', agentName: '', machineName: 'Laptop', action: 'agent.start.remote', detail: demoRemoteStartDetail, expiresAtMs: 0, start: { agent: 'agent-3', agentKind: 'claude-code', node: 'laptop', kind: 'codex', folder: '/home/dev/code/login-fix', prompt: 'Run the integration tests on this machine and report what fails.', inside: true, worktree: false, depth: 0, grantAllowed: true, settings: [], options: [], remote: { originNode: 'mac', originAgent: 'agent-3', originAgentKind: 'claude-code' } } };

// ADR-0091: plan-limit observations for the demo window (clearly fake). The Laptop's Codex is getting full, the Build server's almost
// used up (and one older reading), the Windows PC's window just reset; Claude reports nothing, so it shows as unknown.
const MIN = 60_000;
export const demoQuota: QuotaObs[] = [
  { machineId: 'laptop', tool: 'codex', window: 'five_hour', usedPercent: 82, resetsAtMs: Date.now() + 95 * MIN, observedAtMs: Date.now() - 4 * MIN },
  { machineId: 'laptop', tool: 'codex', window: 'seven_day', usedPercent: 41, resetsAtMs: Date.now() + 3 * 86_400_000, observedAtMs: Date.now() - 4 * MIN },
  { machineId: 'build', tool: 'codex', window: 'five_hour', usedPercent: 97, resetsAtMs: Date.now() + 80 * MIN, observedAtMs: Date.now() - 2 * MIN },
  { machineId: 'build', tool: 'codex', window: 'seven_day', usedPercent: 63, resetsAtMs: Date.now() + 5 * 86_400_000, observedAtMs: Date.now() - 2 * MIN },
  { machineId: 'build', tool: 'codex', window: 'minutes:30', usedPercent: 12, resetsAtMs: Date.now() + 10 * MIN, observedAtMs: Date.now() - 50 * MIN },
  { machineId: 'winpc', tool: 'codex', window: 'five_hour', usedPercent: 74, resetsAtMs: Date.now() - 20 * MIN, observedAtMs: Date.now() - 6 * 60 * MIN },
];

// My machines in the gallery (redesign PR 9), on a fixed clock so its screenshots and the visual baselines never drift: two machines
// online with their agents, one offline for two hours with agents still running there, one old (not seen for nine days), and a request
// to join waiting for the owner.
export { GALLERY_NOW };
const MB = 1024 * 1024;
/** ADR-0197 (t-12005): blackview's jobs in the gallery: one running with what it uses, two waiting, four ended (a pass, a failure, one at its
 *  memory cap and one that did not start). */
const galleryJob = (n: number, over: Partial<JobV>): JobV => ({ id: n.toString(16).padStart(32, '0'), agentId: 'g1', jobClass: 'test', exclusive: false, state: 'waiting',
  submittedMs: GALLERY_NOW - 9 * 60_000, startedMs: 0, endedMs: 0, memoryPeakBytes: 0, cpuMs: 0, note: '', ...over });
export const galleryJobs: JobV[] = [
  galleryJob(1, { agentId: 'g3', jobClass: 'build', state: 'running', startedMs: GALLERY_NOW - 4 * 60_000, note: 'cargo build --release -p agora', memoryCapBytes: 8 * 1024 ** 3,
    use: { cpuPermille: 254, memoryBytes: 2.4 * 1024 ** 3, memoryPeakBytes: 2.6 * 1024 ** 3, processes: 0, outliving: 0, children: [], atMs: GALLERY_NOW - 6_000 } }),
  galleryJob(2, { agentId: 'g1', position: 1, waitsFor: 'memory', note: 'cargo test -p agora-node' }),
  galleryJob(3, { agentId: 'g2', jobClass: 'browser', position: 2, waitsFor: 'slot', note: 'node scripts/e2e-flow.mjs' }),
  galleryJob(4, { agentId: 'g4', state: 'done', exit: 0, startedMs: GALLERY_NOW - 31 * 60_000, endedMs: GALLERY_NOW - 24 * 60_000, memoryPeakBytes: 1.9 * 1024 ** 3, cpuMs: 1_260_000, note: 'npm run test' }),
  galleryJob(5, { agentId: 'g2', jobClass: 'build', state: 'done', exit: 101, startedMs: GALLERY_NOW - 50 * 60_000, endedMs: GALLERY_NOW - 47 * 60_000, memoryPeakBytes: 3.1 * 1024 ** 3, cpuMs: 410_000, note: 'cargo clippy -- -D warnings' }),
  galleryJob(6, { agentId: 'g1', state: 'ended', reason: 'memory_cap', startedMs: GALLERY_NOW - 75 * 60_000, endedMs: GALLERY_NOW - 63 * 60_000, memoryPeakBytes: 8 * 1024 ** 3, memoryCapBytes: 8 * 1024 ** 3, note: 'cargo test --workspace' }),
  galleryJob(7, { agentId: 'g3', jobClass: 'browser', state: 'ended', reason: 'not_started_checkout', endedMs: GALLERY_NOW - 95 * 60_000, note: 'node scripts/e2e-office.mjs' }),
];
/** The tail the gallery's Output shows (nothing is read from a machine). */
export const galleryJobTail = 'Compiling agora-node v0.3.35\nCompiling agora v0.3.35\nwarning: unused import: `std::fmt`\n  --> crates/agora/src/main.rs:4:5\nFinished `release` profile [optimized] target(s) in 3m 52s';
export const galleryMachines: MachineModel[] = [
  { id: 'blackview', name: 'blackview', os: 'linux', online: true, agentsRunning: 4, lastSeenMs: GALLERY_NOW - 4_000, memoryBytes: 17 * MB, build: '0.3.35', terminalsOpen: 6, capabilities: ['workspaces.v1', 'job.v1'], jobs: galleryJobs,
    machine: { cpuCount: 16, cpuBusy: 372, memTotal: 32 * 1024 ** 3, memAvailable: 19 * 1024 ** 3, workspaces: 12 * 1024 ** 3, atMs: GALLERY_NOW - 20_000,
      disks: [{ mount: '/', total: 512 * 1024 ** 3, free: 31 * 1024 ** 3, data: true, workspaces: true }] } },
  { id: 'mac', name: 'mac', os: 'macos', online: true, agentsRunning: 2, lastSeenMs: GALLERY_NOW - 9_000, memoryBytes: 5.6 * MB, build: '0.3.35', terminalsOpen: 2 },
  { id: 'win', name: 'win', os: 'windows', online: false, agentsRunning: 2, lastSeenMs: GALLERY_NOW - 2 * 3_600_000, build: '0.3.34',
    machine: { cpuCount: 8, cpuBusy: 120, memTotal: 16 * 1024 ** 3, memAvailable: 9 * 1024 ** 3, workspaces: 0, atMs: GALLERY_NOW - 2 * 3_600_000,
      disks: [{ mount: 'C:\\', total: 256 * 1024 ** 3, free: 2.1 * 1024 ** 3, data: true, workspaces: true }] } },
  { id: 'linux-test', name: 'linux', os: 'linux', online: false, agentsRunning: 0, lastSeenMs: GALLERY_NOW - 9 * 86_400_000, build: '0.3.2' },
];
/** ADR-0064 decision 3: what blackview's workspace clean-up lists in the gallery (nothing is sent from the gallery). */
export const galleryWorkspaces: Workspace[] = [
  { path: '/home/dev/.agora/worktrees/claude-1a2', branch: 'agent/claude-1a2', state: 'cleanable', reason: '', freeSinceMs: GALLERY_NOW - 3 * 86_400_000, untilMs: 0, sizeBytes: 4.2 * 1024 ** 3, sizeTruncated: false, buildOutputBytes: 3.9 * 1024 ** 3, needed: [] },
  { path: '/home/dev/.agora/worktrees/codex-7f0', branch: 'agent/codex-7f0', state: 'waiting', reason: '', freeSinceMs: GALLERY_NOW - 3_600_000, untilMs: GALLERY_NOW + 20 * 3_600_000, sizeBytes: 812 * MB, sizeTruncated: false, buildOutputBytes: 0, needed: [] },
  { path: '/home/dev/.agora/worktrees/claude-9c4', branch: 'agent/claude-9c4', state: 'left-behind', reason: 'unmerged', freeSinceMs: GALLERY_NOW - 2 * 86_400_000, untilMs: 0, sizeBytes: 6.8 * 1024 ** 3, sizeTruncated: false, buildOutputBytes: 6.1 * 1024 ** 3, needed: [] },
  { path: '/home/dev/.agora/worktrees/opencode-21b', branch: 'agent/opencode-21b', state: 'in-use', reason: '', freeSinceMs: 0, untilMs: 0, sizeBytes: 1.3 * 1024 ** 3, sizeTruncated: false, buildOutputBytes: 0, needed: [] },
];
/** ADR-0064 Amendment B (t-10726): what blackview's dry runs answer for two selected folders agents work in, in the gallery. */
export const galleryFolderOutcomes: WorkspaceOutcome[] = [
  { path: '/home/dev/src/agora', action: 'would-remove', state: '', reason: '', removed: ['target', 'node_modules'], freedBytes: 18.4 * 1024 ** 3 },
  { path: '/home/dev/src/site', action: 'kept', state: 'in-use', reason: '', removed: [], freedBytes: 0 },
];
const onMachine = (id: string, machineId: string, name: string, kind: string, accent: string, rest: Partial<AgentTileModel>): AgentTileModel =>
  ({ id, name, kind, accent: `var(--agent-${accent})`, machine: machineId, machineId, workspace: 'login-fix', state: 'working', preview: '', ...rest });
export const galleryMachineAgents: AgentTileModel[] = [
  onMachine('g1', 'blackview', 'claude · plum', 'claude', 'violet', { state: 'needs-you' }),
  onMachine('g2', 'blackview', 'codex · teal', 'codex', 'teal', { state: 'needs-you' }),
  onMachine('g3', 'blackview', 'opencode · sky', 'opencode', 'sky', { skipsPermissions: true }),
  onMachine('g4', 'blackview', 'claude · amber', 'claude', 'amber', { state: 'finished' }),
  onMachine('g5', 'mac', 'codex · mint', 'codex', 'mint', {}),
  onMachine('g6', 'mac', 'gemini · rose', 'gemini', 'rose', { state: 'finished', closed: true, exitCode: 1 }),
];
export const galleryPairing: PairingUi = {
  cards: [{ id: 'pair-desk', kind: 'machine', name: 'desk', os: 'linux', address: '192.168.1.52', number: '640218', expiresMs: GALLERY_NOW + 240_000, pairId: new Uint8Array([1]) }],
  recent: [],
  window: { open: false, closesAtMs: 0, pending: 1 },
  offline: false,
  onAnswer: async () => 'ok',
  onOpen: async () => true,
};

// The Settings page with nothing live behind it (#/gallery/settings, also served by a production build): three machines of three
// systems (one offline, one that does not trust this browser yet), two other devices of the person's, and what each machine can start.
// Times are fixed against `demoSettingsNow`, so the screenshots of this page do not change from one run to the next.
export const demoSettingsNow = Date.UTC(2026, 10, 22, 21, 40);
export const demoSettingsMachines = [
  { id: 'blackview', name: 'blackview', os: 'linux', online: true, agentsRunning: 3, lastSeenMs: demoSettingsNow - 4000, build: '0.3.35', capabilities: ['agents.install', 'agent.self_update.v1'] },
  { id: 'mac', name: 'mac', os: 'macos', online: true, agentsRunning: 1, lastSeenMs: demoSettingsNow - 9000, build: '0.3.35', capabilities: ['agent.self_update.v1'] },
  { id: 'win', name: 'win', os: 'windows', online: false, agentsRunning: 0, lastSeenMs: demoSettingsNow - 2 * 3_600_000, build: '0.3.34' },
];
export const demoSettingsTrustedOn = ['blackview', 'win'];
export const demoSettingsDevices = [
  { id: 'web-7188eda9c2b62f50', name: 'Chrome · Linux', fingerprint: '7188-eda9-c2b6-2f50-9a5a-2a1c', lastUsedMs: demoSettingsNow - 8 * 60_000, trustedOn: [], waiting: true, removed: false },
  { id: 'web-2a9011fe0c3d77b1', name: 'Safari · iOS', fingerprint: '2a90-11fe-0c3d-77b1-e420-9d05', lastUsedMs: demoSettingsNow - 26 * 3_600_000, trustedOn: ['blackview', 'mac'], waiting: false, removed: false },
  { id: 'web-5c31a0e2d9f4b871', name: 'Firefox · Windows', fingerprint: '5c31-a0e2-d9f4-b871-03c6-e15a', lastUsedMs: demoSettingsNow - 40 * 86_400_000, trustedOn: [], waiting: false, removed: true },
];
const skip = { id: 'skip-permissions', label: 'option-skip-permissions', skipsPermissions: true };
const model = { id: 'model', label: 'setting-model', values: [], defaultValue: '' };
const effort = (d = '') => ({ id: 'effort', label: 'setting-effort', values: ['low', 'medium', 'high', 'xhigh', 'max'], defaultValue: d });
// ADR-0166 Amendment A: which kinds update themselves, and which check, as their built-in manifests say (Claude Code and Codex update
// without a check; the chat kinds and the fake one have no updater).
export const demoSettingsKinds = [
  { kind: 'claude-code', name: 'Claude Code', installed: true, level: 2, program: 'claude', settings: [model, effort()], options: [skip], selfUpdate: true },
  { kind: 'codex', name: 'Codex', installed: true, level: 2, program: 'codex', settings: [model, effort('medium')], options: [skip], selfUpdate: true },
  { kind: 'antigravity-acp', name: 'Antigravity', installed: true, level: 3, program: 'antigravity', settings: [], options: [] },
  { kind: 'wrongstack', name: 'WrongStack', installed: true, level: 2, program: 'wrongstack', settings: [], options: [skip], selfUpdate: true, updateCheck: true },
  { kind: 'fake-adapter', name: 'Fake chat agent', installed: true, level: 4, program: 'agora-fake-agent', settings: [], options: [] },
  { kind: 'opencode-acp', name: 'opencode', installed: false, level: 3, program: 'opencode', settings: [], options: [] },
  // ADR-0092: ACP registry agents (untested in Agora): one the machine can start through npx, two it cannot find.
  { kind: 'registry-qwen-code', name: 'Qwen Code', installed: true, level: 3, program: 'npx', settings: [], options: [] },
  { kind: 'registry-goose', name: 'goose', installed: false, level: 3, program: 'goose', settings: [], options: [] },
  { kind: 'registry-kiro', name: 'Kiro CLI', installed: false, level: 3, program: 'kiro-cli', settings: [], options: [] },
];

// Settings → Shared on demo data (ADR-0122): a program whose environment names a secret (refused on every machine until the launcher
// comes), a remote server, and one limited to a project that one machine does not allow. Nothing is signed or sent.
export const demoSharedProjects = [{ projectId: 'login-fix', label: 'login-fix' }, { projectId: 'docs-site', label: 'docs-site' }];
export function demoSharedSource(): import('./net/share').SharedSource {
  let items: import('./net/share').SharedItem[] = [
    { name: 'docs-search', kind: 'mcp_server', hash: 'a1', issuedMs: demoSettingsNow - 3_600_000, signer: 'web-10a3e055eea9e45f',
      scope: { projectId: '', kinds: [] }, mcp: { command: 'npx', args: ['-y', 'docs-mcp'], env: [{ name: 'DOCS_TOKEN', value: '{secret:docs}' }], url: '', headers: [] },
      refused: [{ node: 'blackview', code: 'share.refused', reason: 'secret_not_allowed' }, { node: 'mac', code: 'share.secret_missing', reason: 'docs' }] },
    { name: 'issues', kind: 'mcp_server', hash: 'b2', issuedMs: demoSettingsNow - 86_400_000, signer: 'web-10a3e055eea9e45f',
      scope: { projectId: '', kinds: [] }, mcp: { command: '', args: [], env: [], url: 'https://mcp.example.com/issues', headers: [] }, refused: [] },
    { name: 'pg-schema', kind: 'mcp_server', hash: 'c3', issuedMs: demoSettingsNow - 7_200_000, signer: 'web-10a3e055eea9e45f',
      scope: { projectId: 'login-fix', kinds: [] }, mcp: { command: 'uvx', args: ['pg-schema-mcp'], env: [], url: '', headers: [] },
      refused: [{ node: 'win', code: 'share.refused', reason: 'command_not_allowed' }] },
    { name: 'review-rules', kind: 'skill', hash: 'd4', issuedMs: demoSettingsNow - 1_800_000, signer: 'web-10a3e055eea9e45f',
      scope: { projectId: '', kinds: [] }, skill: { description: 'When reviewing a change in this team\'s code', files: [
        { path: 'SKILL.md', content: '---\nname: review-rules\ndescription: "When reviewing a change in this team\'s code"\n---\n\nCite the file and line for every finding.\nSay what breaks, then how to fix it.' },
        { path: 'refs/style.md', content: 'Short sentences.' }] }, refused: [] },
  ];
  return {
    list: async () => items,
    publish: async (item, scope) => {
      items = [...items.filter((x) => x.name !== item.name), { name: item.name, kind: item.kind, hash: 'demo', issuedMs: Date.now(), signer: 'demo', scope, mcp: item.mcp, skill: item.skill, refused: [] }]
        .sort((a, b) => a.name.localeCompare(b.name));
      return { ok: true };
    },
    remove: async (item) => { items = items.filter((x) => x.name !== item.name); return { ok: true }; },
  };
}

// ADR-0088: the Preview pane on demo data: one suggestion from an agent, nothing open, and opening works without a machine (the frame is
// not entered: there is no hub to give a ticket).
export const demoPreviewState: PreviewState = { forwards: [], suggestions: [{ node: 'laptop', agentId: 'a1', port: 5173, note: 'vite dev server', atMs: Date.now() - 60_000 }], device: 'web-demo', hostname: 'localhost' };
export const demoPreviewActions = {
  open: async () => ({ ok: false as const, code: 'node.offline', reason: '' }),
  close: async () => undefined,
  enter: async () => ({ ok: false as const, code: 'preview.unavailable', reason: 'no_origin' }),
};

// ADR-0150: the demo window's "Copy last reply" (nothing is asked of a machine): a terminal agent's answer of several lines.
export const demoLastReply = [
  'Done. The login form now keeps the email when the password is wrong.',
  '',
  'What changed:',
  '- `src/auth/LoginForm.tsx`: the email field is no longer cleared on a failed sign-in.',
  '- `src/auth/session.ts`: a 401 answer shows "Wrong password" instead of a generic error.',
  '- `src/auth/LoginForm.test.tsx`: two new tests for both cases.',
  '',
  'To check it yourself:',
  '',
  '    npm test -- LoginForm',
  '    npm run dev',
  '',
  'Then sign in with a wrong password: the email stays, and the message says what went wrong.',
  'All 214 tests pass. I did not touch the sign-up form; it has the same problem, if you want me to fix it too.',
].join('\n');

// The development page's shared boards (t-3703, the shell's Board place): two projects, tasks in every column, held by the demo agents.
const demoTask = (projectId: string, n: number, title: string, status: BoardTaskModel['status'], holder?: { id: string; name: string; kind: string; accent: string; machine: { id: string; name: string } }): BoardTaskModel => ({
  id: `${projectId}/t-${n}`, taskId: `t-${n}`, title, status, owner: holder?.name ?? '',
  ...(holder ? { ownerId: holder.id, ownerAvatar: { kind: holder.kind, accent: holder.accent }, ownerState: demoAgents.find((a) => a.id === holder.id)?.state, ownerTile: demoAgents.find((a) => a.id === holder.id), machine: holder.machine } : {}),
});
const amber = { id: 'a1', name: 'claude · amber', kind: 'claude', accent: 'var(--agent-amber)', machine: { id: 'laptop', name: 'Laptop' } };
const tealBuild = { id: 'a2', name: 'codex · teal', kind: 'codex', accent: 'var(--agent-teal)', machine: { id: 'build', name: 'Build server' } };
const sky = { id: 'a9', name: 'claude-code · sky', kind: 'claude-code', accent: 'var(--agent-sky)', machine: { id: 'laptop', name: 'Laptop' } };
export const demoBoards: BoardModel[] = [
  { projectId: 'demo-login', project: 'login-fix', folders: [{ nodeId: 'laptop', machine: 'Laptop', path: '~/src/login-fix' }, { nodeId: 'winpc', machine: 'Windows PC', path: 'C:\\src\\login-fix' }], leases: [{ path: 'src/session.rs', holder: 'claude · teal', holderId: 'a8', expiresAtMs: Date.now() + 25 * 60_000 }],
    tasks: [
      demoTask('demo-login', 1, 'Keep the session cookie across a restart', 'claimed', amber),
      demoTask('demo-login', 2, 'Read the auth flow and list the edge cases', 'claimed', sky),
      demoTask('demo-login', 3, 'Add a test for an expired token', 'open'),
      demoTask('demo-login', 4, 'Show the sign-in error in the UI vocabulary', 'open'),
      demoTask('demo-login', 5, 'Rename the session module', 'review', amber),
      demoTask('demo-login', 6, 'Move the login form to the new layout', 'done'),
    ] },
  { projectId: 'demo-api-tests', project: 'api-tests', folders: [{ nodeId: 'build', machine: 'Build server', path: '~/src/api-tests' }], leases: [],
    tasks: [
      demoTask('demo-api-tests', 1, 'Run the API suite against the new schema', 'claimed', tealBuild),
      demoTask('demo-api-tests', 2, 'Retry flaky network tests once', 'open'),
      demoTask('demo-api-tests', 3, 'Report the slowest ten tests', 'done'),
    ] },
];
// t-6005: under `?demo-flow`, login-fix runs a flow (flows/flowDemo.ts).
if (demoFlowOn()) {
  const runs = demoFlowRuns();
  for (const task of demoBoards[0]!.tasks) { const n = Number(task.taskId?.slice(2)); const run = runs.get(n); if (run) task.flowRun = run; }
}

// The Office's scale fixture (t-6313; docs/reviews/2026-12-11-office-review.md §1, `scripts/perf-office-matrix.mjs`). In the dev
// server only: `?office-fleet=NAME` replaces the demo's agents, machines, approvals, boards, messages and projects with a generated
// fleet of `machines` × `projects` × `agents`. States cycle working, idle, working, finished, idle, and the last agent, renamed
// "zed · violet", needs you with one approval; `&office-state=working|idle` gives every agent that state instead, with no approval.
// `offline` machines are offline (never the last, which holds zed); `spread` puts one project on every machine.
const OFFICE_FLEETS: Record<string, { machines: number; projects: number; agents: number; spread?: boolean; offline?: number }> = {
  'one-1': { machines: 1, projects: 1, agents: 1 },
  'one-8': { machines: 1, projects: 1, agents: 8 },
  'one-9': { machines: 1, projects: 1, agents: 9 },
  'one-10': { machines: 1, projects: 1, agents: 10 },
  'one-30': { machines: 1, projects: 1, agents: 30 },
  'one-100': { machines: 1, projects: 1, agents: 100 },
  'one-100x10': { machines: 1, projects: 10, agents: 10 },
  'floors-4': { machines: 1, projects: 4, agents: 3 },
  'floors-5': { machines: 1, projects: 5, agents: 3 },
  'm4': { machines: 4, projects: 2, agents: 3, offline: 1 },
  'm5': { machines: 5, projects: 2, agents: 3, offline: 1 },
  'm8': { machines: 8, projects: 2, agents: 3, offline: 1 },
  'm12': { machines: 12, projects: 2, agents: 3, offline: 2 },
  'm13': { machines: 13, projects: 2, agents: 3, offline: 2 },
  'm20': { machines: 20, projects: 2, agents: 3, offline: 3 },
  'spread': { machines: 6, projects: 2, agents: 3, spread: true },
};

function applyOfficeFleet(search: URLSearchParams): void {
  const fleet = OFFICE_FLEETS[search.get('office-fleet') ?? ''];
  if (!fleet) return;
  const forced = search.get('office-state');
  const fixedState = forced === 'working' || forced === 'idle' ? forced : undefined;
  const colours = ['amber', 'mint', 'rose', 'sky', 'slate', 'teal', 'violet'];
  const kinds = ['claude', 'codex', 'gemini', 'wstack'];
  const hosts = ['atlas', 'birch', 'cedar', 'delta', 'ember', 'fjord', 'grove', 'harbor', 'iris', 'juniper', 'kestrel', 'linden', 'maple',
    'nova', 'onyx', 'pine', 'quartz', 'raven', 'sage', 'tundra'];
  const projectNames = ['api', 'web', 'docs', 'billing', 'search', 'mobile', 'infra', 'auth', 'reports', 'cli'];
  const machines: MachineModel[] = [];
  const agents: AgentTileModel[] = [];
  const { machines: count, projects, agents: perProject, spread, offline = 0 } = fleet;
  let n = 0;
  for (let m = 0; m < count; m++) {
    const host = hosts[m]!;
    const online = m < count - offline - (count > 1 ? 1 : 0) || m === count - 1;
    machines.push({ id: host, name: host[0]!.toUpperCase() + host.slice(1), os: 'linux', online, agentsRunning: projects * perProject,
      lastSeenMs: Date.now() - (online ? 4000 : 3 * 3600_000) });
    for (let p = 0; p < projects; p++) {
      const project = spread && p === 0 ? 'shared-app' : projectNames[(p + m) % projectNames.length]!;
      for (let a = 0; a < perProject; a++) {
        const colour = colours[n % colours.length]!;
        const kind = kinds[Math.floor(n / colours.length) % kinds.length]!;
        const state = fixedState ?? (['working', 'idle', 'working', 'finished', 'idle'] as const)[n % 5]!;
        agents.push({ id: `${host}/g${n}`, workspaceRef: { node: host, id: `${project}-${n}` },
          name: `${kind} · ${colour}${n >= 28 ? ` ${Math.floor(n / 28) + 1}` : ''}`, accent: `var(--agent-${colour})`, machineId: host,
          machine: machines[m]!.name, ...(!online ? { away: true } : {}), workspace: project, project, projectId: `gen-${project}`, state, since: Date.now() - (n % 9 + 1) * 60_000,
          kind } as AgentTileModel);
        n++;
      }
    }
  }
  demoApprovals.splice(0, demoApprovals.length);
  if (!fixedState) {
    const last = agents[agents.length - 1]!;
    Object.assign(last, { name: 'zed · violet', state: 'needs-you', preview: '> Allow running npm test?' });
    demoApprovals.push({ id: 'gen/1', node: last.machineId!, localId: '1', agentId: last.id, agentName: last.name, machineName: last.machine!,
      action: 'run_command', detail: 'npm test', expiresAtMs: 0, requestedAtMs: Date.now() - 3 * 60_000 } as (typeof demoApprovals)[number]);
  }
  demoAgents.splice(0, demoAgents.length, ...agents);
  demoMachines.splice(0, demoMachines.length, ...(machines as typeof demoMachines));
  demoBoards.splice(0, demoBoards.length);
  demoMessages.splice(0, demoMessages.length);
  demoProjects.splice(0, demoProjects.length);
}
if (import.meta.env.DEV && typeof location !== 'undefined') applyOfficeFleet(new URLSearchParams(location.search));
