import { useEffect, useId } from 'react';
import { FlowEndCards, FlowEnds, type FlowEndsUi } from './FlowEndCard';
import { GiveNotices, GiveRefusedCards, type GiveNoticesUi } from './GiveRefusedCard';
import { LinuxUpdateCheck } from './MachineUpdate';
import { PartUpdated, UpdatedToast } from './UpdatedNotice';
import { t } from '../i18n';
import { drafts } from '../plugins/drafts';
import type { AgentTileModel, SessionModel } from '../model';
import { demoNoMail, withDemoReach } from '../fixtures';
import type { ChatLine, ChatSource } from '../net/chat';
import type { QuotaObs } from '../net/quota';
import type { ApprovalModel, BoardModel, BoardTaskModel, MachineModel } from '../net/view';
import { ApprovalBanner } from './ApprovalBanner';
import { ApprovalCard } from './ApprovalCard';
import { LinkChip } from './LinkChip';
import { GiveContext, type GiveApi } from './GiveTask';
import { FlowContext } from '../flows/flowSource';
import { FlowPage } from '../flows/FlowPage';
import { BoardFlowLine, FlowRunLine, TaskFlowSection } from '../flows/FlowBoard';
import { demoFlowRuns, fixedFlowSource } from '../flows/flowDemo';
import { BoardEditContext, type BoardNoticesApi, BoardNoticesContext, type BoardPickupApi, BoardPickupContext } from './boardContexts';
import { TeamContext, type TeamSource } from './teamSource';
import { AgentMenuContext } from './agentMenu';
import type { BoardEditApi } from '../net/boardEdit';
import { PromptBox } from './PromptBox';
import { ChatActionsContext } from './chatActions';
import { AgentQuotaButton, AgentQuotaDetails, QuotaGroupWordsContext, QuotaProvider, QuotaSection } from './Quota';
import { SideUsage } from '../shell/places/usage';
import { BoardColumns } from './BoardBody';
import { BoardReviewContext } from './BoardReview';
import { SharedBoards } from './SharedBoards';
import { TeamChat } from './TeamChat';
import type { NoticeRowModel } from '../net/notices';
import type { MessageModel } from '../net/view';
import { GuideSection, ProjectTeam } from './ProjectTeam';
import '../flows/setupWords';
import { PartRunAgain, RunningRole } from '../flows/PartRoleStart';
import { reviewQueue } from '../net/homeQueue';
import { ReviewsWait } from './ReviewsWait';
import { MachineKeptTeams } from './KeptTeam';
import { ClipboardPanel, type SharedView } from './ClipboardPanel';
import type { SharedState } from '../net/sharedClipboard';
import { createCopyHistory } from '../net/copyHistory';
import type { PasteTarget } from '../net/clipboardTarget';
import type { TeamRefusalV } from '../net/teamRefused';
import { TeamMap } from './TeamMap';
import { guideItem } from '../net/guide';
import type { SharedItem, SharedSource } from '../net/share';
import { runHex, teamKey, type TeamV } from '../net/team';
import { noteRoleStart } from '../net/teamStart';

// Redesign PR 12 in the gallery: a chat agent idle, needing you and acting freely; the board view's columns; the Usage panel with a plan
// limit at 82 %. Fixed times and a fixed clock, so a capture is the same every time (the visual comparison and docs/ux/screens/polish-redesign-*).
const AT = new Date(2026, 10, 22, 21, 33).getTime();
// t-6188: the Clipboard tab with copies from two panes and this window, one masked as a secret, and the terminal used last named.
const clipboardSample = (() => {
  const times = [AT - 41 * 60_000, AT - 12 * 60_000, AT - 3 * 60_000, AT - 20_000];
  const history = createCopyHistory(() => times.shift() ?? AT);
  history.record('https://example.com/docs/getting-started');
  history.record('git log --oneline -5\ngit status\ngit diff --stat', { source: 'codex · teal', machine: 'build' });
  history.record('export ANTHROPIC_API_KEY=sk-ant-api03-Xy7kQ2pL9mN4vR8sT1wZ6bC3dF5gH0jK');
  history.record('cargo test -p agora-node --lib private_ref', { source: 'claude · amber', machine: 'laptop' });
  return history;
})();
// Step 4: this device is in the shared clipboard: its sending switch, one copy marked sent, and an item from the phone.
const fixedShared = (state: SharedState): SharedView => ({
  subscribe: () => () => {}, state: () => state, refresh: async () => {}, share: async () => 'not-ready', setSend: () => {},
  take: async () => undefined, hide: () => {}, expire: () => {}, open: () => {},
});
const clipboardShared = fixedShared({
  status: 'ready', send: true, sent: new Set(['cargo test -p agora-node --lib private_ref']),
  entries: [{ id: 'a1', at: AT - 5 * 60_000, expires: AT + 10 * 60_000, preview: 'ssh deploy@build -p 2222', source: { device: 'Phone' } }],
});
const clipboardEmpty = createCopyHistory(() => AT);
const clipboardSetup = fixedShared({ status: 'setup', send: true, sent: new Set(), entries: [] });
const clipboardTargets: PasteTarget[] = [
  { key: {}, label: 'claude · amber', machine: 'laptop', kind: 'terminal', last: true, paste: () => true },
  { key: {}, label: 'codex · teal', machine: 'build', kind: 'draft', last: false, paste: () => true },
];
const choice = (id: string, name: string, skips = false) => ({ id, name, description: '', skipsPermissions: skips });
const session = (mode: string): SessionModel => ({
  modes: [choice('default', 'Default'), choice('plan', 'Plan'), choice('bypassPermissions', 'Bypass Permissions', true)],
  models: [choice('large', 'Opus 5.5'), choice('small', 'Haiku 5')], currentMode: mode, currentModel: 'large', contextTokens: 0, contextWindow: 0,
});
const chatAgent = (over: Partial<AgentTileModel>): AgentTileModel => ({
  id: 'polish/chat', name: 'claude · amber', kind: 'claude', accent: 'var(--agent-amber)', machine: 'laptop', machineId: 'laptop', workspace: 'login-fix',
  project: 'login-fix', projectId: 'polish', state: 'idle', preview: '', terminal: false, tokens: 215, session: session('default'), ...over,
});
const line = (id: number, role: ChatLine['role'], text: string, over: Partial<ChatLine> = {}): ChatLine => ({ id, atMs: AT + id * 1000, role, kind: 'text', text, path: '', ...over });
const source = (lines: ChatLine[]): ChatSource => ({ connect(on) { on(lines, true); return { close() {} }; } });

