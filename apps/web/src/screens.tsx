import { StartApproval } from './components/StartApproval';
import type { AgentUpdates, MachineKind } from './components/MachineAgentUpdates';
import type { WorkspaceActions } from './components/WorkspaceCleanup';
import type { UpdateActions } from './net/nodeUpdate';
import type { InstallActions } from './components/AgentInstall';
import { actionBytes, type InstallAction, type InstallFinished } from './net/agentInstall';
import type { SelfUpdateActions, SelfUpdates } from './components/AgentSelfUpdate';
import { actionBytes as selfUpdateActionBytes, addLine, SELF_UPDATE_CAPABILITY, type SelfUpdateAction, type SelfUpdateFinished, type SelfUpdateLine } from './net/agentSelfUpdate';
import { HelperGrants, type HelperGrant } from './components/HelperGrants';
import { BrowserNotice } from './components/BrowserNotice';
import { OpenUrlNotice } from './components/OpenUrlNotice';
import { applyBrowserSeen } from './net/browsers';
import { applyOffer } from './net/openUrl';
import type { PreviewActions, PreviewState } from './layout/panels';
import { DeviceRequest } from './components/DeviceRequest';
import { HubRecordCard } from './components/HubRecordCard';
import { SignInRequest } from './components/SignInRequest';
import { PairCardView, PairRequest } from './components/PairRequest';
import { initialPairCard } from './components/pairChoice';
import { ApprovalBanner } from './components/ApprovalBanner';
import { SkipApproval } from './components/SkipApproval';
import { AgentAddress } from './components/AgentAddress';
import { type Mode } from './themes/store';
import { PromptBox } from './components/PromptBox';
import type { ChatSource } from './net/chat';
import { demoConversation, demoRichConversation } from './demoChat';
import { ChatActionsContext } from './components/chatActions';
import { AgentTile } from './components/AgentTile';
import { FinishedMark } from './components/FinishedMark';
import { finishedMarks } from './net/finished';
import { FleetEmpty } from './components/FleetConsole';
import { ApprovalCard } from './components/ApprovalCard';
import type { AccountRow } from './net/accounts';
import type { SessionRow } from './net/sessions';
import { StartAgent, type KindChoice } from './components/StartAgent';
import { AttentionStrip } from './components/AttentionStrip';
import { when } from './net/time';
import { NetworkView } from './components/NetworkView';
import { machinePartHash, machinesHash } from './net/paletteExtras';
import { MACHINE_PARTS, MACHINE_PART_KEYS, machineItem, type MachinePart } from './shell/machineItem';
import { visible } from './net/hidden';
import { AutoTakeoverDialog, AutoTakeoverStrip } from './components/AutoTakeover';
import type { AutoTakeoverHost } from './net/autoTakeover';
import { StartGrantConfirm, StartGrantDialog, StartGrantLines, type StartGrantAsk } from './components/StartGrants';
import { setStartGrantAccess, START_GRANT_CAPABILITY, type StartGrantAccess, type StartGrantInForce } from './net/startGrant';
import type { PairingUi } from './components/Pairing';
import { StateBadge } from './components/StateBadge';
import { Suspense } from 'react';
import { PartBoundary, lazyPart } from './components/UpdatedNotice';
const KitGallery = lazyPart(() => import('./components/kit/KitGallery').then(m => ({ default: m.KitGallery })));
const PolishGallery = lazyPart(() => import('./components/PolishGallery').then(m => ({ default: m.PolishGallery })));
import { AgentAvatar, Button, DetailTabs, Pill, StatusMark } from './components/kit';
import { OsTile } from './components/machineFacts';
import { offlineWord } from './components/JoinAgain';
import type { ApprovalModel, MachineModel, MessageModel } from './net/view';
import { ScreenPasswordSettings } from './components/Locks';
import type { IdleMinutes } from './net/idle';
import { GALLERY_NOW as MACHINES_NOW, loadedDemo, useDemo } from './demoData';
import { JobActionsContext, type JobActions } from './components/jobActions';
import { MachineJobs } from './components/DeferredMachineJobs';

/** ADR-0197 (t-12005): the gallery's job actions: its own tail, and a cancel that sends nothing. */
const GALLERY_JOB_ACTIONS: JobActions = { tail: async () => ({ tail: loadedDemo().galleryJobTail, cut: true }), cancel: async () => {} };
import { forgetSkipCapable, markSkipCapable } from './net/skipApproval';
import { SessionBar } from './components/SessionBar';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { SettingsSheet } from './pages/SettingsScreens';
import type { SettingsHost } from './shell/place';
import { settingsTarget, type SettingsSection } from './shell/places/settings/sections';
import { t } from './i18n';
import { type AgentTileModel, type UiState, needsAttention } from './model';
import { GALLERY_NOW, PanelGallery } from './components/PanelGallery';
import { PageFrame } from './pages/PageFrame';
import { DevicePage } from './settings/DeferredSettings';
import { SignInCard } from './pages/SignIn';
import { BoardRecoverContext, BoardRecoverNotice } from './components/BoardRecover';
import { BoardColumns } from './components/BoardView';
import type { BoardRecoverApi } from './net/boardRecover';
import { ProjectQuotaDialog } from './components/ProjectQuota';
import type { ProjectQuota, ProjectQuotaAccess } from './net/projectQuota';
import { ProjectQuotaViewDialog, RouteAdviceSection } from './components/ProjectQuotaView';
import { GiveContext, type GiveApi } from './components/GiveTask';
import { CheckpointSection } from './components/TaskCheckpoint';
import type { BoardModel, BoardTaskModel } from './net/view';
import { adviceOf, quotaViewOf, type QuotaViewAccess } from './net/quotaView';

// The pages live in `pages/`; their old import path stays.
export { AuditPage, DevicePage } from './settings/DeferredSettings';
export type { MyDevice } from './pages/DevicePage';
export { Focus } from './pages/Focus';
export { SignInCard, SignInPage } from './pages/SignIn';



// The team chat in the gallery: a long message cut to two lines, a helper's first prompt with line breaks, one between machines and one
// only another machine recorded. Times are before the gallery's fixed clock.
const minAgo = (n: number) => GALLERY_NOW - n * 60_000;
const demoMessages: MessageModel[] = [
  { from: 'codex · teal', fromId: 'a2', to: 'claude · amber', atMs: minAgo(1), crossMachine: false,
    body: 'Fine. While you are there: the expiry check compares against SystemTime::now() inside is_expired, which makes it impossible to test deterministically, so I would pass the clock in. Also the token lifetime is hardcoded as 3600 seconds in issue(), but the spec says fifteen minutes.' },
  { from: 'claude · amber', fromId: 'a1', to: 'codex · rose', atMs: minAgo(2), crossMachine: false,
    body: 'Write unit tests for src/auth.rs.\n\nCover these cases:\n1. A token exactly at its expiry is still valid.\n2. A token one second past its expiry is refused.' },
  { from: 'claude · amber', fromId: 'a1', to: 'wrongstack · rose', toMachine: 'Windows PC', atMs: minAgo(3), crossMachine: true, body: 'I am taking src/auth.rs. Please stay out of it until I am done.' },
  // A copy only another machine than the sender's recorded (a receiver's channel copy, or one a node wrote for another): it says who.
  { from: 'desktop/claude · rose', to: 'codex · teal', toMachine: 'Build server', atMs: minAgo(4), crossMachine: true, via: 'laptop', body: '[#ops] Deploy is done.' },
];

const STATES: UiState[] = ['working', 'needs-you', 'finished', 'idle', 'unknown'];

