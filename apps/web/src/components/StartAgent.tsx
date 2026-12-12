import { StartLimitHint } from './Quota';
import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { sharesName } from '../model';
import type { MachineModel, ProjectChoice } from '../net/view';
import { childPath, directoryReasonKey, folderGone, knownFolders, parentPath, type DirectoryInfo, type DirectoryListing } from '../net/directory';
import { ROLE_REFUSAL, refusalCode } from '../net/startRefusal';
import { isRegistryKind } from '../net/agentKinds';
import { visible } from '../net/hidden';
import { Icon, type IconName } from './Icon';
import { AgentAvatar, Button, Callout, SegmentedControl } from './kit';
import { useKnownFolderForget, type ForgetFolder } from './KnownFolderForget';
import { KindCards, NO_COLOUR } from './StartKinds';
import { machineFor, missingNote } from './startChoice';
import { TrustHint } from './TrustHint';
import { LaunchSettings } from './LaunchSettings';
import { CloneRepo, NewFolder } from './FolderMake';
import { FOLDER_CREATE_CAPABILITY, GIT_CLONE_CAPABILITY, type FolderActions } from '../net/repoClone';
import { AccountPick } from './AccountPick';
import type { AccountRow } from '../net/accounts';
import { SessionPick } from './SessionPick';
import { startable as sessionStartable, type SessionRow } from '../net/sessions';
import { recall, remember } from './launchMemory';
import { anyAgent, pickKind, rememberKind, rememberedKind, type ReadyPreset } from '../readyAgent/presets';
import { firstMessageFor, type FirstMessage } from '../readyAgent/instruction';
import { chooseSetting, chosenSettings, noSettings, settingName, usableSettings, type LaunchSettingChoice, type SettingsState } from './launchSettingsModel';
import { ASK, chosenIds, confirmedIds, confirmSkip, harmless, initialLaunch, keepAsking, labelOf, pickPermission, skipping, toggleHarmless, usableOptions, type LaunchOptionChoice } from './launchChoice';
// ADR-0059: `options` are the kind's launch options as the machine lists them (none from an older machine).
// ADR-0066: `settings` are the kind's launch settings as the machine lists them (none from an older machine).
// #903: a refused start in words; a missing program is named, in the words the "not installed" note uses, when the machine said which.
export function refusalWords(error: string, program: string | undefined): [string, Record<string, string>?] {
  return error === 'start-program-missing' && program ? ['start-not-installed-program', { program: visible(program) }] : [error];
}

// ADR-0134 decision 4 (M3.10): `accounts`, the kind can start in one of the machine's accounts (none from an older machine).
export interface KindChoice { kind: string; name: string; installed: boolean; level?: number; options?: LaunchOptionChoice[]; program?: string; foundOutside?: string; settings?: LaunchSettingChoice[]; provider?: string; accounts?: boolean; lastReply?: boolean; transcript?: boolean;
  // ADR-0154: the machine lists the kind's earlier conversations in a folder and starts a picked one.
  sessions?: boolean;
  // ADR-0166 Amendment A: the machine would plan the kind's own update, and a check of it.
  selfUpdate?: boolean; updateCheck?: boolean }

// A section title: sentence case at the strong size (visual-language.md §2), not the uppercase micro-heading of a bare h2.
const H = 'm-0 text-strong font-semibold normal-case tracking-normal text-ink';
// t-4533: the columns from 56rem (about 900 px) up; below, one column as before. Each column scrolls by itself, so a long folder or
// conversation list never pushes "How it acts" out of view.
const COLUMNS = 'grid gap-5 min-[56rem]:min-h-0 min-[56rem]:flex-1 min-[56rem]:grid-cols-3 min-[56rem]:grid-rows-[minmax(0,1fr)] min-[56rem]:gap-6';
const COLUMN = 'grid content-start gap-5 min-[56rem]:min-h-0 min-[56rem]:overflow-y-auto min-[56rem]:pe-1';
// The machine's system beside its name (the same outlines as My machines); a system this build has no outline for gets the plain machine.
const OS_ICON: Record<string, IconName> = { linux: 'osLinux', macos: 'osMac', windows: 'osWindows' };

// "Will appear as codex · …": the kind's id, as the agent's name begins on Home and in the tabs (`kind · colour`), with the name in bold.
// The colour comes from the id the machine gives the agent when it starts, so it is not shown before.
export function AppearsAs({ kind }: { kind: string }) {
  const MARK = '\u0001';
  const [before = '', after = ''] = t('start-preview', { name: MARK }).split(MARK);
  const shown = visible(kind);
  return <p data-start-preview="" className="m-0 flex min-w-0 items-center gap-2 text-caption text-muted">
    <AgentAvatar accent={NO_COLOUR} kind={shown} size="s" />
    <span className="min-w-0">{before}<strong className="font-semibold text-ink"><bdi>{shown} · …</bdi></strong>{after}</span>
  </p>;
}

// "Start an agent" in one window: the machine, the folder (a known one in a click, or any path), then the agent. Choosing the
// folder shows the folder the node resolved before anything starts (ADR-0052); the rest is a click.
/** What a ready agent (ADR-0096, "Helper") is called in the window: the bundled one by the window's own word, a person's by its name,
 *  a role preset (ADR-0155) by its role. */
export const readyName = (p: ReadyPreset) => (p.role ? t(`team-role-${p.role}`) : p.bundled ? t('ready-helper') : p.name);

/** The launch settings a ready preset gives, for the settings this kind lists (others, and values it does not take, are left out). */
/** t-4126: how long the start window waits before it lists the conversations once more for an agent started again. */
const AGAIN_RELIST_MS = 1500;

function presetSettings(settings: readonly (readonly [string, string])[], listed: readonly LaunchSettingChoice[]): SettingsState {
  let state: SettingsState = noSettings;
  for (const spec of usableSettings(listed)) {
    const value = settings.find(([id]) => id === spec.id)?.[1];
    if (value !== undefined) state = chooseSetting(state, spec, value);
  }
  return state;
}