const idle = source([
  line(1, 'user', 'Refactor the session store so tokens expire after fifteen minutes.'),
  line(2, 'agent', 'Done: tokens now expire after fifteen minutes, and the expired and wrong-signature cases have tests.'),
]);
const asking = source([line(1, 'user', 'Run the login tests.'), line(2, 'agent', 'run_command', { kind: 'permission', approvalId: 'polish/1', outcome: 'pending' })]);
const free = source([line(1, 'user', 'Switch to the mode that does not ask, then fix the lint warnings.'), line(2, 'agent', 'Switched. Fixing the warnings now.')]);
const ask: ApprovalModel = { id: 'polish/1', node: 'laptop', localId: '1', agentId: 'polish/needs', agentName: 'claude · amber', action: 'run_command', detail: 'cargo test login', expiresAtMs: 0 };

// The old read must not acquire the state of a permission request four prompts later, including on a fresh page.
const oldTurn = source([
  line(1, 'user', 'Read the session store.'),
  line(2, 'agent', '{"tool":"Read","arguments":{"file_path":"src/session.rs"}}', { kind: 'tool', callId: 'old-read', status: 'completed' }),
  ...[3, 5, 7, 9].flatMap(id => [line(id, 'user', 'Continue.'), line(id + 1, 'agent', 'The session store is ready.')]),
  line(11, 'user', 'Run the login tests.'),
  line(12, 'agent', 'run_command', { kind: 'permission', approvalId: 'polish/old-turn', outcome: 'pending' }),
]);
const stopTurnSample = source([
  line(1, 'user', 'Run the login tests.'),
  line(2, 'agent', '{"tool":"Bash","arguments":{"command":"cargo test login"}}', { kind: 'tool', callId: 'slow-call', status: 'in_progress' }),
]);
// Gallery only: acknowledge at once without a real agent's turn-end event, exercising the bounded progress state after acknowledgement.
const pendingStop = { cancelTurn: async () => true };

const board: BoardModel = {
  projectId: 'polish', project: 'login-fix', shared: true, folders: [], leases: [],
  tasks: [
    { id: 't1', taskId: 't1', title: 'Write the refresh-token path in src/refresh.rs', status: 'open', owner: '',
      fields: { rank: 1, priority: 3, labels: ['Authentication', 'Release'], createdBy: 'Ada' } },
    { id: 't2', taskId: 't2', title: 'Investigate why tokens from the build server are refused on the laptop', status: 'open', owner: '',
      fields: { priority: 2, labels: ['Investigation'], releaseReason: 'The build server was offline.' } },
    // ADR-0049 Amendment B addendum (t-945): held by an agent on a machine this person does not hold the project on.
    { id: 't5', taskId: 't5', title: 'Rotate the signing key on the build server', status: 'claimed', owner: '', ownerHidden: true,
      fields: { labels: ['Release'] } },
    { id: 't3', taskId: 't3', title: 'Pass the clock into Token::is_expired', status: 'claimed', owner: 'codex · teal',
      ownerId: 'laptop/a2', ownerState: 'finished', ownerEnded: true, fields: { priority: 4, labels: ['Authentication'] } },
    { id: 't4', taskId: 't4', title: 'Update the README for short-lived tokens', status: 'done', owner: 'claude · violet' },
    // t-4142: a holder on an online machine opens in one click.
    { id: 't6', taskId: 't6', title: 'Cover expired and valid tokens in one suite', status: 'claimed', owner: 'claude · teal',
      ownerId: 'laptop/a1', ownerState: 'working', ownerAvatar: { kind: 'claude', accent: 'teal' },
      context: { agentId: 'laptop/a1', path: '/home/ada/login-fix', branch: 'tokens', online: true, conversation: false } },
  ],
};
const openAgent = { open: () => {} };
// t-6005: the same board running the flow lead-dev-review, and its Flow page.
const flowRuns = demoFlowRuns();
const flowBoard: BoardModel = { ...board, projectId: 'polish-flow', tasks: board.tasks.map((task) => {
  // An agent works on t6, so its give runs; one that waits is a card nobody has (t-15884).
  const run = task.taskId === 't6' ? { ...flowRuns.get(1)!, state: 'running' as const } : task.taskId === 't3' ? flowRuns.get(2) : task.taskId === 't1' ? flowRuns.get(3) : undefined;
  // t1 the flow went back on until it set it aside (Set aside by the flow, t-6005).
  if (task.taskId === 't1' && run) return { ...task, flowRun: run, fields: { ...task.fields, releaseReason: 'blocked', releasedBy: 'flow' } };
  return run ? { ...task, flowRun: run } : task;
}) };
const galleryFlows = fixedFlowSource('polish-flow', AT);
const waitingCheck = { ...flowRuns.get(2)!, stepId: galleryFlows.flow('polish-flow')!.flow!.steps.find((step) => step.kind === 'check')!.id, state: 'waiting' as const };
// ADR-0169 Amendment D (t-11088 c2): the same board with three flows in force, one paused at its limits, and its Flow page's list.
const manyFlows = (() => {
  const first = galleryFlows.flow('polish-flow')!;
  const bugs = { ...first, name: 'bugs', sha: 'cd'.repeat(32), state: 'budget_spent' as const, used: { tasks: 3, checksThisHour: 2 }, limits: { ...first.limits, tasks: 3 } };
  const docs = { ...first, name: 'docs-review', sha: 'ef'.repeat(32), used: { tasks: 1, checksThisHour: 0 } };
  const flows = [first, bugs, docs];
  // t-11088 c3: and a board that takes several, so its page offers Add a flow….
  return { ...galleryFlows, flow: () => docs, flows: () => flows, manyOffered: () => true };
})();
// t-15924: a machine's own board, whose cards have no Details: a card says its step in words and has Stop for this task. The check is
// paused, so the card says it with its command, a long one for a narrow card.
const localFlow = galleryFlows.flow('polish-flow')!.flow!;
const localFlows = fixedFlowSource('polish-flow', AT, { flow: { ...localFlow, steps: localFlow.steps.map((step) => step.kind === 'check'
  ? { ...step, argv: ['cargo', 'test', '--workspace', '--features=integration-tests-with-a-real-database-and-a-browser', '--', '--test-threads=1'] } : step) } });