// ADR-0058: a chat agent that reported its modes, models, context and cost, and a conversation with a notice in it.
// t-10828: the gallery's samples built on the demo data are made at their first use, once it is loaded (demoData.ts), not at import.
const once = <T,>(make: () => T): (() => T) => { let made: { value: T } | undefined; return () => (made ??= { value: make() }).value; };
const demoChatAgent = once((): AgentTileModel => ({
  ...(loadedDemo().demoAgents[0] as AgentTileModel), id: 'demo/chat', terminal: false, state: 'working', tokens: 78_300, startedMs: Date.now() - 754_000,
  session: {
    modes: [{ id: 'build', name: 'Build', description: '', skipsPermissions: false }, { id: 'plan', name: 'Plan', description: 'No edits', skipsPermissions: false },
      { id: 'bypassPermissions', name: 'Bypass Permissions', description: '', skipsPermissions: true }],
    models: [{ id: 'provider/model-large', name: 'Model Large', description: '', skipsPermissions: false }, { id: 'provider/model-small', name: 'Model Small', description: '', skipsPermissions: false }],
    currentMode: 'build', currentModel: 'provider/model-large', contextTokens: 61_400, contextWindow: 200_000,
  },
}));
const demoChat: ChatSource = {
  connect(onLines) {
    onLines(demoConversation(), true);
    return { close() {} };
  },
};
// ADR-0090: an agent whose node offers settings and slash commands, and a conversation that has thinking, calls with a status, a plan with
// step status, a request for permission and a prompt waiting behind the turn.
const choice = (id: string, name: string, skips = false) => ({ id, name, description: '', skipsPermissions: skips });
const demoRichAgent = once((): AgentTileModel => ({
  ...demoChatAgent(), id: 'demo/rich',
  session: {
    ...(demoChatAgent().session as NonNullable<AgentTileModel['session']>), contextTokens: 62_000,
    config: [
      { id: 'mode', name: 'Mode', description: '', category: 'mode', type: 'select', current: 'plan', skipsPermissions: false, choices: [choice('plan', 'Plan'), choice('build', 'Build'), choice('yolo', 'Bypass Permissions', true)] },
      { id: 'model', name: 'Model', description: '', category: 'model', type: 'select', current: 'large', skipsPermissions: false, choices: [choice('large', 'Opus 5.5'), choice('small', 'Haiku 5')] },
      { id: 'effort', name: 'Effort', description: '', category: 'thought_level', type: 'select', current: 'high', skipsPermissions: false, choices: [choice('low', 'Low'), choice('medium', 'Medium'), choice('high', 'High')] },
      { id: 'compact', name: 'Auto compact', description: '', category: 'custom', type: 'boolean', current: 'true', skipsPermissions: false, choices: [] },
    ],
    commands: [{ name: 'review', description: 'Review the changes in this folder', inputHint: '' }, { name: 'compact', description: 'Summarise the conversation to free context', inputHint: 'what to keep' }, { name: 'init', description: 'Write a project guide', inputHint: '' }],
  },
}));
const demoRich: ChatSource = {
  connect(onLines) {
    onLines(demoRichConversation(), true);
    return { close() {} };
  },
};

// ADR-0059: the start window with a kind that offers "Don't ask", for the gallery (nothing is sent anywhere).
// ADR-0069: and one whose program the machine cannot find, named in the explanation.
const demoKinds: KindChoice[] = [
  // ADR-0066: Codex takes a model (any name the tool knows) and an effort (a list, with the tool's own default shown).
  // t-4533: with its accounts and earlier conversations, so the start window shows all three columns full.
  { kind: 'codex', name: 'Codex', installed: true, level: 2, accounts: true, sessions: true, options: [{ id: 'skip-permissions', label: 'option-skip-permissions', skipsPermissions: true }],
    settings: [{ id: 'model', label: 'setting-model', values: [], defaultValue: '' }, { id: 'effort', label: 'setting-effort', values: ['low', 'medium', 'high', 'xhigh', 'max'], defaultValue: 'medium' }] },
  // A chat agent (ACP) and a plain terminal beside it, so the cards show both tags.
  { kind: 'claude', name: 'Claude Code', installed: true, level: 3 },
  { kind: 'shell', name: 'Shell', installed: true, level: 1 },
  { kind: 'gemini', name: 'Gemini CLI', installed: false, level: 2, program: 'gemini' },
  // ADR-0092: an ACP registry agent the machine can start (grouped as untested) and one it cannot find (left to Settings → Agents).
  { kind: 'registry-qwen-code', name: 'Qwen Code', installed: true, level: 3, program: 'npx' },
  { kind: 'registry-goose', name: 'goose', installed: false, level: 3, program: 'goose' },
];
const demoAccounts: AccountRow[] = [
  { id: 'acct-0011223344556677', label: 'work', status: 'ready', chosen: true },
  { id: 'acct-8899aabbccddeeff', label: 'personal', status: 'needs-login', chosen: false },
];
const demoSessions: SessionRow[] = [
  { id: 's-login-flow', title: 'Fix the login redirect loop', startedAtMs: Date.now() - 3 * 3_600_000, updatedAtMs: Date.now() - 40 * 60_000, state: 'recent', agentId: '' },
  { id: 's-cookie', title: 'Move the session token to a cookie', startedAtMs: Date.now() - 26 * 3_600_000, updatedAtMs: Date.now() - 20 * 3_600_000, state: 'interrupted', agentId: '' },
  { id: 's-tests', title: 'Add tests for token expiry', startedAtMs: Date.now() - 50 * 3_600_000, updatedAtMs: Date.now() - 48 * 3_600_000, state: 'none', agentId: '' },
];
function DemoStart({ onClose }: { onClose: () => void }) {
  return <StartAgent projects={[{ node: 'laptop', projectId: 'p', label: 'login-fix', path: '/home/dev/code/login-fix' },
    { node: 'laptop', projectId: 'q', label: 'billing', path: '/home/dev/code/billing' }, { node: 'laptop', projectId: 'r', label: 'docs-site', path: '/home/dev/code/docs-site' },
    { node: 'laptop', projectId: 's', label: 'mobile-app', path: '/home/dev/code/mobile-app' }]}
    machines={[{ id: 'laptop', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }, { id: 'mac', name: 'mac', os: 'macos', online: true, agentsRunning: 0, lastSeenMs: 0 }, { id: 'win', name: 'win', os: 'windows', online: true, agentsRunning: 0, lastSeenMs: 0 }]}
    loadKinds={async () => demoKinds}
    loadAccounts={async () => demoAccounts} loadSessions={async () => demoSessions}
    inspect={async (_node, path) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false })}
    onStart={async () => { onClose(); return undefined; }} onClose={onClose} />;
}

// An agent that finished while the person was away (net/finished.ts): the mark on its tile, and the small one of a row in the agent list
// and of a tab, until the agent is seen.
const galleryFinished = once((): AgentTileModel => ({ ...(loadedDemo().demoAgents[1] as AgentTileModel), id: 'gallery/finished', state: 'idle', preview: '', since: undefined, skipsPermissions: false }));
function FinishedUnseenDemo() {
  useState(() => finishedMarks.apply({ finished: [galleryFinished().id] }));
  const a = galleryFinished();
  return (
    <div data-finished-gallery className="gallery__row items-start">
      <div className="fleet w-full max-w-sm"><AgentTile agent={a} /></div>
      <div className="flex w-64 flex-col gap-1 rounded-s border border-line bg-sidebar p-1">
        <span className="ide-row"><AgentAvatar accent={a.accent} kind={a.kind || a.name} size="s" /><span className="min-w-0 flex-1 truncate">{a.name}</span><FinishedMark agentId={a.id} compact /><StatusMark state={a.state} /></span>
      </div>
      <div className="flex border-b border-panebar-line bg-panebar text-panebar-ink"><span className="ide-tab"><AgentAvatar accent={a.accent} kind={a.kind || a.name} size="s" /><span className="truncate">{a.name}</span><FinishedMark agentId={a.id} compact /><StatusMark state={a.state} /></span></div>
    </div>
  );
}

/** The gallery's board recovery (ADR-0039 Amendment E): STATUS names a refused record, the download gives it, a reset keeps two
 * copies. Nothing is sent anywhere. */