export function StartAgent({ projects, machines, initialNode, initialPath, initialKind, forTask, ready, readyIntro, again, onAddAgent, trust, askApproval, loadKinds, loadAccounts, loadSessions, onOpenAgent, inspect, list, folders, forgetFolder, stacked, onStart, onClose }: {
  projects: readonly ProjectChoice[];
  machines: readonly MachineModel[];
  initialNode?: string;
  // The folder to start in on `initialNode` (a project row's +, docs/ux/sidebar-projects.md); kept only when that machine is online.
  initialPath?: string;
  // A kind to start on (a plain terminal asks for `shell`); when the machine offers no such kind nothing is chosen for the person.
  initialKind?: string;
  // ADR-0095 step 3: the start is for a board task. The window names the task, offers agents only (a plain terminal cannot take a task),
  // and starts only in a folder of the task's project, since the task can only be given to an agent of its own project. The caller passes
  // the task's project folders as `projects`, so the machine and folder are prefilled exactly as an ordinary start prefills them.
  forTask?: { projectId: string; project: string; title: string };
  // ADR-0096: the start is a ready agent ("Helper"): its kinds in order (the one last chosen on this machine first), its settings and its
  // folder rule are preselected; the person can still change each. Nothing else differs from an ordinary start.
  ready?: ReadyPreset;
  // t-6005: the words that open a ready start, in place of its own (a role's start from Set up a flow gives the role there, not in Team).
  readyIntro?: string;
  // t-6005: opened over another window (Set up a flow): its scrim covers that window too, so it reads as one window on top of another.
  stacked?: boolean;
  // t-4126: a pane's "Restart…" starts the agent it stopped again. On its machine, folder and kind (the initial ones) its account, its launch
  // settings and its conversation are preselected, each only where the machine still lists it (the conversation only while it can be
  // started), and each once. Launch options are not: the person chooses and confirms them as in any start.
  again?: { account?: string; settings: readonly (readonly [string, string])[]; session?: string };
  // Opens Settings → Agents ("Add an agent") when the machine has no agent a Helper could be (ADR-0096 decision 7). Nothing is installed here.
  onAddAgent?: () => void;
  // This device's id and public key: when a machine does not trust the device yet, the command that fixes it is shown right here.
  trust?: { id: string; key: string };
  // ADR-0061: whether another device of this person that `node` trusts could approve this one, and asking it to.
  askApproval?: { can: (node: string) => boolean; ask: () => Promise<boolean> };
  loadKinds: (node: string) => Promise<KindChoice[]>;
  // ADR-0134 decision 4 (M3.10): a machine's accounts for a kind, for the owner's window only (absent elsewhere: no account row).
  loadAccounts?: (node: string, kind: string) => Promise<AccountRow[]>;
  // ADR-0154: the kind's earlier conversations in the chosen folder (and account), for the owner's window only (absent: no list), and
  // opening an agent of that machine that holds one ("Go to it").
  loadSessions?: (node: string, path: string, kind: string, account: string) => Promise<SessionRow[]>;
  onOpenAgent?: (node: string, agentId: string) => void;
  inspect: (node: string, path: string, createIdentity: boolean) => Promise<DirectoryInfo>;
  // ADR-0053: the sub-folders of a folder on the machine (empty path: its home folder). Missing, or refused by an older machine: the path is typed.
  list?: (node: string, path: string) => Promise<DirectoryListing>;
  // ADR-0171: a new folder in the browser and a repository clone, each shown only when the chosen machine offers it (absent: neither).
  folders?: FolderActions;
  // ADR-0157 Amendment B: the owner's Forget for a known folder (the hub stops listing it); the answer is undefined when it did, else the
  // hub's code. Absent in a member's or viewer's window: no Forget.
  forgetFolder?: ForgetFolder;
  // A failure is a Fluent message id, translated when rendered so an open form follows a language change.
  // `level` is the chosen kind's integration level as the machine listed it (3 ACP, 4 adapter: it has a conversation); it is not sent.
  // `launch.account`: an account id, or `none` (ADR-0134); absent, the machine's own choice as before.
  onStart: (node: string, info: DirectoryInfo, kind: string, separate: boolean, acceptIdentityChange: boolean, launch: { ids: string[]; confirmed: string[]; settings: [string, string][]; account?: string; session?: string }, first?: FirstMessage) => Promise<string | undefined>;
  onClose: () => void;
}) {
  const online = machines.filter(m => m.online);
  const preset = initialNode && online.some(m => m.id === initialNode) ? initialNode : undefined;
  const initialProject = projects.find(p => p.node === (preset ?? online[0]?.id)) ?? projects.find(p => online.some(m => m.id === p.node));
  const [node, setNode] = useState(preset ?? initialProject?.node ?? online[0]?.id ?? '');
  // ADR-0069: where the chosen machine's program runs from, when that folder is not on its PATH.
  const binary = online.find(m => m.id === node)?.binary || undefined;
  const machineOs = online.find(m => m.id === node)?.os;
  // t-6195 (#1269): known folders found gone on their machine (its own missing projects, and a folder it could not open when the window
  // looked): never filled in, listed last and marked.
  const [gone, setGone] = useState<ReadonlySet<string>>(() => new Set());
  const isGone = (n: string, p: string) => gone.has(`${n}\n${p}`) || !!machines.find((m) => m.id === n)?.missingProjects?.includes(p);
  // ADR-0157 Amendment B: the owner's Forget on a known folder row.
  const forgetting = useKnownFolderForget(forgetFolder);
  // The folder filled in for machine `n`: its first known folder not found gone (and not `skip`).
  const firstKnown = (n: string, skip = '') => projects.find((p) => p.node === n && !!p.path && p.path !== skip && !isGone(n, p.path))?.path ?? '';
  const [path, setPath] = useState(preset && initialPath ? initialPath : initialProject && initialProject.node === (preset ?? initialProject.node) ? firstKnown(initialProject.node) : '');
  const [kinds, setKinds] = useState<KindChoice[] | 'loading' | 'failed'>('loading');
  const [kind, setKind] = useState('');
  const [info, setInfo] = useState<DirectoryInfo>();
  const [createIdentity, setCreateIdentity] = useState(false);
  const [separate, setSeparate] = useState(false);
  const [acceptIdentityChange, setAcceptIdentityChange] = useState(false);
  // ADR-0059: "Ask before acting" until the user picks an option that skips permissions and confirms it; a new agent kind starts over.
  const [launch, setLaunch] = useState(initialLaunch);
  // t-4126: whether the restarted agent's own choices still apply (its machine and kind are the chosen ones), and which were applied already.
  const againHere = () => !!again && node === initialNode && kind === initialKind;
  const againUsed = useRef({ account: false, session: false, relisted: false });
  const relist = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(relist.current), []);
  useEffect(() => {
    setLaunch(initialLaunch());
    // ADR-0066 decision 3: what was last chosen for this kind on this machine, cleaned against what the machine lists now.
    const listed = kinds !== 'loading' && kinds !== 'failed' ? kinds.find((k) => k.kind === kind)?.settings : undefined;
    const given = againHere() && again && again.settings.length > 0 ? again.settings : ready && ready.settings.length > 0 ? ready.settings : undefined;
    setChosen(kind && listed ? (given ? presetSettings(given, listed) : recall(node, kind, listed)) : noSettings);
  }, [kind, node, kinds]); // eslint-disable-line react-hooks/exhaustive-deps
  // ADR-0066: a value per setting, or nothing (the agent's own default); a new kind or machine starts over.
  const [chosen, setChosen] = useState<SettingsState>(noSettings);
  // ADR-0134 decision 4 (M3.10): the machine's accounts for the chosen kind, and the one picked ('' the machine's choice, as before).
  const [accounts, setAccounts] = useState<AccountRow[] | 'loading' | 'failed'>([]);
  const [account, setAccount] = useState('');
  const accountGen = useRef(0);
  const kindTakesAccounts = kinds !== 'loading' && kinds !== 'failed' && !!kinds.find((k) => k.kind === kind && k.installed)?.accounts;
  const loadAccountRows = () => {
    const gen = ++accountGen.current;
    setAccount('');
    if (!loadAccounts || !kindTakesAccounts) { setAccounts([]); return; }
    setAccounts('loading');
    loadAccounts(node, kind).then((rows) => {
      if (accountGen.current !== gen) return;
      setAccounts(rows);
      if (againHere() && again?.account && !againUsed.current.account && rows.some((r) => r.id === again.account)) { againUsed.current.account = true; setAccount(again.account); }
    }, () => { if (accountGen.current === gen) setAccounts('failed'); });
  };
  useEffect(loadAccountRows, [node, kind, kindTakesAccounts]); // eslint-disable-line react-hooks/exhaustive-deps
  // ADR-0154: the kind's earlier conversations in the chosen folder and account, and the one picked ('' a new conversation, as before).
  const [sessions, setSessions] = useState<SessionRow[] | 'loading' | 'failed'>([]);
  const [session, setSession] = useState('');
  const [sessionMode, setSessionMode] = useState<'new' | 'continue'>('new');
  const [sessionSheetOpen, setSessionSheetOpen] = useState(false);
  const sessionGen = useRef(0);
  const [listedAt, setListedAt] = useState(0);
  const kindTakesSessions = kinds !== 'loading' && kinds !== 'failed' && !!kinds.find((k) => k.kind === kind && k.installed)?.sessions;
  const sessionFolder = info?.path ?? '';
  // An earlier conversation continues in the folder it was held in, never in a separate worktree (whose folder has no such conversation).
  const resuming = !!session && kindTakesSessions;
  const loadSessionRows = (keepMode = false) => {
    const gen = ++sessionGen.current;
    setSession('');
    if (!keepMode) {
      setSessionMode('new');
      setSessionSheetOpen(false);
    }
    if (!loadSessions || !kindTakesSessions || !sessionFolder) { setSessions([]); return; }
    setSessions('loading');
    loadSessions(node, sessionFolder, kind, account).then((rows) => {
      if (sessionGen.current !== gen) return;
      setListedAt(Date.now());
      setSessions(rows);
      if (againHere() && again?.session && !againUsed.current.session) {
        const row = rows.find((r) => r.id === again.session);
        if (row && sessionStartable(row)) { againUsed.current.session = true; setSessionMode('continue'); setSession(again.session); }
        // The machine may still name the stopped agent as its holder for a moment (agent-193): list once more a little later.
        else if (row && !againUsed.current.relisted) { againUsed.current.relisted = true; setSessionMode('continue'); relist.current = setTimeout(() => latestLoad.current(), AGAIN_RELIST_MS); }
      } else if (keepMode) {
        const firstFree = rows.find(sessionStartable)?.id ?? '';
        if (firstFree) setSession(firstFree);
      }
    }, () => { if (sessionGen.current === gen) setSessions('failed'); });
  };
  // The delayed list once more reads what is chosen then, not when it was planned.
  const latestLoad = useRef(loadSessionRows);
  latestLoad.current = loadSessionRows;
  useEffect(() => { loadSessionRows(false); }, [node, kind, kindTakesSessions, sessionFolder, account]); // eslint-disable-line react-hooks/exhaustive-deps
  const pickSessionMode = (next: 'new' | 'continue') => {
    againUsed.current.session = true;
    clearTimeout(relist.current);
    setSessionMode(next);
    if (next === 'new') {
      setSession('');
      setSessionSheetOpen(false);
      return;
    }
    if (!session && Array.isArray(sessions)) {
      const firstFree = sessions.find(sessionStartable)?.id ?? '';
      if (firstFree) setSession(firstFree);
    }
    setSessionSheetOpen(true);
  };
  const pickSession = (id: string) => {
    // An explicit choice, including New conversation, takes precedence over the restart preset.
    againUsed.current.session = true;
    clearTimeout(relist.current);
    setSession(id);
    setSessionMode(id ? 'continue' : 'new');
    if (id) setSessionSheetOpen(false);
  };
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  // The folder picker: what the machine answered for the folder being looked at.
  // `nearest`: the folder asked for, when it could not be opened and the nearest one above it that could is shown instead (t-6195).
  const [browse, setBrowse] = useState<{ listing?: DirectoryListing; busy: boolean; failed?: boolean; reason?: string; nearest?: string } | undefined>();
  const [canBrowse, setCanBrowse] = useState(!!list);
  const lookGen = useRef(0);
  const look = async (at: string, asked?: string) => {
    if (!list) return;
    const gen = asked === undefined ? ++lookGen.current : lookGen.current;
    setBrowse((b) => ({ listing: b?.listing, busy: true }));
    // Looking again (the machine may trust this browser by now) clears that notice; it comes back if it still holds.
    setError((e) => e === 'approval-not-trusted' ? undefined : e);
    try {
      const listing = await list(node, at);
      if (lookGen.current === gen) setBrowse({ listing, busy: false, ...(asked !== undefined ? { nearest: asked } : {}) });
    }
    catch (e) {
      if (lookGen.current !== gen) return;
      // t-6195 (#1269): a folder the machine cannot open (moved or deleted) opens the nearest one above it that it can, else its home.
      if (at && folderGone(e)) { await look(parentPath(at), asked ?? at); return; }
      // A machine without the command: keep the typed path, and do not offer the picker again.
      if ((e as { code?: string }).code === 'protocol.capability_missing') { setCanBrowse(false); setBrowse(undefined); }
      // RM-26: a machine that does not trust this browser yet says so as it does for a chosen folder (the notice and the command that
      // fixes it, below); nothing is asked by itself.
      else if (directoryReasonKey((e as { code?: string }).code) === 'approval-not-trusted') { setBrowse(undefined); setError('approval-not-trusted'); }
      else {
        // A lasting refusal (this device limited to other projects, or this person's role, #1044) says so, and so does a clock that is
        // off (t-2937); anything else says it failed.
        const why = refusalCode(e, 'DirectoryList');
        const said = why === 'auth.forbidden' || why === ROLE_REFUSAL || why === 'approval.expired';
        setBrowse((b) => ({ listing: b?.listing, busy: false, failed: true, reason: said ? directoryReasonKey(why) : 'start-browse-failed' }));
      }
    }
  };
  // t-6143: a clone still running on the chosen machine (one this tab started, also before a reload) opens its box, with its Stop.
  useEffect(() => { lookGen.current++; setBrowse(undefined); setCanBrowse(!!list); setCloning(!!(node && folders?.board?.running(node))); }, [node, list, folders?.board]);
  // ADR-0171: what the chosen machine offers from the dialog, and whether the clone form is open.
  const offers = (cap: string) => !!online.find((m) => m.id === node)?.capabilities?.includes(cap);
  const makeFolder = folders?.makeFolder && offers(FOLDER_CREATE_CAPABILITY) ? folders.makeFolder : undefined;
  const cloneActions = folders?.clone && folders.board && offers(GIT_CLONE_CAPABILITY) ? { clone: folders.clone, board: folders.board, cancelClone: folders.cancelClone } : undefined;
  const [cloning, setCloning] = useState(false);
  const absolute = (p: string) => (p.startsWith('/') || /^[A-Za-z]:[\\/]/.test(p) ? p : '');
  const cloned = (p: string) => { setCloning(false); setBrowse(undefined); changePath(p); void choose(p); };
  useEffect(() => {
    if (!node) return;
    let current = true;
    chooseGen.current++; busyRef.current = false; setBusy(false);
    // The folder chosen for a task is dropped with the rest, so it is chosen again (below) once `info` is empty.
    autoChosen.current = '';
    setKinds('loading'); setKind(''); setInfo(undefined); setError(undefined);
    loadKinds(node).then(all => {
      if (!current) return;
      const k = forTask || ready ? all.filter(x => x.kind !== 'shell') : all;
      setKinds(k);
      // A Helper: the kind last chosen for it on this machine, else the first of its kinds the machine has; else nothing is chosen for the person.
      if (ready) { setKind(pickKind(ready, k, rememberedKind(ready.id, node)) ?? ''); return; }
      setKind(k.find(x => x.installed && x.kind === initialKind)?.kind ?? (initialKind ? '' : k.find(x => x.installed && !isRegistryKind(x.kind))?.kind ?? ''));
    }, () => { if (current) setKinds('failed'); });
    return () => { current = false; };
  }, [node, loadKinds]);
  const chooseGen = useRef(0);
  const busyRef = useRef(false);
  useEffect(() => () => { lookGen.current++; chooseGen.current++; busyRef.current = false; }, []);
  const markGone = (n: string, p: string) => setGone((g) => (g.has(`${n}\n${p}`) ? g : new Set(g).add(`${n}\n${p}`)));
  // t-6195 (#1269): a known folder filled in by the window (never one the person typed or picked) is looked at on its machine first, as
  // Browse looks; one the machine cannot open is marked and the next known folder is filled in instead. A machine or window that
  // cannot list leaves it as it was.
  useEffect(() => {
    if (!list || !node || !path || typed.current || info || busyRef.current) return;
    if (!projects.some((p) => p.node === node && p.path === path) || isGone(node, path)) return;
    let current = true;
    // Filled in again only when nothing was chosen meanwhile (a task's folder chosen by itself says why it failed instead).
    const chosen = chooseGen.current;
    list(node, path).catch((e) => {
      if (!current || !folderGone(e)) return;
      markGone(node, path);
      // A folder the window was opened on (`initialPath`) stays, marked: another project's folder is not put in its place.
      if (!typed.current && chooseGen.current === chosen && !(preset === node && initialPath === path)) changePath(firstKnown(node, path));
    });
    return () => { current = false; };
  }, [node, path, list]); // eslint-disable-line react-hooks/exhaustive-deps
  const changePath = (value: string) => { chooseGen.current++; busyRef.current = false; setPath(value); setInfo(undefined); setError(undefined); setBusy(false); setSeparate(false); setAcceptIdentityChange(false); };
  const changeNode = (id: string) => { setNode(id); changePath(firstKnown(id)); };
  // The machine and its project can reach the view after the window opened (a node that has just dialed in). Then the window
  // selects that machine, and fills in its project folder unless the user has typed a path of their own.
  const typed = useRef(false);
  const onlineKey = online.map(m => m.id).join('\n');
  useEffect(() => {
    const next = machineFor(node, online.map(m => m.id), initialNode, projects);
    if (next === node) return;
    setNode(next);
    if (!typed.current) changePath(firstKnown(next));
    // Keyed on which machines are online, not on every new array.
  }, [onlineKey]);
  const projectPath = firstKnown(node);
  useEffect(() => {
    if (!typed.current && !path && !info && projectPath) setPath(projectPath);
    // Only when the machine's project path appears or changes.
  }, [projectPath]);
  const choose = async (at = path) => {
    if (busyRef.current) return;
    busyRef.current = true;
    const gen = ++chooseGen.current;
    setBusy(true); setError(undefined);
    // For a task the project is the task's: no new project identity is made for the folder (it would make it another project).
    try {
      const next = await inspect(node, at, forTask ? false : createIdentity);
      if (chooseGen.current === gen) {
        setInfo(next);
        // A Helper whose folder rule is a separate workspace gets one where the folder is a git checkout (the box stays the person's).
        if (ready?.folder === 'workspace' && next.gitRoot) setSeparate(true);
      }
    }
    catch (e) {
      if (folderGone(e)) markGone(node, at);
      if (chooseGen.current === gen) setError(directoryReasonKey(refusalCode(e, 'DirectoryInspect')));
    }
    finally {
      if (chooseGen.current === gen) { busyRef.current = false; setBusy(false); }
    }
  };
  // For a task, the project's folder on the machine is chosen by itself when the machine has exactly one (real-machine run 2026-12-03:
  // the window opened with no folder chosen, and the project's folder had to be picked again). Once per machine and folder; a folder the
  // person typed, or one they changed away from, is theirs.
  const autoChosen = useRef('');
  const taskFolders = forTask ? projects.filter((p) => p.node === node && p.path) : [];
  const onlyTaskFolder = taskFolders.length === 1 ? taskFolders[0]?.path ?? '' : '';
  useEffect(() => {
    if (!forTask || !node || !onlyTaskFolder || info || typed.current || busyRef.current) return;
    const key = `${node}\n${onlyTaskFolder}`;
    if (autoChosen.current === key) return;
    autoChosen.current = key;
    if (path !== onlyTaskFolder) changePath(onlyTaskFolder);
    void choose(onlyTaskFolder);
    // When the machine or its project folder changes, and when the folder was dropped: the kinds reloading (the effect above) clears the
    // choice and forgets that it was made, so it is made again; "Change folder" clears it too but leaves it made, so it stays the person's.
  }, [node, onlyTaskFolder, info]); // eslint-disable-line react-hooks/exhaustive-deps
  const go = async () => {
    if (!info || !chosenKind?.installed || busyRef.current) return;
    busyRef.current = true;
    const gen = chooseGen.current;
    setBusy(true);
    try {
      const failure = await onStart(node, info, kind, separate && !resuming, acceptIdentityChange, { ids: chosenIds(launch, offered), confirmed: confirmedIds(launch, offered), settings: sending, ...(account && kindTakesAccounts ? { account } : {}), ...(session && kindTakesSessions ? { session } : {}) }, first);
      if (chooseGen.current !== gen) return;
      if (!failure) { remember(node, kind, sending, takes); if (ready) rememberKind(ready.id, node, kind); }
      setError(failure);
    } catch {
      // rejection keeps the dialog interactive
    } finally {
      if (chooseGen.current === gen) { busyRef.current = false; setBusy(false); }
    }
  };
  // The chosen kind; one the machine cannot find can be chosen (to read why) but offers nothing and never starts.
  const chosenKind = Array.isArray(kinds) ? kinds.find((k) => k.kind === kind) : undefined;
  const startable = chosenKind?.installed ? chosenKind : undefined;
  const missing = missingNote(chosenKind, machineOs);
  // Ids outside `[a-z0-9-]` are never offered (the hub relays the list; the machine decides).
  const offered: LaunchOptionChoice[] = usableOptions(startable?.options ?? []);
  // ADR-0066: only what the machine listed, only values it allows; empty when nothing is chosen (then the start is the one without settings).
  const takes = usableSettings(startable?.settings ?? []);
  const sending = chosenSettings(chosen, takes);
  const skips = skipping(offered), plain = harmless(offered);
  const pendingOption = offered.find((o) => o.id === launch.pending);
  const listed = knownFolders(projects, node, machineOs).filter((p) => forgetting.shown(node, p.path));
  const known = [...listed.filter((p) => !isGone(node, p.path)), ...listed.filter((p) => isGone(node, p.path))];
  const machineName = (m: MachineModel) => (sharesName(m, machines) ? t('machine-name-id', { name: visible(m.name), id: visible(m.id) }) : visible(m.name));
  // A folder of another project: the task could not be given to an agent started there.
  const otherProject = !!forTask && !!info && info.projectId !== forTask.projectId;

  const kindName = (k: string) => visible(Array.isArray(kinds) ? kinds.find((x) => x.kind === k)?.name ?? k : k);
  const machineLabel = online.find(m => m.id === node)?.name ?? node;
  const risky = launch.permission !== ASK;
  // ADR-0096 decision 7: a Helper needs one agent installed and signed in on the machine; without one the window says so and offers
  // "Add an agent" (nothing is installed or started by it).
  const noAgent = !!ready && Array.isArray(kinds) && !anyAgent(kinds);
  const noneSuggested = !!ready && Array.isArray(kinds) && !noAgent && !pickKind(ready, kinds);
  // Its first message goes to an agent with a conversation, or to a terminal agent whose machine waits for its ready screen
  // (readyAgent/instruction.ts); any other terminal agent starts without it.
  const first = startable ? firstMessageFor(startable.kind, startable.level, online.find((m) => m.id === node)?.capabilities) : undefined;
  const noFirstMessage = !!ready && !!ready.instruction && !!startable && !first;
  const title = ready ? t('ready-start-title', { name: readyName(ready) }) : t('start-title');
  // t-4533: the confirmation opens in its column; in a short or narrow window it is scrolled into view, both answers whole.
  const confirmRef = useRef<HTMLDivElement>(null);
  useEffect(() => { if (pendingOption) confirmRef.current?.scrollIntoView?.({ block: 'nearest' }); }, [pendingOption?.id]); // eslint-disable-line react-hooks/exhaustive-deps
  // t-4533: an empty column on a wide window says what it waits for (a narrow window shows nothing, as before).
  const wait = (heading: string) => <div className="hidden gap-2 min-[56rem]:grid"><h2 className={H}>{t(heading)}</h2>
    <p data-start-wait="" className="m-0 text-caption text-muted">{t('start-choose-folder-first')}</p></div>;

  return <Dialog.Root open onOpenChange={open => { if (!open && !busy) onClose(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className={`fixed inset-0 ${stacked ? 'z-50' : 'z-40'} bg-surface-0/70 backdrop-blur-sm`} data-start-stacked={stacked || undefined} />
      <Dialog.Content aria-describedby={undefined} aria-label={title} data-start-ready={ready ? ready.id : undefined}
        className="fixed left-1/2 top-[8dvh] z-50 flex max-h-[84dvh] w-[min(36rem,calc(100vw-1.5rem))] -translate-x-1/2 min-[56rem]:top-[5dvh] min-[56rem]:h-[min(90dvh,48rem)] min-[56rem]:max-h-[90dvh] min-[56rem]:w-[min(76rem,calc(100vw-3rem))] flex-col overflow-hidden rounded-l border border-line bg-surface-raised shadow-pop">
        <div className="flex items-center gap-2.5 px-5 pb-1 pt-4">
          <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="terminal" /></span>
          <Dialog.Title className="m-0 flex-1 text-title font-semibold tracking-normal text-ink normal-case">{title}</Dialog.Title>
          <Dialog.Close className="ide-iconbtn" aria-label={t('start-cancel')} disabled={busy}><Icon name="close" /></Dialog.Close>
        </div>
        {!online.length ? <div className="px-5 py-4"><p className="m-0">{t('start-no-machines')}</p></div> : <div className="flex min-h-0 flex-col gap-5 overflow-y-auto px-5 py-4 min-[56rem]:flex-1">
          {ready && <p data-start-ready-intro="" className="m-0 text-body text-muted">{t(readyIntro ?? (ready.role ? 'team-start-intro' : 'ready-start-intro'), { name: readyName(ready) })}</p>}
          {forTask && <p data-start-for-task="" dir="auto" className="m-0 break-words rounded-m border border-line-accent bg-tint-accent px-3 py-2.5 text-body text-ink">{t('start-for-task', { title: visible(forTask.title), project: visible(forTask.project) })}</p>}
          {/* t-4533: on a wide window three columns side by side, so nothing is scrolled out of view: where, which agent, how it acts.
              Each column scrolls by itself when its lists are long; a narrow window shows them one under the other, in the same order. */}
          <div data-start-columns="" className={COLUMNS}>
          <div data-start-column="where" className={COLUMN}>
          <div className="grid gap-2">
            <h2 className={H}>{t('start-machine')}</h2>
            {/* Many machines shrink their segments (each shows its whole name as its tooltip) rather than scroll. */}
            <div>
              <SegmentedControl label={t('start-machine')} value={node} disabled={busy} onChange={(id) => { if (id !== node) changeNode(id); }}
                items={online.map((m) => ({ value: m.id, label: machineName(m), title: machineName(m), icon: <Icon name={OS_ICON[m.os] ?? 'machine'} className="size-3.5" /> }))} />
            </div>
          </div>

          {ready && noAgent && <div data-ready-none="" className="@container">
            <Callout tone="info" icon="terminal" title={t('ready-none-title', { name: readyName(ready) })}
              actions={onAddAgent ? <Button variant="primary" size="sm" onClick={onAddAgent}><Icon name="plus" className="size-3.5" />{t('ready-add-agent')}</Button> : undefined}>
              <span className="text-caption text-muted">{t('ready-none-body', { name: readyName(ready), machine: machineLabel })}</span>
            </Callout>
          </div>}
          <div className="grid gap-2">
            <h2 className={H}>{t('ide-folder-chosen')}</h2>
            {info ? <div className="kit-card kit-card--dense flex flex-wrap items-start gap-3">
              <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="folder" /></span>
              {/* t-4533: in a narrow column "Change folder" goes under the path rather than squeezing it. */}
              <div className="min-w-0 flex-1 basis-48">
                <p className="m-0 break-all font-mono text-body text-ink">{visible(info.path)}</p>
                <p className="m-0 mt-0.5 text-caption text-muted">{info.branch ? <><Icon name="branch" className="me-1 inline size-3" />{visible(info.branch)} · </> : null}{t(separate ? 'start-in-worktree' : 'start-in-directory')}</p>
                {info.portable && <p className="m-0 mt-0.5 break-all text-caption text-muted">{t('start-project-id', { id: visible(info.projectId) })}</p>}
              </div>
              <Button size="sm" disabled={busy} onClick={() => setInfo(undefined)}>{t('ide-folder-change')}</Button>
            </div> : <>
              <div className="flex gap-2">
                <input value={path} disabled={busy} autoFocus className="min-w-0 flex-1 font-mono text-body" aria-label={t('start-directory')} onChange={e => { typed.current = true; changePath(e.target.value); }} onKeyDown={e => { if (e.key === 'Enter' && !e.nativeEvent.isComposing && e.keyCode !== 229 && path.trim() && !busyRef.current) void choose(); }} placeholder={t('start-directory-placeholder')} />
                {/* ADR-0171: while the clone form is open its Clone is the one primary action. */}
                <Button variant={cloning || browse ? 'secondary' : 'primary'} disabled={!path.trim() || busy} onClick={() => void choose()}>{t('start-select-directory')}</Button>
              </div>
              {((canBrowse && !browse) || (cloneActions && !cloning)) && <div className="flex flex-wrap gap-1">
                {canBrowse && !browse && <Button variant="ghost" size="sm" disabled={busy} onClick={() => void look(path.trim().startsWith('/') || /^[A-Za-z]:[\\/]/.test(path.trim()) ? path.trim() : '')}><Icon name="folder" className="size-4" />{t('start-browse')}</Button>}
                {cloneActions && !cloning && <Button variant="ghost" size="sm" disabled={busy} onClick={() => setCloning(true)}><Icon name="download" className="size-4" />{t('start-clone-open')}</Button>}
              </div>}
              {cloneActions && cloning && <CloneRepo key={node} node={node} parent={browse?.listing?.path ?? absolute(path.trim())} actions={cloneActions} onCloned={cloned} onClose={() => setCloning(false)} />}
              {browse && <div className="grid gap-1 rounded-m border border-line bg-surface-1 p-2" aria-busy={browse.busy}>
                <div className="flex items-center gap-1.5">
                  <button type="button" className="ide-iconbtn" disabled={!browse.listing?.parent || browse.busy} onClick={() => void look(browse.listing?.parent ?? '')} aria-label={t('start-browse-up')} title={t('start-browse-up')}><Icon name="chevron" className="size-4 rotate-180 rtl:rotate-0" /></button>
                  <code dir="ltr" className="min-w-0 flex-1 truncate text-caption" title={visible(browse.listing?.path ?? '')}>{browse.listing ? visible(browse.listing.path) : '…'}</code>
                  <Button variant="primary" size="sm" disabled={!browse.listing || busy} onClick={() => { const p = browse.listing?.path ?? ''; setBrowse(undefined); changePath(p); void choose(p); }}>{t('start-select-directory')}</Button>
                  <button type="button" className="ide-iconbtn" onClick={() => setBrowse(undefined)} aria-label={t('start-browse-close')} title={t('start-browse-close')}><Icon name="close" className="size-4" /></button>
                </div>
                {browse.failed && <p role="alert" className="m-0 text-caption text-danger">{t(browse.reason ?? 'start-browse-failed')}</p>}
                {browse.nearest && !browse.failed && <p role="status" data-start-browse-nearest="" className="m-0 break-words text-caption text-muted">{t('start-browse-nearest', { path: visible(browse.nearest) })}</p>}
                <ul className="m-0 grid max-h-52 list-none gap-0.5 overflow-y-auto p-0">
                  {browse.listing?.entries.length === 0 && <li className="muted px-2 py-1 text-caption">{t('start-browse-empty')}</li>}
                  {browse.listing?.entries.map((e) => <li key={e.name}><button type="button" className="kit-row" disabled={browse.busy} onClick={() => void look(childPath(browse.listing?.path ?? '', e.name))}>
                    <Icon name="folder" className="size-4 text-muted" /><span className="kit-row__label">{visible(e.name)}</span>{e.isGit && <span className="kit-tag" title={t('start-browse-git')}><Icon name="branch" className="size-3" />git</span>}
                  </button></li>)}
                </ul>
                {browse.listing?.truncated && <p className="muted m-0 text-caption">{t('start-browse-more')}</p>}
                {makeFolder && browse.listing && <NewFolder node={node} parent={browse.listing.path} busy={busy || browse.busy} make={makeFolder} onMade={(p) => void look(p)} />}
              </div>}
              {known.length > 0 && !browse && !cloning && <div className="grid gap-1">
                <span className="text-caption text-muted">{t('ide-folder-known')}</span>
                <ul className="m-0 grid max-h-44 list-none gap-0.5 overflow-y-auto p-0 min-[56rem]:max-h-80">
                  {known.map(p => <li key={p.path} className="flex items-center gap-1"><button type="button" className="kit-row min-w-0 flex-1 py-1.5" disabled={busy} aria-current={p.path === path ? 'true' : undefined} onClick={() => { changePath(p.path); void choose(p.path); }}>
                    <Icon name="folder" className="size-4 text-muted" /><span className="min-w-0 flex-1"><span className="block truncate">{visible(p.label)}</span><span className="block truncate font-mono text-caption text-muted">{visible(p.path)}</span></span>
                    {isGone(node, p.path) && <span data-start-known-missing="" className="kit-tag flex-none" title={t('start-known-missing-hint')}>{t('start-known-missing')}</span>}
                  </button>
                  {forgetting.button(node, p, isGone(node, p.path), busy)}</li>)}
                </ul>
                {forgetting.error}
              </div>}
              {!forTask && <label className="touch-row flex items-start gap-2 text-body"><input type="checkbox" className="mt-0.5" checked={createIdentity} disabled={busy} onChange={e => setCreateIdentity(e.target.checked)} /><span>{t('start-portable')}{createIdentity && <span className="mt-0.5 block text-caption text-muted">{t('start-portable-explain')}</span>}</span></label>}
            </>}
          </div>

          {otherProject && forTask && <p role="alert" className="m-0 text-body text-danger">{t('start-for-task-other-project', { project: visible(forTask.project) })}</p>}
          {info && !missing && (info.gitRoot || info.previousProjectId) && <div className="grid gap-2">
              <h2 className={H}>{t('ide-options')}</h2>
              {info.gitRoot && <label className="flex items-center gap-2 text-body"><input type="checkbox" checked={separate && !resuming} disabled={busy || resuming} onChange={e => setSeparate(e.target.checked)} />{t('start-separate-worktree')}</label>}
              {info.gitRoot && resuming && <p className="m-0 text-caption text-muted" data-start-session-folder="">{t('start-session-own-folder')}</p>}
              {info.previousProjectId && <label className="flex items-center gap-2 text-body"><input type="checkbox" checked={acceptIdentityChange} disabled={busy} onChange={e => setAcceptIdentityChange(e.target.checked)} />{t('start-identity-change')}</label>}
            </div>}
          </div>
          <div data-start-column="agent" className={`${COLUMN} min-[56rem]:flex min-[56rem]:flex-col ${info ? '' : 'max-[56rem]:hidden'}`}>
          {!info ? wait('ide-agent-pick') : <>
            {startable && kindTakesSessions && loadSessions && <div className="grid gap-2" data-start-session-choice="">
              <SegmentedControl label={t('start-session-choice')} value={sessionMode} disabled={busy}
                onChange={(id) => pickSessionMode(id as 'new' | 'continue')}
                items={[
                  { value: 'new', label: t('start-session-new') },
                  { value: 'continue', label: Array.isArray(sessions) ? t('start-session-continue-count', { count: sessions.length }) : t('start-session-continue-unknown') },
                ]} />
              {sessionMode === 'continue' && <>
                <div className="flex items-center gap-2 text-caption text-muted min-[56rem]:hidden" data-start-session-summary="">
                  <span className="min-w-0 flex-1 truncate">
                    {sessions === 'loading' ? t('start-session-loading')
                      : sessions === 'failed' ? t('start-session-failed')
                        : sessions.length === 0 ? t('start-session-empty')
                          : (sessions.find((r) => r.id === session)?.title || t('start-session-untitled'))}
                  </span>
                  <Button size="sm" disabled={busy} onClick={() => setSessionSheetOpen(true)}>{t('start-session-change')}</Button>
                </div>
                <div className={sessionSheetOpen
                  ? 'max-[56rem]:fixed max-[56rem]:inset-0 max-[56rem]:z-50 max-[56rem]:flex max-[56rem]:items-end max-[56rem]:bg-surface-0/70'
                  : 'max-[56rem]:hidden'}>
                  <div className={sessionSheetOpen
                    ? 'w-full max-[56rem]:max-h-[75dvh] max-[56rem]:overflow-y-auto max-[56rem]:rounded-t-l max-[56rem]:border-t max-[56rem]:border-line max-[56rem]:bg-surface-raised max-[56rem]:p-4 max-[56rem]:shadow-pop'
                    : 'w-full'}>
                    <div className="mb-2 flex items-center justify-between min-[56rem]:hidden">
                      <span className="text-strong font-semibold text-ink">{t('start-session-choose-sheet')}</span>
                      <button type="button" className="ide-iconbtn" aria-label={t('start-cancel')} onClick={() => setSessionSheetOpen(false)}><Icon name="close" /></button>
                    </div>
                    <SessionPick rows={sessions} value={session} onChange={pickSession} onRefresh={() => loadSessionRows(true)} now={listedAt}
                      onOpen={onOpenAgent ? (agentId) => onOpenAgent(node, agentId) : undefined} disabled={busy} />
                  </div>
                </div>
              </>}
            </div>}
            <div className="grid gap-2">
              <h2 className={H}>{t('ide-agent-pick')}</h2>
              {startable && kind === 'shell' && machineOs === 'windows' && <p className="m-0 text-caption text-muted">{t('start-windows-shell')}</p>}
              {kinds === 'loading' ? <p className="muted m-0">{t('start-loading')}</p> : kinds === 'failed' ? <p role="alert" className="m-0 text-danger">{t('start-kinds-failed')}</p> : kinds.length === 0 ? <p className="muted m-0">{t('start-no-kinds')}</p> :
                <KindCards kinds={kinds} value={kind} onChange={setKind} disabled={busy} label={t('start-which')} />}
              {startable && <StartLimitHint tool={kind} machineId={node} />}
              {ready && noneSuggested && <p role="note" data-ready-other="" className="m-0 text-caption text-muted">{t('ready-none-suggested', { name: readyName(ready) })}</p>}
              {ready && noFirstMessage && <p role="note" data-ready-terminal="" className="m-0 text-caption text-muted">{t('ready-terminal-note', { name: readyName(ready) })}</p>}
              {Array.isArray(kinds) && initialKind && !kinds.some(k => k.installed && k.kind === initialKind) && <p role="note" className="m-0 text-caption text-muted">{t('start-terminal-missing', { kind: initialKind })}</p>}
              {/* L9: why a kind cannot start, only for the one chosen. ADR-0069: its program by name; the general sentence for a kind from an
                  older machine that does not name it. */}
              {missing && <p role="note" data-start-missing="" className="m-0 rounded-m bg-surface-2 px-3 py-2 text-caption text-muted">{t(...missing)}</p>}
            </div>
          </>}
          </div>
          <div data-start-column="how" className={`${COLUMN} ${info || sending.length > 0 ? '' : 'max-[56rem]:hidden'}`}>
          {!info ? wait('start-how-it-acts') : <>
            {startable && kindTakesAccounts && loadAccounts && <AccountPick rows={accounts} value={account} onChange={setAccount} onRefresh={loadAccountRows} disabled={busy} />}
            {takes.length > 0 && <LaunchSettings settings={takes} chosen={chosen} onChange={setChosen} disabled={busy} />}
            {offered.length > 0 && <div className="grid gap-2">
              <h2 className={H}>{t('start-how-it-acts')}</h2>
              {/* ADR-0059: "Ask before acting" is the default; picking an option that skips permissions only opens the confirmation below,
                  so the control shows the confirmed choice. Once confirmed, the control and its note are red (ADR-0102). */}
              {skips.length > 0 && <div><SegmentedControl label={t('start-how-it-acts')} value={launch.permission} risk={risky} disabled={busy}
                onChange={(id) => setLaunch((s) => pickPermission(s, id))}
                items={[{ value: ASK, label: t('option-ask') }, ...skips.map((o) => ({ value: o.id, label: labelOf(o, t), icon: <Icon name="bolt" className="size-3.5" /> }))]} /></div>}
              {/* A container, so the callout puts its answers under the text in a narrow window (its own container query). */}
              {pendingOption && <div ref={confirmRef} role="alertdialog" aria-label={t('session-confirm-title')} className="@container">
                <Callout tone="danger" icon="bolt" title={t('session-confirm-title')}
                  actions={<>
                    <Button variant="danger" size="sm" onClick={() => setLaunch(confirmSkip)}>{t('start-confirm-skip-yes')}</Button>
                    <Button variant="primary" size="sm" autoFocus onClick={() => setLaunch(keepAsking)}>{t('session-confirm-no')}</Button>
                  </>}>
                  <span className="text-caption text-muted">{t('start-confirm-skip-body', { name: labelOf(pendingOption, t) })}</span>
                </Callout>
              </div>}
              {risky && !pendingOption && <p data-start-risk="" className="m-0 flex items-center gap-1.5 text-caption font-medium text-danger"><Icon name="bolt" className="size-3.5" />{t('start-does-not-ask-note')}</p>}
              {plain.map((o) => <label key={o.id} className="flex items-center gap-2 text-body"><input type="checkbox" checked={launch.harmless.includes(o.id)} disabled={busy} onChange={e => { const on = e.target.checked; setLaunch((s) => toggleHarmless(s, o.id, on)); }} />{labelOf(o, t)}</label>)}
            </div>}
            {startable && !missing && takes.length === 0 && offered.length === 0 && !(kindTakesAccounts && loadAccounts) && <p data-start-nothing="" className="m-0 hidden text-caption text-muted min-[56rem]:block">{t('start-nothing-to-set', { kind: kindName(kind) })}</p>}
          </>}
          {sending.length > 0 && !error && <p role="status" className="m-0 text-caption text-muted">{t('start-settings-summary', { kind: kindName(kind), settings: sending.map(([id, value]) => `${settingName(takes.find((x) => x.id === id) as LaunchSettingChoice, t)}: ${value}`).join(', ') })}</p>}
          </div>
          </div>
          {error === 'approval-not-trusted' && trust
            ? <TrustHint machine={machineLabel} os={machineOs} binary={binary} askApproval={askApproval?.can(node) ? askApproval.ask : undefined} />
            : error && <p role="alert" className="m-0 text-danger">{t(...refusalWords(error, chosenKind?.program))}</p>}
        </div>}
        {forgetting.dialog}
        <div className="flex flex-wrap items-center justify-end gap-x-2 gap-y-2.5 border-t border-line px-5 py-3">
          {info && startable && <div className="me-auto min-w-0 flex-1 basis-full sm:basis-56"><AppearsAs kind={kind} /></div>}
          <Button disabled={busy} onClick={onClose}>{t('start-cancel')}</Button>
          {info && <Button variant="primary" disabled={busy || !startable || otherProject || !!launch.pending || (!!info.previousProjectId && !acceptIdentityChange) || (kindTakesSessions && !!loadSessions && sessionMode === 'continue' && !session)} onClick={() => void go()}>{kindTakesSessions && loadSessions && sessionMode === 'continue' ? t('start-go-continue') : t('start-go')}</Button>}
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