const localFlowBoard: BoardModel = { ...flowBoard, tasks: flowBoard.tasks.flatMap((task) => task.taskId === 't6' ? [task]
  : task.taskId === 't3' ? [{ ...task, flowRun: { ...flowRuns.get(2)!, state: 'paused' as const, pausedWhy: 'checkout' } }] : []) };
const boardEditing: BoardEditApi = {
  read: async (_projectId, taskId) => ({
    detail: 'Keep token validation independent of the system clock. Cover expired and valid tokens in the same suite.',
    dependsOn: ['t4'],
    claimRevision: taskId === 't3' ? 42 : 0,
    history: [
      { kind: 1, actorUserId: 'Ada' },
      { kind: 4, actorUserId: 'Ada', assigneeAgentId: 'laptop/a2' },
      ...(taskId === 't1' ? [
        { kind: 20, actorUserId: 'Ada', actorAgentId: 'flow:bugs', text: 'give-developer · given · went back 2' },
        { kind: 20, actorUserId: 'Ada', actorAgentId: 'flow:bugs', text: 'check.the.previous.release.with.a.long.saved.step.identifier-123 · blocked · went back 2' },
        { kind: 20, actorUserId: 'Ada', actorAgentId: 'flow:bugs', text: 'future-step · future_word · went back 0' },
        { kind: 13, reason: 5, assigneeAgentId: 'laptop/a2' },
      ] : []),
    ],
  }),
  edit: async () => {},
  takeBack: async () => {},
  // ADR-0163 Amendment A: Mark done (and, on a board with Review, Send to review) from the card's Move to.
  finish: async () => {},
};
const flowBoardEditing: BoardEditApi = { ...boardEditing, stage: true };
const give: GiveApi = { agents: [chatAgent({ id: 'laptop/a1' })], online: new Set(['laptop']), replacementNodes: new Set(['laptop']), machines: [{ id: 'laptop', name: 'laptop' }], send: async () => ({ ok: true, queued: false }) };

// Usage's glance at each machine: room to spare, a disk running low, one almost full, an offline machine's last figures and a machine
// that reports none.
const GIB = 1024 ** 3;
const glanceMachine = (id: string, name: string, online: boolean, machine?: MachineModel['machine']): MachineModel => ({ id, name, os: 'linux', online, agentsRunning: 0, lastSeenMs: AT, machine });
const usageMachines: MachineModel[] = [
  glanceMachine('laptop', 'laptop', true, { cpuCount: 16, cpuBusy: 372, memTotal: 32 * GIB, memAvailable: 19 * GIB, workspaces: 12 * GIB, atMs: AT, disks: [{ mount: '/', total: 512 * GIB, free: 140 * GIB, data: true, workspaces: true }] }),
  glanceMachine('build', 'build', true, { cpuCount: 4, cpuBusy: 910, memTotal: 8 * GIB, memAvailable: 1.2 * GIB, workspaces: 31 * GIB, atMs: AT, disks: [{ mount: '/', total: 80 * GIB, free: 2.4 * GIB, data: true, workspaces: true }] }),
  glanceMachine('studio', 'studio', true, { cpuCount: 8, cpuBusy: 120, memTotal: 16 * GIB, memAvailable: 9 * GIB, workspaces: 0, atMs: AT, disks: [{ mount: '/', total: 256 * GIB, free: 20 * GIB, data: true, workspaces: true }] }),
  glanceMachine('mac', 'mac', false, { cpuCount: 10, cpuBusy: 80, memTotal: 16 * GIB, memAvailable: 11 * GIB, workspaces: 0, atMs: AT - 2 * 3_600_000, disks: [{ mount: '/', total: 460 * GIB, free: 210 * GIB, data: true, workspaces: true }] }),
  glanceMachine('winpc', 'winpc', false),
];
const usageFleet: AgentTileModel[] = [
  chatAgent({ id: 'laptop/a1', tokens: 48_200, startedMs: AT - 55 * 60_000, session: { ...session('default'), contextTokens: 61_000, contextWindow: 200_000 } }),
  chatAgent({ id: 'laptop/a2', name: 'codex · teal', kind: 'codex', accent: 'var(--agent-teal)', tokens: 21_000, startedMs: AT - 34 * 60_000, session: { ...session('default'), contextTokens: 172_000, contextWindow: 200_000 } }),
  chatAgent({ id: 'build/a3', name: 'claude · violet', accent: 'var(--agent-violet)', machine: 'build', machineId: 'build', project: 'api', projectId: 'api', tokens: 9_100, startedMs: AT - 20 * 60_000, closed: true, endedMs: AT - 5 * 60_000 }),
];
// The plan limits read the same fixed clock (`fixedNow`), so "Resets in…" and "Observed…" never move.
const quota: QuotaObs[] = [
  { machineId: 'laptop', tool: 'codex', window: 'five_hour', usedPercent: 82, resetsAtMs: AT + 95 * 60_000, observedAtMs: AT - 4 * 60_000 },
  { machineId: 'laptop', tool: 'codex', window: 'seven_day', usedPercent: 41, resetsAtMs: AT + 3 * 86_400_000, observedAtMs: AT - 4 * 60_000 },
];

const quotaGallery: QuotaObs[] = [
  ...quota,
  { ...quota[0]!, machineId: 'build', usedPercent: 95, observedAtMs: AT - 2 * 60_000 },
  { ...quota[0]!, machineId: 'studio', tool: 'claude-code', usedPercent: 100 },
  { ...quota[1]!, machineId: 'studio', tool: 'claude-code', observedAtMs: AT - 8 * 86_400_000 },
];
const quotaGalleryNames = new Map(usageMachines.map((machine) => [machine.id, machine.name]));