const DEMO_RECORD = new TextEncoder().encode('{"next":2,"tasks":[{"id":"t-1","fields":[256]}]}');
const DEMO_RECORD_SHA = '7d1a54127b222502f5b79b5fb0803061152a44f92b37e23c6527baf665d4da9a';
// ADR-0156 slice 1 (t-2286): a project's plan limit settings kept in memory, as the owner opens them from a project's ⋯ menu; nothing is sent.
function ProjectQuotaDemo() {
  const [open, setOpen] = useState(false);
  const [kept, setKept] = useState<ProjectQuota>({ share: false, routes: ['team-max'], signedBy: '', signedAt: 0 });
  const access: ProjectQuotaAccess = {
    get: async () => kept,
    set: async (_p, share, routes) => { const now = { share, routes: [...routes].sort(), signedBy: 'web-demo', signedAt: kept.signedAt + 1 }; setKept(now); return now; },
  };
  return <div data-project-quota-gallery>
    <Button onClick={() => setOpen(true)}>{t('project-quota-menu')}</Button>
    {open && <ProjectQuotaDialog access={access} projectId="github.com/acme/shop" name="shop" onClose={() => setOpen(false)} />}
  </div>;
}

// ADR-0156 slice 2 (t-2155): what a project sees of its plan limits, as a member opens "Plan limits…"; a fixed answer, nothing is sent.
function QuotaViewDemo() {
  const [open, setOpen] = useState(false);
  const access: QuotaViewAccess = {
    view: async () => {
      const now = Date.now();
      return quotaViewOf({
        share: true, nowMs: now,
        routes: [
          { route: 'team-max', kind: 'claude-code', grouped: true, state: 'fresh', level: 'critical', nodeId: 'laptop', window: 'five_hour', observedAtMs: now - 240_000, resetsAtMs: now + 5_400_000, ready: true },
          { route: 'solo', kind: 'claude-code', grouped: true, state: 'fresh', level: 'ok', nodeId: 'vps', window: 'seven_day', observedAtMs: now - 600_000, resetsAtMs: now + 2 * 86_400_000, ready: true },
          { route: 'mini/codex', kind: 'codex', grouped: false, state: 'unknown', reason: 'aged', nodeId: 'mini', window: 'five_hour', observedAtMs: now - 7_200_000, resetsAtMs: now + 600_000 },
        ],
        notShared: ['desk'],
        allowed: [
          { route: 'solo', kind: 'claude-code', wouldStartOn: ['vps'] },
          { route: 'team-max', kind: 'claude-code', wouldStartOn: ['laptop', 'mini'] },
        ],
        agents: [
          { agentId: 'laptop/agent-1', nodeId: 'laptop', kind: 'claude-code', route: 'team-max', give: 'ok' },
          { agentId: 'vps/agent-4', nodeId: 'vps', kind: 'claude-code', route: 'solo', give: 'ok' },
        ],
      });
    },
  };
  return <div data-quota-view-gallery>
    <Button onClick={() => setOpen(true)}>{t('quota-view-title')}</Button>
    {open && <ProjectQuotaViewDialog access={access} projectId="github.com/acme/shop" name="shop" onClose={() => setOpen(false)} />}
  </div>;
}

// ADR-0156 slice 2 (t-2155): a task card's "Where it could go", as it reads once asked; a fixed answer, nothing is sent.
function RouteAdviceDemo() {
  const plan = (route: string, state: string, level: string) => ({ route, kind: 'claude-code', grouped: true, state, level, ready: state === 'fresh' });
  const access: QuotaViewAccess = {
    view: async () => quotaViewOf({ share: true }),
    advice: async () => adviceOf({
      share: true, nowMs: Date.now(),
      ranked: [
        { agentId: 'laptop/agent-2', nodeId: 'laptop', kind: 'claude-code', route: 'solo', place: 'same_checkout', give: 'ok', plan: plan('solo', 'fresh', 'ok') },
        { nodeId: 'vps', kind: 'claude-code', route: 'solo', place: 'other_machine', give: 'owner_start', plan: plan('solo', 'fresh', 'ok') },
      ],
      listed: [{ agentId: 'mini/agent-3', nodeId: 'mini', kind: 'claude-code', route: 'team-max', place: 'other_machine', give: 'ok', plan: plan('team-max', 'exhausted', ''), reason: 'same_group_exhausted' }],
      excluded: [{ agentId: 'desk/agent-4', nodeId: 'desk', kind: 'codex', route: 'desk/codex', place: 'other_machine', give: 'ok', reason: 'route_not_allowed' }],
      holderAgentId: 'laptop/agent-1', holderPlan: plan('team-max', 'exhausted', ''), holderLeases: [{ path: 'src/checkout.rs', expiresAtMs: Date.now() + 1_200_000 }],
    }),
  };
  return <div data-route-advice-gallery className="max-w-xl rounded-m border border-line bg-surface-raised p-4">
    <RouteAdviceSection access={access} projectId="github.com/acme/shop" boardNode="laptop" taskId="t-12" />
  </div>;
}

// ADR-0196 (B, D2): the two lines an agent's pane shows for what a program of the agent does on its machine: an address it asked to
// open, and a real browser in its process tree. In the pane's width (two lines under each other) and in the phone's (one hairline
// between them, never two). Built through the same `applyOffer` and `applyBrowserSeen` the live window uses; nothing is sent.
const browserNoticeDemo = once(() => {
  const seen = (browserId: string, headed: boolean, agentId: string, producer: string, atMs: number) =>
    applyBrowserSeen([], producer, { agentId, browserId, kind: 1, headed, devtoolsPort: 0 }, atMs)[0]!;
  const offers = applyOffer([], 'laptop', { agentId: 'agent-1', offerId: 'o-1', scheme: 'https', host: 'example.com', port: 443, path: '/login', expiresAtMs: 4e12 }, 1);
  const wide: PreviewState = {
    forwards: [], suggestions: [], offers, hostname: 'localhost',
    browsers: [seen('b-1', true, 'agent-1', 'laptop', 10), seen('b-2', true, 'agent-1', 'laptop', 20)],
  };
  const narrow: PreviewState = {
    forwards: [], suggestions: [], hostname: 'localhost', offers,
    browsers: [seen('b-3', false, 'agent-1', 'build', 30)],
  };
  const actions = { take: async () => ({ ok: true as const }), closeBrowser: async () => ({ ok: true as const }), dismissOffer: () => {} } as unknown as PreviewActions;
  const names: Record<string, string> = { laptop: 'Laptop', build: 'Build server' };
  return { wide, narrow, actions, name: (node: string) => names[node] ?? node };
});

function BrowserNoticeDemo() {
  const { wide, narrow, actions, name } = browserNoticeDemo();
  return <div data-browser-notice-gallery className="gallery__row items-start max-w-3xl">
    <div className="w-full max-w-xl overflow-hidden rounded-m border border-line">
      <OpenUrlNotice agentId="laptop/agent-1" agentName="claude · amber" state={wide} actions={actions} onPreview={undefined} />
      <BrowserNotice agentId="laptop/agent-1" state={wide} actions={actions} machineName={name} />
    </div>
    <div className="w-72 max-w-xs overflow-hidden rounded-m border border-line">
      <OpenUrlNotice agentId="build/agent-1" agentName="claude · amber" state={{ ...narrow, offers: applyOffer([], 'build', { agentId: 'agent-1', offerId: 'o-2', scheme: 'https', host: 'example.com', port: 443, path: '/login', expiresAtMs: 4e12 }, 1) }} actions={actions} onPreview={undefined} className="border-t phone-note" />
      <BrowserNotice agentId="build/agent-1" state={narrow} actions={actions} machineName={name} className="border-t phone-note" />
    </div>
  </div>;
}