// ADR-0130: the owner's channel choice on a Review-enabled board card (paused: the project is on one machine), and accepted-task notices
// among the messages in Team chat.
const noticesApi: BoardNoticesApi = {
  channels: () => ['#ops', '#release'],
  read: async () => ({ dispatcher: false, channel: '#ops', active: false, inactiveReason: 'not_shared' }),
  save: async (_p, r, channel) => ({ ...r, channel }),
};
const noticeBoard: BoardModel = { ...board, reviewEnabled: true, tasks: board.tasks.slice(0, 2) };
// ADR-0131: idle agents take the tasks the owner marks; one open task offered, one taken by an idle agent.
// ADR-0195 (t-10995): a report waits in Review (t7); the task that builds on it has started (Doing, "Waits for a review"); another task's
// report built on it waits too, and its Accept names t7 first.
const reviewDepsBoard: BoardModel = {
  projectId: 'polish-review-deps', project: 'login-fix', shared: true, reviewEnabled: true, folders: [], leases: [],
  tasks: [
    { id: 't7', taskId: 't7', title: 'Sign tokens with the new key', status: 'review', owner: 'claude · violet',
      review: { revision: 1, reportRevision: 1, state: 'pending' } },
    { id: 't8', taskId: 't8', title: 'Refuse tokens signed with the old key', status: 'claimed', owner: 'codex · teal',
      fields: { waitsOnReview: true } },
    { id: 't9', taskId: 't9', title: 'Document the key rotation', status: 'review', owner: 'claude · teal',
      review: { revision: 1, reportRevision: 1, state: 'pending' }, fields: { waitsOnReview: true } },
  ],
};
const flowReviewPair: BoardModel = {
  ...reviewDepsBoard, projectId: 'polish-flow-review', tasks: [
    { ...reviewDepsBoard.tasks[0]!, id: 't-7', taskId: 't-7' },
    { id: 't-10', taskId: 't-10', title: 'Sign tokens with the new key', status: 'review', owner: 'codex · amber',
      review: { revision: 1, reportRevision: 1, state: 'pending', reviews: 't-7' }, fields: { createdBy: 'flow' } },
  ],
};
const reviewDepsEditing: BoardEditApi = {
  read: async () => ({ detail: '', dependsOn: ['t7'], claimRevision: 0, history: [] }),
};
const reviewDepsReview = {
  read: async () => ({ summary: 'Documented the rotation in docs/keys.md.', refs: [] }),
  decide: async () => {},
};
const pickupApi: BoardPickupApi = {
  machines: () => [{ id: 'laptop', name: 'laptop' }, { id: 'build', name: 'build' }],
  kinds: () => ['claude-code', 'codex'],
  read: async () => ({ enabled: true, nodeIds: ['laptop'], agentKinds: ['codex'], active: true, inactiveReason: '' }),
  save: async (_p, next) => ({ ...next, active: true, inactiveReason: '' }),
  mark: async () => {},
};
const pickupBoard: BoardModel = {
  ...board, reviewEnabled: true,
  tasks: [
    { ...board.tasks[0]!, taskId: 't1', pickup: true },
    { ...board.tasks[1]!, taskId: 't2' },
    { ...board.tasks[2]!, taskId: 't3', pickup: true, pickedUp: { atMs: AT - 3 * 60_000 } },
  ],
};
const chatNotices: NoticeRowModel[] = [
  { id: 'n2', channel: '#ops', title: 'Ship the settings form', project: board.project, atMs: AT - 60_000 },
  { id: 'n1', channel: '#ops', project: board.project, atMs: AT - 40 * 60_000 },
];
const chatMessages: MessageModel[] = [{ from: 'codex', to: '#ops', body: 'The release notes are ready for a look.', atMs: AT - 5 * 60_000, crossMachine: false }];

// ADR-0114 Amendment B (B5): a plugin's prepared prompt waiting in a chat agent's box, marked with the plugin's name; for an agent that
// acts without asking the line is in the risk colour. Each box is its own agent, so both themes of the gallery show one.
function PluginDraftDemo({ risky }: { risky?: boolean }) {
  const id = `polish/plugin-${useId()}`;
  useEffect(() => {
    drafts.put(id, risky ? 'Delete the build folder, then run the release script.' : 'Run the login tests again and tell me which ones fail.', { name: 'Test helper', dev: false });
  }, [id, risky]);
  return <PromptBox agent={chatAgent({ id, ...(risky ? { session: session('bypassPermissions') } : {}) })} source={idle} send={async () => true} choose={async () => true} />;
}

// ADR-0155: a project's Team tab as its owner sees it: the leader running, a reviewer that runs again under a run the role is not given to, a developer on a machine that is
// offline, a role held by an agent this window does not show, and one more running agent with no role yet (it can be chosen).
const teamRun = (byte: number) => new Uint8Array(16).fill(byte);
const teamHex = (byte: number) => runHex(teamRun(byte)) ?? '';
const teamSample: TeamV = { projectId: 'auth', writer: '', version: '7', members: [
  { identity: { node: 'laptop', agent: 'a1', firstRun: teamHex(1) }, role: 'leader', boundRun: teamHex(11) },
  { identity: { node: 'laptop', agent: 'a2', firstRun: teamHex(2) }, role: 'reviewer' },
  { identity: { node: 'build', agent: 'a3', firstRun: teamHex(3) }, role: 'developer', boundRun: teamHex(13) },
  { identity: { node: 'build', agent: 'a9', firstRun: teamHex(9) }, role: 'communications' },
],
// t-2128: the owner allowed the leader to create and give tasks, also to agents that act without asking, for three more hours.
grant: { leader: { node: 'laptop', agent: 'a1', firstRun: teamHex(1) }, boundRun: teamHex(11), actions: ['create', 'give'], includeSkipPermissions: true,
  issuedAtMs: Date.now() - 3_600_000, expiresAtMs: Date.now() + 3 * 3_600_000, signerDeviceId: 'web-01' } };
const teamSource: TeamSource = {
  // t-2128 follow-up: build does not trust the device that gave the permission, so the Team tab says it is not in force there.
  trusted: new Map([['laptop', ['web-01']], ['build', ['web-02']]]),
  teams: new Map([[teamKey('auth', ''), teamSample]]),
  // `?demo-no-mail` (screenshots only, t-6332 slice C): how mail reaches each member's live run.
  // t-6402: there, codex · teal's run ended by itself and a message may start it again.
  agents: (demoNoMail() ? (a: AgentTileModel[]) => withDemoReach(a).map((x) => x.id === 'laptop/a2'
    ? { ...x, closed: true, state: 'finished' as const, meshReach: { reach: 'resume', reason: '' } } : x) : (a: AgentTileModel[]) => a)([
    chatAgent({ id: 'laptop/a1', projectId: 'auth', firstRunId: teamHex(1), runId: teamRun(11), state: 'working' }),
    chatAgent({ id: 'laptop/a2', projectId: 'auth', name: 'codex · teal', kind: 'codex', accent: 'var(--agent-teal)', firstRunId: teamHex(2), runId: teamRun(12) }),
    chatAgent({ id: 'build/a3', projectId: 'auth', name: 'claude · violet', accent: 'var(--agent-violet)', machine: 'build', machineId: 'build', firstRunId: teamHex(3), runId: teamRun(13) }),
    chatAgent({ id: 'laptop/a4', projectId: 'auth', name: 'codex · rose', kind: 'codex', accent: 'var(--agent-rose)', firstRunId: teamHex(4), runId: teamRun(14) }),
  ]),
  online: new Set(['laptop']),
  speaks: () => true,
  send: async () => {},
  // ADR-0156 decision 10 (t-2156): this demo's writer acts on move_on_quota, so the permission dialog offers it (unticked).
  grants: { offered: () => true, movesOnQuota: () => true, sign: async () => undefined },
};
const teamBoard: BoardModel = { projectId: 'auth', project: 'auth-service', folders: [], tasks: [], leases: [] };
// ADR-0174: build kept the team at version 12 while your Agora lost versions and states 9.
const keptSample: TeamRefusalV[] = [{ projectId: 'auth', node: 'build', kept: '12', hub: '9', sinceMs: AT - 600_000 }];
// ADR-0155 point 11 (t-2983): Team's guide section with the guide shared, and an agent whose kind cannot load shared skills, named with
// the line for the project's instruction file.
const guideShared: SharedSource = {
  list: async () => [{ ...guideItem(), hash: 'g', issuedMs: 1, signer: 'web-1', scope: { projectId: '', kinds: [] }, refused: [] } as SharedItem],
  publish: async () => ({ ok: true as const }),
  remove: async () => ({ ok: true as const }),
};
const guideAgents = [chatAgent({ id: 'laptop/a5', projectId: 'auth', name: 'wrongstack · amber', kind: 'wrongstack', accent: 'var(--agent-amber)',
  notGivenItems: [{ name: 'agora-mesh', code: 'kind_takes_no_skills' }] })];
// ADR-0155 point 10: the same project's Board, each card with its holder's role, and the filter by role.
const teamCard = (id: string, title: string, status: BoardTaskModel['status'], holder?: { id: string; name: string; kind: string; accent: string }): BoardTaskModel => ({
  id: `auth/${id}`, taskId: id, title, status, owner: holder?.name ?? '',
  ...(holder ? { ownerId: holder.id, ownerAvatar: { kind: holder.kind, accent: holder.accent }, ownerState: 'idle' as const } : {}) });
const teamHolder = (id: string) => { const a = teamSource.agents.find((x) => x.id === id)!; return { id, name: a.name, kind: a.kind ?? 'claude', accent: a.accent }; };
const teamTasksBoard: BoardModel = { ...teamBoard, tasks: [
  teamCard('t1', 'Split the token refresh into its own module', 'open'),
  teamCard('t2', 'Plan the session store migration', 'claimed', teamHolder('laptop/a1')),
  teamCard('t3', 'Move sessions to the new store', 'claimed', teamHolder('build/a3')),
  teamCard('t4', 'Try the login page on a phone', 'claimed', teamHolder('laptop/a4')),
  teamCard('t5', 'Check the rate limiter change', 'done', teamHolder('laptop/a2')),
] };

// t-5807: the Team map's sample: the same agents with model and effort, the same board with the files they hold.
const teamMapFleet = teamSource.agents.map((agent, i) => ({ ...agent, model: ['opus 5.5', 'gpt-5.5', 'sonnet 5.5', 'gpt-5.5'][i], effort: ['high', 'medium', 'high', 'low'][i] }));
const teamMapBoard: BoardModel = { ...teamTasksBoard, leases: [
  { path: 'src/session/store.rs', holder: 'claude · violet', holderId: 'build/a3', expiresAtMs: Date.now() + 600_000 },
  { path: 'src/session/mod.rs', holder: 'claude · violet', holderId: 'build/a3', expiresAtMs: Date.now() + 600_000 },
  { path: 'docs/sessions.md', holder: 'claude · amber', holderId: 'laptop/a1', expiresAtMs: Date.now() + 600_000 },
] };

// t-2126 (ADR-0155 point 10): the Team tab in a window that can start agents: Start an agent with a role, and three agents started from a
// role preset: one still starting, one waiting to connect, one there for the owner to give it the role.
const startBoard: BoardModel = { projectId: 'auth-start', project: 'auth-service', folders: [], tasks: [], leases: [] };
const startTeam: TeamV = { projectId: 'auth-start', writer: '', version: '3', members: [
  { identity: { node: 'laptop', agent: 'a1', firstRun: teamHex(1) }, role: 'leader', boundRun: teamHex(11) },
] };
const startSource: TeamSource = { ...teamSource, grants: undefined, teams: new Map([[teamKey('auth-start', ''), startTeam]]), agents: [
  chatAgent({ id: 'laptop/a1', projectId: 'auth-start', firstRunId: teamHex(1), runId: teamRun(11), state: 'working' }),
  chatAgent({ id: 'laptop/a5', projectId: 'auth-start', name: 'codex · teal', kind: 'codex', accent: 'var(--agent-teal)', firstRunId: teamHex(5), runId: teamRun(15) }),
  chatAgent({ id: 'laptop/a6', projectId: 'auth-start', name: 'claude · violet', accent: 'var(--agent-violet)', firstRunId: teamHex(6) }),
] };
const startGive: GiveApi = { ...give, start: {
  projects: [{ node: 'laptop', projectId: 'auth-start', label: 'auth-service', path: '~/src/auth-service' }],
  machines: [glanceMachine('laptop', 'laptop', true)],
  loadKinds: async () => [],
  inspect: async (_n, path) => ({ path, projectId: 'auth-start', gitRoot: path, branch: 'main', portable: false }),
  launch: async () => ({ agentId: 'a8' }),
} };
noteRoleStart('laptop/a5', startBoard, 'reviewer');
noteRoleStart('laptop/a6', startBoard, 'developer');
noteRoleStart('laptop/a7', startBoard, 'board_keeper');