// t-6462: who created a card on a machine's own board is that machine's word: one a person made and one its flow made, said as the
// machine says it (the shared board's own creator is in the polish gallery's board).
function CreatorOnMachineDemo() {
  const board: BoardModel = {
    projectId: 'github.com/acme/shop', project: 'shop', writer: { id: 'laptop', name: 'laptop' }, folders: [], leases: [],
    tasks: [
      { id: 'creator/t-21', taskId: 't-21', title: 'Port the parser', status: 'open', owner: '', fields: { createdBy: 'Ada' } },
      { id: 'creator/t-22', taskId: 't-22', title: 'Review: Port the lexer', status: 'open', owner: '', fields: { createdBy: 'flow' } },
    ],
  };
  return <div data-creator-on-machine-gallery className="flex h-[21rem] max-w-3xl max-md:h-[25rem] flex-col overflow-hidden rounded-l border border-line">
    <BoardColumns board={board} />
  </div>;
}

// ADR-0156 slice 3 (t-3205 S9): a held task's checkpoint in its details, with the owner's "Hand on at checkpoint…", on a machine's own
// board (offered; the confirmation hands on to nothing: a fixed answer), on the shared board of a hub that takes it (S8b, t-3571: to an
// agent on another machine) and on the shared board of a hub that does not (not available yet).
function TaskCheckpointDemo() {
  const now = Date.now();
  const agent = (id: string, name: string, machineId = 'laptop'): AgentTileModel => ({
    ...(loadedDemo().demoAgents[0] as AgentTileModel), id: `${machineId}/${id}`, name, machineId, machine: machineId, projectId: 'github.com/acme/shop',
    state: 'working', closed: false, interrupted: undefined, runId: new Uint8Array(16).fill(2), firstRunId: '01'.repeat(16),
  });
  const give: GiveApi = {
    agents: [agent('agent-1', 'amber'), agent('agent-2', 'birch'), agent('agent-3', 'cedar'), agent('agent-1', 'dune', 'desk')],
    machines: [{ id: 'laptop', name: 'laptop' }, { id: 'desk', name: 'desk' }], transferNodes: new Set(['laptop', 'desk']),
    send: async () => ({ ok: true, queued: false }),
  };
  const checkpoint = {
    summary: 'Parser and its tests are done and pushed.\nNext: the lexer\'s error positions (see TODO in src/lex.rs).',
    commits: ['3f2a9c1e8b7d6a5f4e3d2c1b0a9f8e7d6c5b4a39', '9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b3a2f1e0d'], branch: 'work/parser',
    paths: ['src/parse.rs', 'src/parse/tests.rs'], claimRevision: 4, holderAgentId: 'agent-1', writtenAtMs: now - 12 * 60_000,
    leasesReleased: true, check: { nodeId: 'laptop', reach: 1, checkedAtMs: now - 11 * 60_000 },
  };
  const card: BoardTaskModel & { taskId: string } = {
    id: 'github.com/acme/shop/t-12', taskId: 't-12', title: 'Parser', status: 'claimed', owner: 'amber', ownerId: 'laptop/agent-1', checkpoint,
    lastTransfer: { by: 'leader:agent-3', fromAgentId: 'agent-2', toAgentId: 'agent-1', atMs: now - 95 * 60_000 },
  };
  const board: BoardModel = { projectId: 'github.com/acme/shop', project: 'shop', writer: { id: 'laptop', name: 'laptop' }, folders: [], leases: [], tasks: [] };
  const shared: BoardModel = { projectId: 'github.com/acme/shop', project: 'shop', shared: true, folders: [], leases: [], tasks: [] };
  const sharedCard = { ...card, lastTransfer: undefined, checkpoint: { ...checkpoint, holderAgentId: 'laptop/agent-1', check: undefined } };
  return <GiveContext.Provider value={give}>
    <div data-task-checkpoint-gallery className="grid max-w-xl gap-3">
      <div className="rounded-m border border-line bg-surface-raised p-4">
        <CheckpointSection board={board} task={card} transfer={async () => ({ claimRevision: 5, replayed: false })} onMoved={() => {}} />
      </div>
      <div className="rounded-m border border-line bg-surface-raised p-4">
        <CheckpointSection board={shared} task={sharedCard} transfer={async () => ({ claimRevision: 5, replayed: false })} transferShared onMoved={() => {}} />
      </div>
      <div className="rounded-m border border-line bg-surface-raised p-4">
        <CheckpointSection board={shared} task={sharedCard} transfer={async () => ({})} onMoved={() => {}} />
      </div>
    </div>
  </GiveContext.Provider>;
}

const demoRecover: BoardRecoverApi = {
  status: async () => ({ totalBytes: 2048, sha256: DEMO_RECORD_SHA }),
  download: async () => ({ kind: 'done', bytes: DEMO_RECORD, sha256: DEMO_RECORD_SHA }),
  reset: async () => ({ keptCopies: 2, setAsideAtMs: 0 }),
};