// t-4156: how long a request waited and has left, under its card's title; the second is in its last minute (the needs colour). The visual
// pins the clock, so the times read the same in every run.
const askedAt = Date.now();
const waitedAsk: ApprovalModel = { ...ask, id: 'polish/2', localId: '2', machineName: 'laptop', requestedAtMs: askedAt - 4 * 60_000, expiresAtMs: askedAt + 2 * 60_000 };
const lastMinuteAsk: ApprovalModel = { ...ask, id: 'polish/3', localId: '3', agentName: 'codex · teal', action: 'write_file', detail: 'src/login.rs', machineName: 'build-box', requestedAtMs: askedAt - 9 * 60_000, expiresAtMs: askedAt + 45_000 };

const giveRefusal = (taskId: string, code: string, atMs: number) => ({ projectId: 'github.com/acme/shop', node: 'build', agentId: 'a-3', taskId, code, atMs });
const flowEndSample: FlowEndsUi = {
  ends: [
    { key: 'end-1', at: 'auth', sha: 'aa', projectId: 'auth', name: 'bugs', over: false, endsAtMs: AT + 2 * 3_600_000, sinceMs: AT, tasks: 2 },
    { key: 'end-2', at: 'auth', sha: 'bb', projectId: 'auth', name: 'docs', over: true, endsAtMs: AT, sinceMs: AT, tasks: 1 },
    { key: 'end-3', at: 'auth', sha: 'cc', projectId: 'auth', name: 'release', over: false, endsAtMs: AT + 9 * 3_600_000, sinceMs: 0, tasks: 1, paused: { task: 'Fix the login redirect', why: 'refused' } },
  ],
  onOpen: () => {},
};

const giveRefusedSample: GiveNoticesUi = {
  notices: [
    { key: 'give-1', refusal: giveRefusal('t-42', 'approval.grant_required', AT), agent: 'claude · amber', machine: 'build', task: 'Write the release notes' },
    { key: 'give-2', refusal: giveRefusal('t-43', 'agent.busy', AT - 60_000), agent: 'claude · amber', machine: 'build' },
  ],
  onAllow: () => {},
  onDismiss: () => {},
};