function Themed({ theme, onStart }: { theme: 'dark' | 'light'; onStart?: () => void }) {
  return (
    <section className="theme-panel" data-theme={theme}>
      <h2>{t(`theme-${theme}`)}</h2>
      <PartBoundary><Suspense fallback={null}><KitGallery /></Suspense></PartBoundary>
      <div className="gallery__row">{STATES.map((s) => <StateBadge key={s} state={s} />)}</div>
      <AttentionStrip agents={needsAttention(loadedDemo().demoAgents)} />
      <div className="fleet">{loadedDemo().demoAgents.map((a) => <AgentTile key={a.id} agent={a} />)}</div>
      <PanelGallery messages={demoMessages} fleet={loadedDemo().demoAgents} />
      <div className="h-[44rem] max-w-2xl"><PromptBox agent={demoChatAgent()} source={demoChat} send={async () => true} choose={async () => true} approvals={<ApprovalBanner approval={loadedDemo().demoApprovals[0] as ApprovalModel} onResolve={() => {}} pinned />} /></div>
      <ChatActionsContext.Provider value={{ setConfig: async (_a, _c, v) => (v === 'yolo' ? { approvalNeeded: 'demo/9' } : true), cancelTurn: async () => true, approvals: new Set(['demo/9']) }}>
        <div className="h-[52rem] max-w-2xl"><PromptBox agent={demoRichAgent()} source={demoRich} send={async () => true} choose={async () => true} approvals={<ApprovalBanner approval={loadedDemo().demoApprovals[0] as ApprovalModel} onResolve={() => {}} pinned />} /></div>
      </ChatActionsContext.Provider>
      <PartBoundary><Suspense fallback={null}><PolishGallery /></Suspense></PartBoundary>
      <div className="fleet"><AgentTile agent={loadedDemo().demoHelper} /></div>
      <FinishedUnseenDemo />
      {/* ADR-0101: "Allow always" beside Allow and Deny, in the place of Allow when it is all the agent offers, and "Asks less". */}
      <div data-always className="grid max-w-3xl grid-cols-1 gap-3">
        <div className="approvals"><ApprovalCard approval={loadedDemo().demoAlwaysApproval} onResolve={() => {}} /><ApprovalCard approval={loadedDemo().demoAlwaysOnlyApproval} onResolve={() => {}} /></div>
        <ApprovalBanner approval={loadedDemo().demoAlwaysApproval} onResolve={() => {}} pinned />
        <div className="fleet"><AgentTile agent={loadedDemo().demoAsksLess} /></div>
      </div>
      {/* Redesign PR 4: the one request component as a card, and in a pane narrower than 360 px (the row density, the buttons under the text). */}
      <div data-approval-sizes className="gallery__row items-start">
        <div className="w-full max-w-[22rem]"><ApprovalCard approval={{ ...(loadedDemo().demoApprovals[0] as ApprovalModel), machineName: 'laptop' }} agent={loadedDemo().demoAgents[0]} onResolve={() => {}} onOpen={() => {}} /></div>
        <div data-approval-narrow className="w-[12.5rem]"><ApprovalBanner approval={{ ...loadedDemo().demoAlwaysApproval, machineName: 'laptop' }} agent={loadedDemo().demoAsksLess} onResolve={() => {}} pinned /></div>
      </div>
      <AgentAddress agent={{ ...loadedDemo().demoHelper, machineId: 'laptop', id: 'laptop/a8' }} />
      {/* ADR-0090 Amendment A: the card for a switch to a mode that skips permissions (the demo machine "has been heard"), and the badge of an agent that now runs so. */}
      <div data-skip-badge><SessionBar part="controls" agentKey="demo/rich" session={{ ...(demoRichAgent().session as NonNullable<AgentTileModel['session']>), config: (demoRichAgent().session?.config ?? []).map((o) => (o.id === 'mode' ? { ...o, current: 'yolo' } : o)) }} setConfig={async () => true} /></div>
      {/* Redesign PR 5: a start and a switch to act without asking as short cards with Review (a long prompt, settings, a start that
          would not ask, a switch, a pane narrower than 360 px), and the whole request as Review shows it. */}
      <div data-start-cards className="grid max-w-3xl grid-cols-1 gap-3">
        <div className="approvals">
          <ApprovalCard approval={loadedDemo().demoStartLongApproval as ApprovalModel} agent={loadedDemo().demoAgents[0]} onResolve={() => {}} onOpen={() => {}} />
          <ApprovalCard approval={loadedDemo().demoStartSettingsApproval as ApprovalModel} agent={loadedDemo().demoAgents[0]} onResolve={() => {}} onOpen={() => {}} />
          <ApprovalCard approval={loadedDemo().demoStartNoAskApproval as ApprovalModel} agent={loadedDemo().demoAgents[0]} onResolve={() => {}} onOpen={() => {}} />
          <ApprovalCard approval={loadedDemo().demoSkipApproval as ApprovalModel} agent={demoRichAgent()} onResolve={() => {}} onOpen={() => {}} />
        </div>
        <ApprovalBanner approval={loadedDemo().demoStartApproval as ApprovalModel} agent={loadedDemo().demoAgents[0]} onResolve={() => {}} pinned />
        <div data-start-narrow className="w-[12.5rem]"><ApprovalBanner approval={loadedDemo().demoStartNoAskApproval as ApprovalModel} agent={loadedDemo().demoAgents[0]} onResolve={() => {}} pinned /></div>
        <div data-start-full className="max-w-xl"><StartApproval approval={loadedDemo().demoStartLongApproval} start={loadedDemo().demoStartLongApproval.start} density="full" onResolve={() => {}} /></div>
        {/* ADR-0119: a start another machine asks for, as Review shows it, with its standing-grant choice. */}
        <div data-start-remote className="max-w-xl"><StartApproval approval={loadedDemo().demoRemoteStartApproval} start={loadedDemo().demoRemoteStartApproval.start} density="full" onResolve={() => {}} /></div>
        <div data-skip-full className="max-w-xl"><SkipApproval approval={loadedDemo().demoSkipApproval as ApprovalModel} density="full" onResolve={() => {}} /></div>
      </div>
      {/* ADR-0106 (#1140): the same requests in a viewer's window, read-only: a plain request and a start's card with no answers, and
          the whole start and switch as Review shows them, with no answers and no grant to choose. */}
      <div data-viewer-requests className="grid max-w-3xl grid-cols-1 gap-3">
        <div className="approvals">
          <ApprovalCard approval={{ ...(loadedDemo().demoApprovals[0] as ApprovalModel), machineName: 'laptop' }} agent={loadedDemo().demoAgents[0]} onOpen={() => {}} />
          <ApprovalCard approval={loadedDemo().demoStartLongApproval as ApprovalModel} agent={loadedDemo().demoAgents[0]} onOpen={() => {}} />
        </div>
        <div data-start-full-readonly className="max-w-xl"><StartApproval approval={loadedDemo().demoStartLongApproval} start={loadedDemo().demoStartLongApproval.start} density="full" /></div>
        <div data-skip-full-readonly className="max-w-xl"><SkipApproval approval={loadedDemo().demoSkipApproval as ApprovalModel} density="full" /></div>
      </div>
      <div data-helper-grants><HelperGrants view="demo" list={async () => [{ id: 'ap-1', kind: 'codex', folder: '/home/dev/code/login-fix', remaining: 2 }, { id: 'ap-7', kind: 'codex', folder: '/home/dev/code/login-fix', remaining: 4, machine: 'beta', machineName: 'Beta', max: 6 }]} revoke={async () => {}} refresh={0} /></div>
      <DeviceRequest inline request={{ id: 'web-3fa9c1d24e5b6a70', name: 'Firefox · Linux', fingerprint: 'f947-3cb5-e304-81be-ecf2-64cd' }}
        machines={[{ id: 'laptop', name: 'laptop' }, { id: 'vps-1', name: 'vps-1' }]} onApprove={async () => true} onLater={() => {}} />
      {/* ADR-0086 step 2: the owner confirms where their Agora is, signed with this device. */}
      <div data-hub-record className="max-w-[24rem]"><HubRecordCard inline onConfirm={async () => undefined} onLater={() => {}}
        draft={{ groupId: '0123456789abcdef0123456789abcdef', epoch: 1, serial: 1, hubName: 'blackview', addresses: ['blackview.local:7443', '192.168.1.20:7443'],
          caFingerprint: '9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08' }} /></div>
      <div data-hub-record-ca className="max-w-[24rem]"><HubRecordCard inline onConfirm={async () => undefined} onLater={() => {}}
        current={{ groupId: '0123456789abcdef0123456789abcdef', epoch: 1, serial: 3, hubName: 'blackview', addresses: ['192.168.1.20:7443'], caFingerprint: '9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08' }}
        draft={{ groupId: '0123456789abcdef0123456789abcdef', epoch: 2, serial: 1, hubName: 'mac', addresses: ['mac.local:7443'], caFingerprint: '60303ae22b998861bce3b28f33eec1be758a213c86c93c076dbe9f558c11c752' }} /></div>
      {/* ADR-0039 Amendment E: a shared board whose saved copy the hub cannot read, as its owner's Board panel shows it. Download
          saves a demo file; "Start a new board…" opens the confirmation; nothing is sent. */}
      <div data-board-recover-gallery className="max-w-3xl rounded-m border border-line bg-surface-raised">
        <BoardRecoverContext.Provider value={demoRecover}><BoardRecoverNotice projectId="github.com/acme/shop" project="shop" /></BoardRecoverContext.Provider>
      </div>
      <ProjectQuotaDemo />
      <QuotaViewDemo />
      <RouteAdviceDemo />
      <TaskCheckpointDemo />
      <CreatorOnMachineDemo />
      <BrowserNoticeDemo />
      {/* t-606: an ACP agent waiting to be signed in on its machine, as the owner's window shows it. */}
      <SignInRequest inline machine="laptop" agentName="Claude Agent" onSignIn={async () => ({})} onLater={() => {}}
        request={{ node: 'laptop', agentId: 'agent-7', kind: 'claude-acp', projectId: 'demo-login', expiresAtMs: 0, methods: [
          { id: 'oauth', name: 'Sign in with your browser', description: 'Opens a browser on this machine to sign in to your account', kind: 1, args: [], envNames: [] },
          { id: 'api-key', name: 'Use an API key', description: 'Reads the key from the agent\'s own settings', kind: 1, args: [], envNames: [] },
          { id: 'login', name: 'Sign in from a terminal', description: '', kind: 2, args: ['login', '--device-code'], envNames: ['AGENT_REGION'] },
        ] }} />
      {/* ADR-0065: a machine's request to join as the owner sees it, in each state. The clock is fixed so the gallery does not change by itself. */}
      <div className="gallery__row items-start">
        <PairRequest inline now={0} request={{ id: 'pair-machine', kind: 'machine', name: 'laptop', os: 'windows', address: '192.168.1.50', number: '482193', expiresMs: 272_000 }} onAnswer={async () => 'ok'} />
        <PairCardView inline now={0} state={{ step: 'confirm', failed: false, trustFailed: false, replace: false, armed: true }} request={{ id: 'pair-confirm', kind: 'machine', name: 'laptop', os: 'windows', address: '192.168.1.50', number: '482193', expiresMs: 272_000 }}
          onApprove={() => {}} onBack={() => {}} onSend={() => {}} onReplace={() => {}} />
        <PairRequest inline now={0} request={{ id: 'pair-taken', kind: 'machine', name: 'laptop', os: 'macos', address: '192.168.1.51', number: '117305', expiresMs: 94_000, nameTaken: true }} onAnswer={async () => 'ok'} />
      </div>
      <div className="gallery__row items-start">
        <PairRequest inline now={0} offline request={{ id: 'pair-offline', kind: 'machine', name: 'desk', os: 'linux', address: '192.168.1.52', number: '640218', expiresMs: 200_000 }} onAnswer={async () => 'ok'} />
        <PairRequest inline now={300_000} request={{ id: 'pair-expired', kind: 'machine', name: 'desk', os: 'linux', address: '192.168.1.52', number: '640218', expiresMs: 272_000 }} onAnswer={async () => 'ok'} />
        <PairRequest inline request={{ id: 'pair-browser', kind: 'browser', name: 'Chrome · macOS', address: '192.168.1.57', number: '731004' }} onAnswer={async () => 'ok'} />
      </div>
      {/* ADR-0067 Amendment A5.2: a browser that sent its device key. The card shows its fingerprint beside the number and offers to trust it
          in the same press, ticked; the second one is the answer after the hub refused to carry the trust. */}
      <div className="gallery__row items-start">
        <PairCardView inline now={0} state={initialPairCard} print="3fa9-c1d2-7b40-e815-9a6c-04f2" trust={{ on: true, set: () => {} }}
          request={{ id: 'pair-browser-key', kind: 'browser', name: 'Chrome · macOS', address: '203.0.113.7', number: '731004', expiresMs: 150_000 }}
          onApprove={() => {}} onBack={() => {}} onSend={() => {}} onReplace={() => {}} />
        <PairCardView inline now={0} state={{ ...initialPairCard, failed: true, trustFailed: true }} print="3fa9-c1d2-7b40-e815-9a6c-04f2" trust={{ on: true, set: () => {} }}
          request={{ id: 'pair-browser-key-failed', kind: 'browser', name: 'Chrome · macOS', address: '203.0.113.7', number: '731004', expiresMs: 150_000 }}
          onApprove={() => {}} onBack={() => {}} onSend={() => {}} onReplace={() => {}} />
      </div>
      {/* My machines (redesign PR 9): a request to join, the strip, cards online and offline, Add a machine, the old ones. Forget opens
          the danger dialog; nothing is sent from the gallery. */}
      <div data-machines className="max-w-5xl">
        {/* ADR-0197 (t-12005): blackview's Jobs, with Output (the gallery's own tail) and the owner's Cancel (nothing is sent). */}
        <JobActionsContext.Provider value={GALLERY_JOB_ACTIONS}>
        <NetworkView now={MACHINES_NOW} machines={loadedDemo().galleryMachines} agents={loadedDemo().galleryMachineAgents} hubName="localhost:7444" pairing={loadedDemo().galleryPairing}
          heldGrants={async (m) => (m === loadedDemo().galleryMachines[0]?.id ? [{ id: 'ap-7', kind: 'codex', folder: '/home/dev/code/login-fix', remaining: 4, machine: m, max: 6, from: 'agent-3 on Mac' }] : [])} revokeHeld={async () => {}}
          onForget={async (ids) => new Map(ids.map((id) => [id, undefined]))} onStart={() => {}} onNewTerminal={() => {}}
          workspaces={{ list: async () => loadedDemo().galleryWorkspaces, clean: async (_n, paths, buildOnly) => paths.map((path) => ({ path, action: buildOnly ? 'build-output-removed' : 'removed', state: '', reason: '', removed: buildOnly ? ['target'] : [], freedBytes: loadedDemo().galleryWorkspaces.find((w) => w.path === path)?.[buildOnly ? 'buildOutputBytes' : 'sizeBytes'] ?? loadedDemo().galleryFolderOutcomes.find((o) => o.path === path)?.freedBytes ?? 0 })),
            folders: () => loadedDemo().galleryFolderOutcomes.map((o) => o.path), preview: async (_n, path) => loadedDemo().galleryFolderOutcomes.filter((o) => o.path === path) }} />
        {/* A machine's page draws its Jobs; the list above opens none, so blackview's are shown here as its page has them. */}
        <div data-gallery-jobs="" className="kit-card mt-3 grid max-w-3xl">
          <MachineJobs m={loadedDemo().galleryMachines[0]!} now={MACHINES_NOW} empty
            agent={(id) => { const a = loadedDemo().galleryMachineAgents.find((x) => x.id === id); return a && { name: a.name, href: '#/gallery' }; }} />
        </div>
        </JobActionsContext.Provider>
      </div>
      {/* ADR-0086 Amendment E (t-3558 S3b): automatic take-over off and on; Set up… and Turn off… open their dialogs (nothing is sent). */}
      <GalleryAutoTakeover />
      {/* ADR-0170 (t-5861 step 4): agents starting agents on a machine card; its dialog and Stop confirm (nothing is sent). */}
      <GalleryStartGrants />
      {/* The sign-in card while it waits for the owner's approval and once refused (ADR-0065 decision 6), and Home's first run. */}
      <div className="gallery__row items-start" data-gallery="signin">
        <SignInCard onSubmit={() => {}} onPasskey={() => {}} approval={{ number: '731004', state: 'waiting' }} />
        <SignInCard onSubmit={() => {}} onPasskey={() => {}} approval={{ number: '731004', state: 'denied' }} />
      </div>
      <div className="fleet-console" data-gallery="home-first-run">
        <FleetEmpty kind="first-run" machines={[{ id: 'laptop', name: 'laptop', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0 }]} onStart={onStart} />
      </div>
      {/* Home with Agora out of reach and nothing known. (Home with no machine is not here: its join command names this page's address.) */}
      <div className="fleet-console" data-gallery="home-offline"><FleetEmpty kind="offline" machines={[]} onRetry={() => {}} /></div>
      <div className="gallery__row">
        <button type="button" className="button button--primary" onClick={onStart}>{t('action-start-agent')}</button>
        <button type="button" className="button">{t('action-open')}</button>
      </div>
    </section>
  );
}

// Every component in every state, both themes: the review surface for UI pull requests.
/** The gallery, once the demo data it shows is loaded (t-10828). */
export function Gallery() {
  return useDemo(true) ? <GalleryLoaded /> : null;
}
function GalleryLoaded() {
  const [starting, setStarting] = useState(false);
  // The gallery's demo machine counts as having offered `approval.skip_permissions`, only while the gallery is shown (never at import).
  useEffect(() => { markSkipCapable('demo'); return () => forgetSkipCapable('demo'); }, []);
  return (
    <main className="page gallery">
      <h1>{t('catalog-gallery-title')}</h1>
      <Themed theme="dark" onStart={() => setStarting(true)} />
      <Themed theme="light" onStart={() => setStarting(true)} />
      {starting && <DemoStart onClose={() => setStarting(false)} />}
    </main>
  );
}

/** ADR-0166 in the gallery: the machine's plan for an agent's own updater (hashed here as a machine would), a run whose lines arrive one
 * by one, and its end. Nothing is sent anywhere. */
const demoUpdaters: Record<string, { program: string; from: string; to: string }> = {
  'claude-code': { program: 'claude', from: '2.1.341', to: '2.1.400' },
  codex: { program: 'codex', from: '0.9.0', to: '0.9.1' },
  antigravity: { program: 'agy', from: '1.5.24', to: '1.5.29' },
  wrongstack: { program: 'wstack', from: '1.8.7', to: '1.8.8' },
};
let demoRuns = 0;
function useDemoSelfUpdates(): SelfUpdates {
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

// The Settings page on demo data (#/gallery/settings[/section]): every section filled, nothing sent anywhere. The review surface for the
// Settings redesign and its visual-regression baseline; a production build serves it like the gallery.
const demoSettingsDevice = { id: 'web-10a3e055eea9e45f', publicKeyHex: `04${'5be1c09a7d3f42e8'.repeat(8)}`, keys: undefined as unknown as CryptoKeyPair };
/** ADR-0142 in the gallery: the machine's list, its plan (hashed here as a machine would, so the dialog signs nothing it did not check), and an
 * install that ends a moment later. Nothing is sent anywhere. */
function useDemoInstalls(): { actions: InstallActions; finished: InstallFinished[] } {
  const [finished, setFinished] = useState<InstallFinished[]>([]);
  const actions = useMemo<InstallActions>(() => ({
    list: async () => [
      { name: 'opencode', display: 'OpenCode', publisher: 'sst', version: '1.4.2', installedVersion: '', state: 'missing', yours: false, changelog: '', kept: [] },
      { name: 'codex', display: 'Codex', publisher: 'openai', version: '0.9.0', installedVersion: '0.8.0', state: 'outdated', yours: false, changelog: '', kept: [] },
      { name: 'claude-code', display: 'Claude Code', publisher: 'anthropic', version: '2.1.0', installedVersion: '2.1.0', state: 'installed', yours: false, changelog: '', kept: ['2.0.4'] },
      { name: 'gemini', display: 'Gemini CLI', publisher: 'google', version: '0.8.5', installedVersion: '0.9.0', state: 'newer', yours: false, changelog: '', kept: [] },
      // M2.9: an ACP registry agent the machine does not have: its card under "Add an agent" offers Install too.
      { name: 'registry-goose', display: 'goose', publisher: 'block', version: '1.61.1', installedVersion: '', state: 'missing', yours: false, changelog: '', kept: [] },
    ],
    plan: async (node, name, asked) => {
      if (name === 'claude-code') {
        // ADR-0142 Amendment A: a version the machine keeps, switched back to without a download.
        const action: InstallAction = {
          nodeId: node, name, display: 'Claude Code', version: asked, installedVersion: '2.1.0', change: 4, installer: 'kept', platform: 'linux-x86_64',
          url: '', sha256: 'b'.repeat(64), archivePath: '', publisher: 'anthropic', publisherKey: '2'.repeat(64), signatureKey: '',
          targetDir: `/home/you/.agora/agents/${name}/${asked}`, launcher: 'claude', listVersion: 7, verifyArgs: ['--version'],
          archiveRoot: '', files: [],
        };
        return { action, hash: new Uint8Array(await crypto.subtle.digest('SHA-256', actionBytes(action) as BufferSource)) };
      }
      const back = name === 'gemini';
      const goose = name === 'registry-goose';
      // ADR-0142 Amendment C: Codex is a folder of files (its code-mode host, its rg, its voice host's libraries).
      const tree = name === 'codex';
      const version = back ? asked || '0.8.5' : name === 'codex' ? '0.9.0' : goose ? '1.61.1' : '1.4.2';
      const action: InstallAction = {
        nodeId: node, name, display: back ? 'Gemini CLI' : name === 'codex' ? 'Codex' : goose ? 'goose' : 'OpenCode', version,
        installedVersion: back ? '0.9.0' : name === 'codex' ? '0.8.0' : '', change: back ? 4 : name === 'codex' ? 2 : 1, installer: tree ? 'archive-tree' : 'binary-download',
        platform: 'linux-x86_64', url: `https://downloads.example.org/${name}-linux-x86_64.tar.gz`, sha256: 'a'.repeat(64), archivePath: tree ? '' : goose ? 'goose' : name,
        publisher: back ? 'google' : name === 'codex' ? 'openai' : goose ? 'block' : 'sst', publisherKey: '1'.repeat(64), signatureKey: name === 'codex' ? 'openai-2026' : '',
        targetDir: `/home/you/.agora/agents/${name}/${version}`, launcher: goose ? 'goose' : name, listVersion: 7, verifyArgs: ['--version'],
        archiveRoot: tree ? 'package/vendor/x86_64-unknown-linux-musl' : '',
        files: tree ? [
          { path: 'bin/codex', exec: true }, { path: 'bin/codex-code-mode-host', exec: true }, { path: 'codex-path/rg', exec: true },
          { path: 'codex-resources/bwrap', exec: true }, { path: 'codex-resources/voice/bin/codex-voice-host', exec: true },
          { path: 'codex-resources/voice/lib/libvoice.so.1', exec: false }, { path: 'codex-package.json', exec: false },
          { path: 'LICENSE', exec: false },
        ] : [],
      };
      const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', actionBytes(action) as BufferSource));
      return { action, hash };
    },
    install: async (node, plan) => {
      const installId = `install-${Date.now()}`;
      setTimeout(() => setFinished((f) => [...f, { node, installId, name: plan.action.name, version: plan.action.version, previous: plan.action.installedVersion, code: '', detail: '' }]), 1200);
      return installId;
    },
  }), []);
  return { actions, finished };
}

// Audit F493 follow-up, for screenshots (`?demo-removed` in the address): this browser as one its owner removed.
const demoRemoved = () => { try { return new URLSearchParams(location.search).has('demo-removed'); } catch { return false; } };

/** The Settings page on demo data, once that data is loaded (t-10828). */
export function SettingsDemo(props: { path: string; onBack: () => void }) {
  return useDemo(true) ? <SettingsDemoLoaded {...props} /> : null;
}
function SettingsDemoLoaded({ path, onBack }: { path: string; onBack: () => void }) {
  const [idle, setIdle] = useState<IdleMinutes>(0);
  const [shared] = useState(loadedDemo().demoSharedSource);
  const installs = useDemoInstalls();
  const selfUpdates = useDemoSelfUpdates();
  const loadKinds = useCallback(async (node: string) => (node === 'mac' ? loadedDemo().demoSettingsKinds.slice(0, 3) : loadedDemo().demoSettingsKinds), []);
  const draw = (only: SettingsSection) => (
    <DevicePage only={only} version="0.3.35" shared={{ source: shared, projects: loadedDemo().demoSharedProjects, canSign: true }} now={loadedDemo().demoSettingsNow} device={demoSettingsDevice} fingerprint="91c2-9a46-6de1-76e1-6bcf-2d47"
      machines={loadedDemo().demoSettingsMachines} trustedOn={demoRemoved() ? [] : loadedDemo().demoSettingsTrustedOn} others={loadedDemo().demoSettingsDevices} onAsk={async () => true} onRemove={async () => true}
      removed={demoRemoved()} onStartAgain={async () => true}
      onAddPasskey={async () => ({ ok: true })} loadKinds={loadKinds} installs={installs.actions} installsFinished={installs.finished} selfUpdates={selfUpdates}
      security={<ScreenPasswordSettings passwordSet={false} idle={idle} onIdle={setIdle} onSet={async () => ({ ok: true })} />} />
  );
  const host: SettingsHost = {
    reach: { hub: true, agents: true, shared: true },
    waiting: loadedDemo().demoSettingsDevices.filter((d) => d.waiting && !d.removed).length,
    draw: (section) => { const to = settingsTarget(section); return to && 'section' in to ? draw(to.section) : undefined; },
  };
  return <SettingsSheet path={path} host={host} onBack={onBack} />;
}

// ADR-0086 Amendment E (t-3558 S3b): the gallery's automatic take-over, off and on, with machines of its own (the hub's, two that may
// take over, one on Windows that only votes); its dialogs answer after a moment and send nothing.
const takeoverMachines: MachineModel[] = [
  { id: 'blackview', name: 'blackview', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: MACHINES_NOW, hubLocal: true },
  ...['gmktec', 'mac'].map((id) => ({ id, name: id, os: id === 'mac' ? 'macos' : 'linux', online: true, agentsRunning: 0, lastSeenMs: MACHINES_NOW, takeOver: { allowed: true, serial: 1, signer: 'browser-1' } })),
  { id: 'white', name: 'white', os: 'windows', online: true, agentsRunning: 0, lastSeenMs: MACHINES_NOW, takeOver: { allowed: true, serial: 1, signer: 'browser-1' } },
];
const takeoverAccess: AutoTakeoverHost['access'] = { set: () => new Promise((done) => { setTimeout(() => done(undefined), 300); }) };
const takeoverOff: AutoTakeoverHost = { access: takeoverAccess };
const takeoverOn: AutoTakeoverHost = {
  access: takeoverAccess,
  record: {
    takeoverHubNodeId: 'blackview', autoTakeoverUntilMs: MACHINES_NOW + 30 * 86_400_000, takeoverSignature: new Uint8Array(64),
    takeoverMembers: [{ nodeId: 'gmktec', candidate: true }, { nodeId: 'mac', candidate: true }, { nodeId: 'white', candidate: false }],
  },
};
function GalleryAutoTakeover() {
  const [open, setOpen] = useState<{ host: AutoTakeoverHost; off: boolean }>();
  return <div className="gallery__row items-start max-w-5xl" data-auto-takeover-gallery>
    {[takeoverOff, takeoverOn].map((host, i) => <AutoTakeoverStrip key={i} host={host} machines={takeoverMachines} now={MACHINES_NOW}
      onSet={() => setOpen({ host, off: false })} onOff={() => setOpen({ host, off: true })} />)}
    {open && <AutoTakeoverDialog host={open.host} machines={takeoverMachines} now={MACHINES_NOW} off={open.off} onClose={() => setOpen(undefined)} />}
  </div>;
}

// ADR-0170 (t-5861 step 4): the machine card's line where agents may start agents, the dialog that lets them, and the confirm that
// stops what they started; the demo access answers after a moment and sends nothing. Registered only while this row shows.
const startGrantMachine: MachineModel = { id: 'gmktec', name: 'gmktec', os: 'linux', online: true, agentsRunning: 3, lastSeenMs: MACHINES_NOW,
  capabilities: [START_GRANT_CAPABILITY] };
const startGrantShown: StartGrantInForce = { projectId: 'github.com/acme/shop', grantId: 'g', who: ['any', 'leader'], kinds: ['claude-code', 'codex'],
  folders: ['/home/dev/code/shop'], skipPermissions: true, maxRunning: 6, startsPerHour: 20, quotaPercent: 80,
  expiresAtMs: MACHINES_NOW + 5 * 86_400_000, running: 2, startsThisHour: 3 };
const startGrantDemo: StartGrantAccess = {
  projects: () => [{ projectId: 'github.com/acme/shop', name: 'shop', path: '/home/dev/code/shop' }, { projectId: 'github.com/acme/site', name: 'site', path: '/home/dev/code/site' }],
  list: async () => [startGrantShown],
  kinds: async () => [{ kind: 'claude-code', name: 'Claude Code' }, { kind: 'codex', name: 'Codex' }, { kind: 'gemini', name: 'Gemini' }],
  set: () => new Promise((done) => { setTimeout(() => done(undefined), 300); }),
  end: () => new Promise((done) => { setTimeout(() => done(undefined), 300); }),
  stopStarted: () => new Promise((done) => { setTimeout(() => done(undefined), 300); }),
};
function GalleryStartGrants() {
  const [open, setOpen] = useState<StartGrantAsk>();
  useEffect(() => { setStartGrantAccess(startGrantDemo); return () => setStartGrantAccess(undefined); }, []);
  return <div className="gallery__row items-start max-w-5xl" data-start-grant-gallery>
    <div className="kit-card grid gap-2 p-4">
      <StartGrantLines m={startGrantMachine} grants={[startGrantShown]} now={MACHINES_NOW} />
      <div className="flex flex-wrap gap-2">
        <Button size="sm" onClick={() => setOpen({ what: 'set', machine: startGrantMachine })}>{t('start-grant-menu-set')}</Button>
        <Button size="sm" className="h-auto min-h-7 max-w-full py-1 text-start whitespace-normal" onClick={() => setOpen({ what: 'stop', machine: startGrantMachine, projectId: startGrantShown.projectId, running: 2 })}>
          {t('start-grant-menu-stop', { project: 'shop', count: 2 })}</Button>
      </div>
    </div>
    {open?.what === 'set' && <StartGrantDialog ask={open} onClose={() => setOpen(undefined)} onDone={() => {}} />}
    {open && open.what !== 'set' && <StartGrantConfirm ask={open} onClose={() => setOpen(undefined)} onDone={() => {}} />}
  </div>;
}

// `pairing`: an owner's session (requests to join are shown here in full, not floating); `onStart` / `onNewTerminal`: a live link.
export function MachinesPage({ machines, agents = [], onBack, backLabel, onForget, focus, part = 'overview', pairing, onStart, onNewTerminal, heldGrants, revokeHeld, live, workspaces, updates, rename, restart, hubCanPlainRestart, owner, confirmAddressFirst, agentUpdates }: { agentUpdates?: AgentUpdates; rename?: (id: string, name: string) => Promise<string | undefined>;
  /** t-6183: the owner's window (the demo's too), shown how to join a machine again. */
  owner?: boolean; confirmAddressFirst?: boolean; restart?: (node: string) => Promise<void>; hubCanPlainRestart?: boolean; focus?: string;
  /** S7c (t-11055): with `focus`, the machine's part the address names (`#/machines/<id>/<part>`), Overview when none. */
  part?: MachinePart; machines: readonly MachineModel[]; agents?: readonly AgentTileModel[]; onBack: () => void; backLabel?: string; onForget?: (ids: string[], refuseReturn: boolean) => Promise<Map<string, string | undefined>>; pairing?: PairingUi; onStart?: (node: string) => void; onNewTerminal?: (node: string) => void; heldGrants?: (machine: string) => Promise<HelperGrant[]>; revokeHeld?: (machine: string, grant: HelperGrant) => Promise<void>; live?: boolean; workspaces?: WorkspaceActions; updates?: UpdateActions }) {
  const selected = machines.find((machine) => machine.id === focus);
  // An empty list during reconnect is not evidence that the machine has gone. Plans and Map are list addresses too.
  const missing = live && !selected && machineItem(focus).id !== undefined;
  return (
    <PageFrame wide title={selected ? visible(selected.name) : t('machines-title')}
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
        <Pill tone={selected.online ? 'finished' : 'plain'}>{selected.online ? t('machine-online') : offlineWord(selected)}</Pill>
      </div>}
      {selected && <DetailTabs label={t('machine-tabs', { name: visible(selected.name) })} current={part}
        tabs={MACHINE_PARTS.map((p) => ({ id: p, label: t(MACHINE_PART_KEYS[p]), settings: p === 'settings', href: machinePartHash(selected.id, p) }))}
        attrs={(p) => ({ 'data-machine-part': p })} />}
      <NetworkView machines={machines} agents={agents} hubName={window.location.host} onForget={onForget} focus={focus} part={selected ? part : undefined} pairing={pairing} owner={owner} confirmAddressFirst={confirmAddressFirst} onStart={onStart} onNewTerminal={onNewTerminal} heldGrants={heldGrants} revokeHeld={revokeHeld} live={live} workspaces={workspaces} updates={updates} rename={rename} restart={restart} hubCanPlainRestart={hubCanPlainRestart} agentUpdates={agentUpdates} />
    </PageFrame>
  );
}