export function PolishGallery() {
  return (
    <div data-polish className="grid grid-cols-1 gap-4">
      <div data-polish-chat="idle" className="h-[22rem] max-w-2xl"><PromptBox agent={chatAgent({})} source={idle} send={async () => true} choose={async () => true} /></div>
      <div data-polish-chat="old-turn" className="h-[26rem] max-w-2xl">
        <PromptBox agent={chatAgent({ id: 'polish/old-turn', state: 'needs-you' })} source={oldTurn} send={async () => true} />
      </div>
      <div data-polish-chat="stop-turn" className="h-[22rem] max-w-2xl">
        <ChatActionsContext.Provider value={pendingStop}><PromptBox agent={chatAgent({ id: 'polish/stop-turn', state: 'working' })} source={stopTurnSample} send={async () => true} /></ChatActionsContext.Provider>
      </div>
      {/* Taller on a phone: the pinned request card is taller there, and the log above it still shows an entry whole. */}
      <div data-polish-chat="needs-you" className="h-[26rem] max-w-2xl max-md:h-[32rem]">
        <PromptBox agent={chatAgent({ id: 'polish/needs', state: 'needs-you' })} source={asking} send={async () => true} choose={async () => true} approvals={<ApprovalBanner approval={ask} onResolve={() => {}} pinned />} />
      </div>
      {/* #1082: a pane too short for the card and the conversation: the request is one row (Allow and Deny beside the whole ask where it
          fits; on a phone the title and Review, which opens the card). A little taller on a phone, still short, so its log shows an entry. */}
      <div data-polish-chat="short" className="h-[20rem] max-w-2xl max-md:h-[24rem]">
        <PromptBox agent={chatAgent({ id: 'polish/needs', state: 'needs-you' })} source={asking} send={async () => true} choose={async () => true} approvals={<ApprovalBanner approval={ask} onResolve={() => {}} pinned />} />
      </div>
      <div data-polish-chat="plugin-draft" className="h-[24rem] max-w-2xl max-md:h-[30rem]"><PluginDraftDemo /></div>
      <div data-polish-chat="plugin-draft-risky" className="h-[24rem] max-w-2xl max-md:h-[30rem]"><PluginDraftDemo risky /></div>
      <div data-polish-chat="acts-freely" className="h-[24rem] max-w-2xl"><PromptBox agent={chatAgent({ id: 'polish/free', session: session('bypassPermissions') })} source={free} send={async () => true} choose={async () => true} /></div>
      <div data-polish-board className="flex h-[26rem] max-w-4xl flex-col overflow-hidden rounded-l border border-line" aria-label={t('board-view-title', { name: board.project })}>
        <AgentMenuContext.Provider value={openAgent}><GiveContext.Provider value={give}><BoardEditContext.Provider value={boardEditing}><BoardColumns board={board} /></BoardEditContext.Provider></GiveContext.Provider></AgentMenuContext.Provider>
      </div>
      <FlowContext.Provider value={galleryFlows}>
        <div data-polish-flow-board className="flex h-[26rem] max-md:h-[46rem] max-w-4xl flex-col overflow-hidden rounded-l border border-line">
          <AgentMenuContext.Provider value={openAgent}><BoardEditContext.Provider value={flowBoardEditing}><BoardColumns board={flowBoard} onOpenFlow={() => {}} /></BoardEditContext.Provider></AgentMenuContext.Provider>
        </div>
        {new URLSearchParams(location.search).get('demo-flow') === 'paused' && <div className="max-w-4xl">
          <div data-polish-phone-flow className="max-w-sm">
            <FlowPage phone board={{ ...flowBoard, tasks: flowBoard.tasks.map((task) => task.taskId === 't3'
              ? { ...task, flowRun: { ...flowRuns.get(2)!, state: 'paused', pausedWhy: 'checkout' } } : task) }} />
          </div>
          <FlowContext.Provider value={{ ...galleryFlows, untrusted: () => ['Laptop', 'Build server'], standsStill: () => true }}>
            <div data-polish-flow-untrusted className="mt-3 max-w-sm"><BoardFlowLine flowKey="polish-flow" tasks={flowBoard.tasks} onOpen={() => {}} /><FlowPage phone board={flowBoard} />
              <TaskFlowSection flowKey="polish-flow" task={{ id: 'refused', title: '', flowRun: { ...flowRuns.get(2)!, stepId: 'give-developer', state: 'waiting' } }} /></div>
          </FlowContext.Provider>
          <FlowContext.Provider value={{ ...manyFlows, untrusted: () => ['Laptop', 'Build server'], standsStill: () => true }}>
            <div data-polish-flows-untrusted className="mt-3 max-w-sm"><BoardFlowLine flowKey="polish-flow" tasks={flowBoard.tasks} onOpen={() => {}} /></div>
          </FlowContext.Provider>
          {/* t-17233: a check that waits while the machine it runs on is not connected, on a card's line and in its details. */}
          <FlowContext.Provider value={{ ...galleryFlows, offlineHolder: () => 'Build server' }}>
            <div data-polish-flow-check-offline className="mt-3 grid max-w-sm gap-2"><FlowRunLine flowKey="polish-flow" run={waitingCheck} ownerId="laptop/a2" />
              <TaskFlowSection flowKey="polish-flow" task={{ id: 'check', title: '', ownerId: 'laptop/a2', flowRun: waitingCheck }} /></div>
          </FlowContext.Provider>
          <TaskFlowSection flowKey="polish-flow" task={{ id: 'paused', title: '', flowRun: { ...flowRuns.get(2)!, state: 'paused', pausedWhy: 'lost', lastNote: flowRuns.get(1)!.lastNote } }} />
        </div>}
        <div data-polish-flow-page className="@container max-w-4xl"><FlowPage board={flowBoard} /></div>
      </FlowContext.Provider>
      <FlowContext.Provider value={fixedFlowSource('polish-flow', AT, { flow: { ...localFlow, atOnce: 5 } })}>
        <div data-polish-flow-hand className="@container max-w-4xl"><BoardReviewContext.Provider value={reviewDepsReview}><FlowPage phone board={{ ...flowBoard, tasks: [
          { ...flowBoard.tasks[0]!, taskId: 't-41', title: 'Document key rotation', status: 'review', review: { state: 'pending', revision: 1 }, owner: 'Deniz', flowRun: flowRuns.get(5)! },
          { ...flowBoard.tasks[1]!, taskId: 't-42', title: 'Check the login page', owner: 'Ada', flowRun: { ...flowRuns.get(2)!, state: 'paused', pausedWhy: 'lost' } },
          { ...flowBoard.tasks[2]!, taskId: 't-43', title: 'Sort search results', owner: 'Mert', flowRun: flowRuns.get(2)! },
        ] }} /></BoardReviewContext.Provider></div>
      </FlowContext.Provider>
      <FlowContext.Provider value={localFlows}>
        <div data-polish-flow-local className="flex h-[26rem] max-w-4xl flex-col overflow-hidden rounded-l border border-line">
          {/* No editing here: a signed-in window's own would give the cards Details. */}
          <AgentMenuContext.Provider value={openAgent}><BoardEditContext.Provider value={undefined}><BoardColumns board={localFlowBoard} /></BoardEditContext.Provider></AgentMenuContext.Provider>
        </div>
      </FlowContext.Provider>
      <FlowContext.Provider value={manyFlows}>
        <div data-polish-flow-many className="grid max-w-4xl gap-3">
          <BoardFlowLine flowKey="polish-flow" tasks={flowBoard.tasks} onOpen={() => {}} />
          <div className="@container"><FlowPage board={flowBoard} /></div>
        </div>
      </FlowContext.Provider>
      <div data-polish-notices className="grid max-w-3xl grid-cols-1 gap-4 md:grid-cols-2">
        <BoardNoticesContext.Provider value={noticesApi}><BoardPickupContext.Provider value={pickupApi}><SharedBoards boards={[noticeBoard]} /></BoardPickupContext.Provider></BoardNoticesContext.Provider>
        <div className="rounded-l border border-line bg-surface-1 p-2"><TeamChat messages={chatMessages} notices={chatNotices} now={AT} /></div>
      </div>
      <div data-polish-flow-review className="flex h-[38rem] max-w-4xl flex-col gap-2 overflow-hidden rounded-l border border-line">
        <ReviewsWait reviews={reviewQueue([flowReviewPair])} />
        <BoardReviewContext.Provider value={reviewDepsReview}><BoardColumns board={flowReviewPair} /></BoardReviewContext.Provider>
      </div>
      <div data-polish-review-deps className="flex h-[34rem] max-w-4xl flex-col overflow-hidden rounded-l border border-line">
        <BoardReviewContext.Provider value={reviewDepsReview}><BoardEditContext.Provider value={reviewDepsEditing}><BoardColumns board={reviewDepsBoard} /></BoardEditContext.Provider></BoardReviewContext.Provider>
      </div>
      <div data-polish-pickup className="flex h-[26rem] max-w-4xl flex-col overflow-hidden rounded-l border border-line">
        <BoardPickupContext.Provider value={pickupApi}><BoardColumns board={pickupBoard} /></BoardPickupContext.Provider>
      </div>
      <div data-polish-team className="max-w-3xl rounded-l border border-line bg-surface-raised">
        <TeamContext.Provider value={teamSource}><ProjectTeam board={teamBoard} machines={[{ id: 'laptop', name: 'laptop' }, { id: 'build', name: 'build' }]} /></TeamContext.Provider>
      </div>
      {/* t-17060: Set up a flow, a part whose agent runs again under a run its role is not given to (codex · teal above). */}
      <div data-polish-part-again className="flex max-w-3xl flex-wrap gap-2">
        <TeamContext.Provider value={teamSource}>
          <PartRunAgain flowKey="auth" binding={{ slot: 'reviewer', role: 'reviewer' }} />
          <RunningRole flowKey="auth" role="reviewer" disabled={false} fallback={null} assign={async (_, give) => { await give(); }} />
        </TeamContext.Provider>
      </div>
      {/* ADR-0174: a machine keeps a newer team of the shared project than your Agora: on its row, and on the project's Team tab. */}
      <div data-polish-kept-team className="grid max-w-3xl gap-4">
        <section className="kit-card min-w-0 gap-2" data-polish-kept-machine>
          <h3 className="m-0 text-sm font-semibold normal-case tracking-normal">build</h3>
          <MachineKeptTeams kept={keptSample} machine="build" />
        </section>
        <div className="rounded-l border border-line bg-surface-raised" data-polish-kept-tab>
          <TeamContext.Provider value={{ ...teamSource, refusals: new Map([['auth', new Map(keptSample.map((r) => [r.node, r]))]]) }}>
            <ProjectTeam board={teamBoard} machines={[{ id: 'laptop', name: 'laptop' }, { id: 'build', name: 'build' }]} />
          </TeamContext.Provider>
        </div>
      </div>
      {/* ADR-0155 Amendment B: a give the leader made waits for the owner's OK to type into the agent, in Needs you; and one refused for
          a reason the window does not know, said plainly with nothing offered. */}
      <div data-polish-give-refused className="grid max-w-md gap-2">
        <GiveNotices.Provider value={giveRefusedSample}><GiveRefusedCards /></GiveNotices.Provider>
      </div>
      {/* t-17060: a report that waits for the person, in the side panel's Needs you. */}
      <div data-polish-reviews-wait className="max-w-md"><ReviewsWait reviews={reviewQueue([reviewDepsBoard])} /></div>
      {/* t-15686: a flow of the owner's that ends soon, one that has ended, and one that stands still at a task, in Needs you. */}
      <div data-polish-flow-end className="grid max-w-md gap-2">
        <FlowEnds.Provider value={flowEndSample}><FlowEndCards /></FlowEnds.Provider>
      </div>
      <div data-polish-clipboard className="max-w-sm rounded-l border border-line bg-surface-1 p-3">
        <ClipboardPanel now={AT} store={clipboardSample} shared={clipboardShared} fixedTargets={clipboardTargets} />
      </div>
      <div data-polish-clipboard-setup className="max-w-sm rounded-l border border-line bg-surface-1 p-3">
        <ClipboardPanel now={AT} store={clipboardEmpty} shared={clipboardSetup} fixedTargets={clipboardTargets} />
      </div>
      <div data-polish-team-guide className="max-w-3xl">
        <GuideSection source={guideShared} projectId="auth" agents={guideAgents} />
      </div>
      <div data-polish-team-start className="max-w-3xl rounded-l border border-line bg-surface-raised">
        <GiveContext.Provider value={startGive}><TeamContext.Provider value={startSource}><ProjectTeam board={startBoard} machines={[{ id: 'laptop', name: 'laptop' }]} /></TeamContext.Provider></GiveContext.Provider>
      </div>
      {/* t-5807: the Map's Team tab for the same team: the owner, the leader, a column per role and the agent with no role. */}
      <div data-polish-team-map className="flex h-[46rem] max-w-5xl flex-col overflow-hidden rounded-l border border-line">
        <TeamContext.Provider value={teamSource}><TeamMap fleet={teamMapFleet} boards={[teamMapBoard]} onOpen={() => {}}
          machines={[glanceMachine('laptop', 'laptop', true), glanceMachine('build', 'build', false)]} /></TeamContext.Provider>
      </div>
      <div data-polish-team-board className="flex h-[26rem] max-w-4xl flex-col overflow-hidden rounded-l border border-line">
        <TeamContext.Provider value={teamSource}><BoardColumns board={teamTasksBoard} /></TeamContext.Provider>
      </div>
      <div data-polish-usage className="max-w-sm rounded-l border border-line bg-surface-1 p-4">
        {/* ADR-0156 slice 2 (t-2155): the owner put laptop's Codex plan in group team-max. */}
        <QuotaGroupWordsContext.Provider value={[{ machine: 'laptop', kind: 'codex', account: '', group: 'team-max' }]}>
          <QuotaProvider obs={quota} machines={new Map([['laptop', 'laptop'], ['build', 'build']])} fixedNow={AT}><SideUsage fleet={usageFleet} machines={usageMachines} /></QuotaProvider>
        </QuotaGroupWordsContext.Provider>
      </div>
      <div data-polish-quota className="grid max-w-lg gap-4">
        <QuotaProvider obs={quotaGallery} machines={quotaGalleryNames} fixedNow={AT}>
          <QuotaGroupWordsContext.Provider value={[
            { machine: 'laptop', kind: 'codex', account: '', group: 'team-max' },
            { machine: 'build', kind: 'codex', account: '', group: 'team-max' },
          ]}>
            <QuotaSection fleet={usageFleet} machines={usageMachines} />
          </QuotaGroupWordsContext.Provider>
          <div className="grid gap-3 rounded-m border border-line bg-surface-1 p-3" data-polish-agent-quota>
            <div className="flex items-center justify-between">
              <strong>{usageFleet[1]?.name}</strong>
              {usageFleet[1] && <AgentQuotaButton agent={usageFleet[1]} className="phone-iconbtn" />}
            </div>
            {usageFleet[1] && <AgentQuotaDetails agent={usageFleet[1]} />}
            {usageFleet[0] && <AgentQuotaDetails agent={usageFleet[0]} />}
          </div>
        </QuotaProvider>
      </div>
      <div data-polish-asks className="grid max-w-2xl gap-3">
        <ApprovalCard approval={waitedAsk} onResolve={() => {}} />
        <ApprovalCard approval={lastMinuteAsk} onResolve={() => {}} />
      </div>
      {/* t-5444: the hub was updated under an open window: the part that could not load, and the window's one toast. */}
      <div data-polish-updated className="grid max-w-2xl grid-cols-1 gap-3">
        <div className="h-40 rounded-l border border-line bg-surface-0"><PartUpdated /></div>
        <UpdatedToast inline onClose={() => {}} />
        <p className="m-0 text-sm"><LinuxUpdateCheck /></p>
        {/* t-13424: before Reload, a chat left whose waiting images a reload would not keep, with the way to it. */}
        <UpdatedToast inline onClose={() => {}} notKept={['prompt:gallery/agent-1']} agents={[{ id: 'gallery/agent-1', name: 'claude · amber' }]} onOpen={() => {}} />
      </div>
      {/* t-5406: the top bar's link chips; "Catching up" only while the link is live and the window is behind. */}
      <div data-polish-link className="flex flex-wrap items-center gap-2"><LinkChip state="connecting" /><LinkChip state="offline" /><LinkChip state="behind" /></div>
    </div>
  );
}
