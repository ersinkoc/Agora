import { PromptChoice } from './PromptChoice';
import type { PromptSelection, SharedSource } from '../net/share';
import { StartLimitHint } from './Quota';
import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { sharesName } from '../model';
import type { MachineModel, ProjectChoice } from '../net/view';
import { childPath, directoryReasonKey, folderGone, knownFolders, parentPath, type DirectoryInfo, type DirectoryListing } from '../net/directory';
import { ROLE_REFUSAL, refusalCode, START_OUTCOME, type StartRefused } from '../net/startRefusal';
import { refusalSentence } from '../net/errorText';
import { isRegistryKind } from '../net/agentKinds';
import { visible } from '../net/hidden';
import { sameProject } from '../terminal/typingGrant';
import { Icon, type IconName } from './Icon';
import { AgentAvatar, Button, Callout, ConfirmDialog } from './kit';
import { useKnownFolderForget, type ForgetFolder } from './KnownFolderForget';
import { KindCards, NO_COLOUR } from './StartKinds';
import { machineFor, missingNote } from './startChoice';
import { TrustHint } from './TrustHint';
import { LaunchSettings } from './LaunchSettings';
import { CloneRepo, NewFolder, type CloneDraft } from './FolderMake';
import { FolderBrowser } from './FolderBrowser';
import { FolderTabs, type FolderTab } from './FolderTabs';
import { StartCards, type StartCard } from './StartCards';
import { StartInfo } from './StartInfo';
import { StartPicker } from './StartPicker';
import { StartSwitch } from './StartSwitch';
import { useKeyboardRoom } from './useKeyboardRoom';

type Step = 'where' | 'agent' | 'how';
type StartModeId = 'new' | 'continue' | 'shell';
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
export interface KindChoice { systemPrompt?: boolean; kind: string; name: string; installed: boolean; level?: number; options?: LaunchOptionChoice[]; program?: string; foundOutside?: string; settings?: LaunchSettingChoice[]; provider?: string; accounts?: boolean; lastReply?: boolean; transcript?: boolean;
  // ADR-0154: the machine lists the kind's earlier conversations in a folder and starts a picked one.
  sessions?: boolean;
  // ADR-0166 Amendment A: the machine would plan the kind's own update, and a check of it.
  selfUpdate?: boolean; updateCheck?: boolean }

// A section title: sentence case at the strong size (visual-language.md §2), not the uppercase micro-heading of a bare h2.
const H = 'm-0 text-strong font-semibold normal-case tracking-normal text-ink';
// t-4533: the columns from 56rem (about 900 px) up; below, one column as before. Each column scrolls by itself, so a long folder or
// conversation list never pushes "How it acts" out of view.
// Each column is a part of its own (app.css `.start-col`): a title band with its step, a hairline to the next one, and its sections apart.
const COLUMNS = 'start-cols min-[56rem]:grid min-[56rem]:min-h-0 min-[56rem]:flex-1 min-[56rem]:grid-cols-3 min-[56rem]:grid-rows-[minmax(0,1fr)]';
const COLUMN = 'start-col grid content-start gap-4 min-[56rem]:min-h-0 min-[56rem]:overflow-y-auto';
// The steps follow each other: the folder opens the other two. A step is a number, then a check once it is settled.
// On a narrow window the steps are one under the other and one is open: its head is then the button that opens it, and a closed one says in a
// word or two what is chosen there. On a wide window the button and the words are not shown.
function ColumnHead({ step, title, closed = title, state, open, chosen, risk, disabled, onOpen }: { step: number; title: string; /** The shorter title of a closed step, which leaves room for what is chosen. */ closed?: string; state: 'done' | 'now' | 'waits'; open: boolean; chosen?: string; risk?: string; disabled?: boolean; onOpen: () => void }) {
  return <div className="start-col__head" data-start-step={state}>
    <span aria-hidden className="start-col__step">{state === 'done' ? <Icon name="check" className="size-3.5" /> : step}</span>
    <h2 className="m-0 min-w-0 truncate text-title font-semibold normal-case tracking-normal text-inherit">{!open && closed !== title ? <><span className="max-[56rem]:hidden">{title}</span><span aria-hidden className="min-[56rem]:hidden">{closed}</span></> : title}</h2>
    {!open && (risk || chosen) && <span data-start-chosen="" className="start-col__chosen">{risk && <strong>{risk}{chosen ? ' · ' : ''}</strong>}{chosen}</span>}
    <button type="button" data-start-open="" className="start-col__open" aria-expanded={open} aria-label={[title, ...(open ? [] : [risk, chosen])].filter(Boolean).join(', ')} disabled={disabled} onClick={onOpen}><Icon name="chevronDown" className="size-4" /></button>
  </div>;
}
// A choice of the "Where" column: its box and words on one line, what it means behind the (i) at its end, which a pointer, the keyboard and
// a tap open.
function CheckLine({ label, about, checked, disabled, onChange }: { label: string; about: string; checked: boolean; disabled?: boolean; onChange: (on: boolean) => void }) {
  return <div className="start-check">
    <label className="touch-row flex min-w-0 items-center gap-2 text-body"><input type="checkbox" checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)} /><span className="min-w-0">{label}</span></label>
    <StartInfo about={label} text={about} />
  </div>;
}
// A touch screen's keyboard would cover the known folders, so the field waits for a tap there.
const touch = () => window.matchMedia?.('(pointer: coarse)')?.matches ?? false;
const lastPart = (path: string) => path.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || path;
// The machine's system beside its name (the same outlines as My machines); a system this build has no outline for gets the plain machine.
/** Whether the machines go side by side in the column: at most three, with names that fit next to each other. */
const machinesFit = (names: readonly string[]) => names.length <= 3 && names.join('').length <= 36;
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

function FolderPath({ path }: { path: string }) {
  const full = visible(path);
  const split = full.search(/[\\/][^\\/]+[\\/]*$/);
  return <span dir="ltr" title={full} className="flex min-w-0 font-mono">
    {split > 0 && <span className="min-w-0 truncate">{full.slice(0, split)}</span>}
    <span className="max-w-full flex-none break-all">{full.slice(Math.max(0, split))}</span>
  </span>;
}

export function StartAgent({ prompts, projects, machines, initialNode, initialPath, initialKind, forTask, ready, readyIntro, again, onAddAgent, trust, trustedOn, askApproval, loadKinds, loadAccounts, loadSessions, onOpenAgent, inspect, list, folders, forgetFolder, stacked, guest, onStart, onClose }: {
  prompts?: SharedSource;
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
  trust?: { id: string; key: string; fingerprint?: string };
  /** Whether a machine trusts this browser; undefined while it has not said whom it trusts. */
  trustedOn?: (node: string) => boolean | undefined;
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
  onStart: (node: string, info: DirectoryInfo, kind: string, separate: boolean, acceptIdentityChange: boolean, launch: { ids: string[]; confirmed: string[]; settings: [string, string][]; account?: string; session?: string; prompt?: PromptSelection }, first?: FirstMessage) => Promise<string | StartRefused | undefined>;
  onClose: () => void;
  // t-19136 F1: the window is not the owner's (as Home's `guest`): with nothing to offer, it says why, not that no machine is online.
  guest?: boolean;
}) {
  // The dialog has no Radix trigger. Remember the opener before the folder input takes focus.
  const [opener] = useState(() => document.activeElement);
  const dismissed = useRef(false);
  const dismiss = () => { dismissed.current = true; onClose(); };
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
  const closeControl = useRef<HTMLButtonElement>(null);
  const forgetting = useKnownFolderForget(forgetFolder, () => closeControl.current);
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
  const [selectedSession, setSession] = useState('');
  const [sessionMode, setSessionMode] = useState<'new' | 'continue'>('new');
  // A list requested in Continue mode can arrive after the person switches to New.
  const session = sessionMode === 'continue' ? selectedSession : '';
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
  const keepContinue = useRef(false);
  const lastAgent = useRef('');
  const latestLoad = useRef(loadSessionRows);
  latestLoad.current = loadSessionRows;
  // Another agent in the same folder keeps "an earlier conversation" when it has them too: the list below is then that agent's.
  useEffect(() => {
    const keep = kindTakesSessions && !!sessionFolder && (keepContinue.current || sessionMode === 'continue');
    keepContinue.current = false;
    loadSessionRows(keep);
  }, [node, kind, kindTakesSessions, sessionFolder, account]); // eslint-disable-line react-hooks/exhaustive-deps
  const pickSessionMode = (next: 'new' | 'continue') => {
    againUsed.current.session = true;
    clearTimeout(relist.current);
    setSessionMode(next);
    if (next === 'new') {
      setSession('');
      return;
    }
    if (!session && Array.isArray(sessions)) {
      const firstFree = sessions.find(sessionStartable)?.id ?? '';
      if (firstFree) setSession(firstFree);
    }
  };
  const pickSession = (id: string) => {
    // An explicit choice, including New conversation, takes precedence over the restart preset.
    againUsed.current.session = true;
    clearTimeout(relist.current);
    setSession(id);
    setSessionMode(id ? 'continue' : 'new');
  };
  const [busy, setBusy] = useState(false);
  const [step, setStep] = useState<Step>('agent');
  // A locale key, or (t-13602) a refused start with no words of its own here, said by `refusalSentence`.
  const [error, setError] = useState<string | StartRefused>();
  // t-19122: what the machine refused because it does not trust this browser yet, to go on with once it does.
  const blocked = useRef<{ at: 'folder' | 'browse' | 'start'; path: string; gen: number }>(undefined);
  const [nowTrusted, setNowTrusted] = useState('');
  // The folder picker: what the machine answered for the folder being looked at.
  // `nearest`: the folder asked for, when it could not be opened and the nearest one above it that could is shown instead (t-6195).
  const [browse, setBrowse] = useState<{ listing?: DirectoryListing; busy: boolean; failed?: boolean; reason?: string; nearest?: string } | undefined>();
  const [canBrowse, setCanBrowse] = useState(!!list);
  const lookGen = useRef(0);
  const look = async (at: string, asked?: string, chosen = chooseGen.current) => {
    if (!list) return;
    const gen = asked === undefined ? ++lookGen.current : lookGen.current;
    setBrowse((b) => ({ listing: b?.listing, busy: true }));
    // Looking again (the machine may trust this browser by now) clears that notice; it comes back if it still holds.
    setError((e) => e === 'approval-not-trusted' ? undefined : e);
    try {
      const listing = await list(node, at);
      if (lookGen.current !== gen) return;
      setBrowse({ listing, busy: false, ...(asked !== undefined ? { nearest: asked } : {}) });
      // The field names the folder shown, so "Use this folder" is always the one in view; it is the person's choice from here on.
      // A path typed or taken while the machine answered is newer than this answer, and stays.
      if (chooseGen.current !== chosen) return;
      typed.current = true;
      changePath(listing.path);
    }
    catch (e) {
      if (lookGen.current !== gen) return;
      // t-6195 (#1269): a folder the machine cannot open (moved or deleted) opens the nearest one above it that it can, else its home.
      if (at && folderGone(e)) { await look(parentPath(at), asked ?? at, chosen); return; }
      // A machine without the command: keep the typed path, and do not offer the picker again.
      if ((e as { code?: string }).code === 'protocol.capability_missing') { setCanBrowse(false); setBrowse(undefined); }
      // RM-26: a machine that does not trust this browser yet says so as it does for a chosen folder (the notice and the command that
      // fixes it, below); nothing is asked by itself.
      else if (directoryReasonKey((e as { code?: string }).code) === 'approval-not-trusted') { setBrowse(undefined); blocked.current = { at: 'browse', path: at, gen: chooseGen.current }; setError('approval-not-trusted'); }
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
  const [cloneRunning, setCloneRunning] = useState(false);
  // What was typed for a clone stays while the person looks for its folder in another tab.
  const cloneDraft = useRef<CloneDraft>({ address: '', name: '', branch: '', submodules: false });
  const tab: FolderTab = cloning && cloneActions ? 'clone' : browse ? 'browse' : 'known';
  const tabs: FolderTab[] = ['known', ...(canBrowse ? ['browse' as const] : []), ...(cloneActions ? ['clone' as const] : [])];
  const pickTab = (next: FolderTab) => {
    if (next === tab) return;
    lookGen.current++;
    setCloning(next === 'clone');
    setBrowse(undefined);
    // t-19464: a folder's refusal does not stay beside the clone's own; a browser the machine does not trust yet keeps its notice.
    if (next === 'clone' && error !== 'approval-not-trusted') setError(undefined);
    if (next === 'browse') void look(absolute(path.trim()));
  };
  // Enter in the field: in the explorer a path that is not the one shown is gone to; otherwise the folder is taken.
  const enter = () => (tab === 'browse' && absolute(path.trim()) && path.trim() !== browse?.listing?.path ? look(path.trim()) : choose());
  const absolute = (p: string) => (p.startsWith('/') || /^[A-Za-z]:[\\/]/.test(p) ? p : '');
  const cloned = (p: string) => { cloneDraft.current = { address: '', name: '', branch: '', submodules: false }; setCloning(false); setBrowse(undefined); changePath(p); void choose(p); };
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
    setNowTrusted('');
    busyRef.current = true;
    const gen = ++chooseGen.current;
    setBusy(true); setError(undefined);
    // For a task the project is the task's: no new project identity is made for the folder (it would make it another project).
    try {
      const next = await inspect(node, at, forTask ? false : createIdentity);
      if (chooseGen.current === gen) {
        setInfo(next);
        // A folder that still needs an answer keeps its step open (a narrow window would fold the question away).
        setStep(next.previousProjectId || (forTask && !sameProject(next.projectId, forTask.projectId)) ? 'where' : 'agent');
        // A Helper whose folder rule is a separate workspace gets one where the folder is a git checkout (the box stays the person's).
        if (ready?.folder === 'workspace' && next.gitRoot) setSeparate(true);
      }
    }
    catch (e) {
      if (folderGone(e)) markGone(node, at);
      if (chooseGen.current === gen) { blocked.current = { at: 'folder', path: at, gen }; setError(directoryReasonKey(refusalCode(e, 'DirectoryInspect'))); }
    }
    finally {
      if (chooseGen.current === gen) { busyRef.current = false; setBusy(false); }
    }
  };
  // The machine said meanwhile that it trusts this browser: a folder that was refused is asked for again. A start is not: a program is
  // started only by a press, so the window says that it can be pressed now. Only a change to yes counts, so a machine that says yes and
  // still refuses is never asked in a circle. (A machine that trusts no device yet has said nothing: that counts as not yes.)
  const trusts = trustedOn?.(node);
  const awaited = useRef(false);
  useEffect(() => {
    if (error !== 'approval-not-trusted') { awaited.current = false; return; }
    if (trusts !== true) { awaited.current = true; return; }
    const from = blocked.current;
    if (!awaited.current || !from) return;
    awaited.current = false;
    setError(undefined);
    if (from.at === 'start') setNowTrusted(node);
    else if (chooseGen.current === from.gen) void (from.at === 'browse' ? look(from.path) : choose(from.path));
  }, [error, trusts]); // eslint-disable-line react-hooks/exhaustive-deps -- only when the notice comes or the machine's word changes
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
  const chosenKind = Array.isArray(kinds) ? kinds.find((k) => k.kind === kind) : undefined;
  const [pickedPrompt, setPickedPrompt] = useState<{key: string; value: PromptSelection}>();
  const promptKey = prompts && chosenKind?.systemPrompt && info && !forTask && !separate && !resuming
    ? JSON.stringify([node, kind, info.projectId, info.path, ready?.id, ready?.role]) : '';
  useEffect(() => { setPickedPrompt(undefined); }, [promptKey]);
  const prompt = promptKey && pickedPrompt?.key === promptKey ? pickedPrompt.value : undefined;
  const go = async () => {
    if (!info || !chosenKind?.installed || busyRef.current) return;
    setNowTrusted('');
    busyRef.current = true;
    const gen = chooseGen.current;
    setBusy(true);
    try {
      const failure = await onStart(node, info, kind, separate && !resuming, acceptIdentityChange, { ids: chosenIds(launch, offered), confirmed: confirmedIds(launch, offered), settings: sending, ...(prompt ? {prompt} : {}), ...(account && kindTakesAccounts ? { account } : {}), ...(session && kindTakesSessions ? { session } : {}) }, first);
      if (chooseGen.current !== gen) return;
      if (!failure) { remember(node, kind, sending, takes); if (ready) rememberKind(ready.id, node, kind); }
      if (failure === 'approval-not-trusted') blocked.current = { at: 'start', path: info.path, gen };
      setError(failure);
    } catch {
      // rejection keeps the dialog interactive
    } finally {
      if (chooseGen.current === gen) { busyRef.current = false; setBusy(false); }
    }
  };
  // The chosen kind; only one the machine has can be chosen.
  const startable = chosenKind?.installed ? chosenKind : undefined;
  // The plain terminal is not an agent: it is chosen with what to start, and the agents are listed without it.
  const shellKind = Array.isArray(kinds) ? kinds.find((k) => k.kind === 'shell' && k.installed) : undefined;
  const agentKinds = Array.isArray(kinds) ? kinds.filter((k) => k.kind !== 'shell') : [];
  const hasAgent = agentKinds.some((k) => k.installed);
  const takesEarlier = !!startable && kindTakesSessions && !!loadSessions;
  const mode: StartModeId = kind === 'shell' ? 'shell' : takesEarlier ? sessionMode : 'new';
  if (kind && kind !== 'shell') lastAgent.current = kind;
  const back = agentKinds.find((k) => k.installed && k.kind === lastAgent.current) ?? agentKinds.find((k) => k.installed && !isRegistryKind(k.kind)) ?? agentKinds.find((k) => k.installed);
  // From the terminal card "an earlier one" is about the agent it goes back to; its conversations are not listed yet.
  const earlierOf = kind === 'shell' ? back : startable;
  const modes: StartCard<StartModeId>[] = [
    ...(hasAgent ? [{ value: 'new' as const, icon: 'chat' as const, title: t('start-session-new'), about: t('start-session-new-about') }] : []),
    ...(hasAgent && loadSessions && agentKinds.some((k) => k.installed && k.sessions) ? [{ value: 'continue' as const, icon: 'history' as const, title: t('start-session-continue'), disabled: !earlierOf?.sessions,
      about: !earlierOf?.sessions ? t('start-session-continue-none') : kind === 'shell' ? t('start-session-continue-about') : Array.isArray(sessions) ? t('start-session-continue-count', { count: sessions.length }) : t('start-session-continue-unknown') }] : []),
    ...(shellKind ? [{ value: 'shell' as const, icon: 'terminal' as const, kind: 'shell', title: visible(shellKind.name), about: t('start-shell-about') }] : []),
  ];
  const pickMode = (next: StartModeId) => {
    if (next === 'shell') { setKind('shell'); return; }
    if (kind === 'shell' && back) {
      keepContinue.current = next === 'continue';
      setKind(back.kind);
    }
    pickSessionMode(next);
  };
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
  const otherProject = !!forTask && !!info && !sameProject(info.projectId, forTask.projectId);

  const unanswered = otherProject || (!!info?.previousProjectId && !acceptIdentityChange);
  const kindName = (k: string) => visible(Array.isArray(kinds) ? kinds.find((x) => x.kind === k)?.name ?? k : k);
  const machineLabel = online.find(m => m.id === node)?.name ?? node;
  const risky = launch.permission !== ASK;
  const chosenRow = Array.isArray(sessions) ? sessions.find((r) => r.id === session) : undefined;
  const sessionName = chosenRow && visible(chosenRow.title || t('start-session-untitled'));
  const summary = !info || !startable ? [] : [visible(machineLabel), visible(lastPart(info.path)), ...(separate && !resuming ? [t('start-summary-separate')] : []),
    ...(takesEarlier ? [sessionMode === 'continue' ? sessionName ?? t('start-session-continue') : t('start-session-new')] : []),
    ...sending.map(([id, value]) => `${settingName(takes.find((x) => x.id === id) as LaunchSettingChoice, t)}: ${value}`)];
  // ADR-0096 decision 7: a Helper needs one agent installed and signed in on the machine; without one the window says so and offers
  // "Add an agent" (nothing is installed or started by it).
  const noAgent = !!ready && Array.isArray(kinds) && !anyAgent(kinds);
  const noneSuggested = !!ready && Array.isArray(kinds) && !noAgent && !pickKind(ready, kinds);
  // Its first message goes to an agent with a conversation, or to a terminal agent whose machine waits for its ready screen
  // (readyAgent/instruction.ts); any other terminal agent starts without it.
  const first = startable ? firstMessageFor(startable.kind, startable.level, online.find((m) => m.id === node)?.capabilities) : undefined;
  const noFirstMessage = !!ready && !!ready.instruction && !!startable && !first;
  // Below 56rem one step is open at a time: the folder's until there is a folder, then the one the person goes to.
  const open: Step = info ? step : 'where';
  const columns = useRef<HTMLDivElement>(null);
  const opened = useRef(open);
  // A step that opens starts at its top, with its head as the place of the keyboard (its button is there on a narrow window only).
  useEffect(() => {
    if (opened.current === open) return;
    opened.current = open;
    const head = columns.current?.querySelector<HTMLElement>('[data-open] .start-col__open');
    const column = head?.closest<HTMLElement>('.start-col'), window = column?.closest<HTMLElement>('.start-scroll');
    if (!head?.offsetParent || !column || !window) return;
    head.focus({ preventScroll: true });
    column.scrollTop = 0;
    window.scrollTop += column.getBoundingClientRect().top - window.getBoundingClientRect().top;
  }, [open]);
  // On a narrow window the machine's folders take the whole step: the field and the tabs go to its top, and the list gets the rest.
  const browsing = !info && tab === 'browse' && !!browse;
  useEffect(() => {
    const head = columns.current?.querySelector<HTMLElement>('[data-open] .start-col__open'), field = columns.current?.querySelector('.start-path');
    const column = head?.closest('.start-col');
    if (browsing && head?.offsetParent && field && column) column.scrollTop += field.getBoundingClientRect().top - head.getBoundingClientRect().bottom - 7;
  }, [browsing]);
  useEffect(() => {
    const asks = columns.current?.querySelector('[data-open] [data-start-asks]');
    if (unanswered && columns.current?.querySelector<HTMLElement>('[data-open] .start-col__open')?.offsetParent) asks?.scrollIntoView?.({ block: 'nearest' });
  }, [unanswered, open]);
  // A touch keyboard takes half of a phone: the window keeps to what is left above it, folds its title and the other steps away (app.css
  // `data-keyboard`), and puts the field being typed in, with what belongs to it, at the top of the step.
  const room = useKeyboardRoom();
  const typing = !!room;
  useEffect(() => {
    const all = columns.current;
    if (!typing || !all) return;
    const show = () => {
      const field = document.activeElement, head = all.querySelector<HTMLElement>('[data-open] .start-col__open');
      const column = head?.closest('.start-col');
      if (!head?.offsetParent || !column || !(field instanceof HTMLInputElement) || !column.contains(field)) return;
      const block = field.closest('.folder-browser, [data-setting]') ?? field;
      column.scrollTop += block.getBoundingClientRect().top - head.getBoundingClientRect().bottom - 8;
    };
    show();
    all.addEventListener('focusin', show);
    return () => all.removeEventListener('focusin', show);
  }, [typing]);
  const tapped = (e: React.MouseEvent, target: string, then: () => void) => { if (e.detail > 0 && !busy && (e.target as HTMLElement).closest(target)) then(); };
  const title = ready ? t('ready-start-title', { name: readyName(ready) }) : t('start-title');
  // The permission choice in words that hold for every agent; an option with a name of its own keeps it.
  const skipName = (o: LaunchOptionChoice) => (o.label === 'option-skip-permissions' ? t('start-permission-skip') : labelOf(o, t));
  // t-4533: an empty column on a wide window says what it waits for (a narrow window shows nothing, as before).
  const wait = <p data-start-wait="" className="m-0 hidden text-caption text-muted min-[56rem]:block">{t('start-choose-folder-first')}</p>;

  return <Dialog.Root open onOpenChange={open => { if (!open && !busy) dismiss(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className={`fixed inset-0 ${stacked ? 'z-50' : 'z-40'} bg-surface-0/70 backdrop-blur-sm`} data-start-stacked={stacked || undefined} />
      {/* Escape in the new folder's name ends only that form, and in the agents' search only the search, and in an open list only the list; the dialog hears the key first, so it has to leave it. */}
      <Dialog.Content onCloseAutoFocus={event => {
        // A successful start or another dialog may already have moved focus.
        if (dismissed.current && document.activeElement === document.body && opener instanceof HTMLElement && opener.isConnected) {
          event.preventDefault();
          opener.focus();
        }
      }} onEscapeKeyDown={(e) => { if ((e.target as HTMLElement | null)?.closest?.('[data-new-folder], [data-start-search=on], [data-start-picker=open]')) e.preventDefault(); }} data-keyboard={typing || undefined} style={room && { '--start-room': `${room.height}px`, '--start-top': `${room.top}px` } as React.CSSProperties}
        aria-describedby={undefined} aria-label={title} data-start-ready={ready ? ready.id : undefined}
        className="start-window fixed left-1/2 top-[8dvh] z-50 flex h-[min(84dvh,48rem)] w-[min(36rem,calc(100vw-1.5rem))] max-[40rem]:top-0 max-[40rem]:h-dvh max-[40rem]:w-full max-[40rem]:rounded-none max-[40rem]:border-0 max-[56rem]:[@media(height<30rem)]:top-0 max-[56rem]:[@media(height<30rem)]:h-dvh -translate-x-1/2 min-[56rem]:top-[5dvh] min-[56rem]:h-[min(90dvh,48rem)] min-[56rem]:max-h-[90dvh] min-[56rem]:w-[min(76rem,calc(100vw-3rem))] flex-col overflow-hidden rounded-l border border-line bg-surface-raised shadow-pop">
        <div className="start-top flex items-center gap-2.5 px-5 py-3">
          <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="terminal" /></span>
          <Dialog.Title className="m-0 flex-1 text-title font-semibold tracking-normal text-ink normal-case">{title}</Dialog.Title>
          <Dialog.Close ref={closeControl} className="ide-iconbtn" aria-label={t('start-cancel')} disabled={busy}><Icon name="close" /></Dialog.Close>
        </div>
        {!online.length ? <div className="px-5 py-4"><p className="m-0">{t(guest && machines.length === 0 ? 'start-guest-none' : 'start-no-machines')}</p></div> : <div className="start-scroll flex min-h-0 flex-col overflow-y-auto border-t border-edge min-[56rem]:flex-1">
          {ready && <p data-start-ready-intro="" className="m-0 px-5 py-3 text-body text-muted">{t(readyIntro ?? (ready.role ? 'team-start-intro' : 'ready-start-intro'), { name: readyName(ready) })}</p>}
          {forTask && <p data-start-for-task="" dir="auto" className="mx-5 my-3 break-words rounded-m border border-line-accent bg-tint-accent px-3 py-2.5 text-body text-ink">{t('start-for-task', { title: visible(forTask.title), project: visible(forTask.project) })}</p>}
          {/* t-4533: on a wide window three columns side by side, so nothing is scrolled out of view: where, which agent, how it acts.
              Each column scrolls by itself when its lists are long; a narrow window shows them one under the other, in the same order. */}
          <div ref={columns} data-start-columns="" className={COLUMNS}>
          <div data-start-column="where" data-open={open === 'where' || undefined} className={COLUMN}>
          <ColumnHead step={1} title={t('start-step-where')} state={info && !unanswered ? 'done' : 'now'} open={open === 'where'} onOpen={() => setStep('where')} risk={unanswered && !otherProject ? t('start-step-unanswered') : undefined}
            chosen={info && [visible(machineLabel), visible(lastPart(info.path))].join(' · ')} />
          <div className="start-section grid gap-2">
            <h3 className={H}>{t('start-machine')}</h3>
            <div>
              {/* A few machines side by side; more, or long names, in a list, so the row never wraps or cuts a name. */}
              {machinesFit(online.map(machineName))
                ? <StartSwitch label={t('start-machine')} value={node} disabled={busy} onChange={(id) => { if (id !== node) changeNode(id); }}
                  items={online.map((m) => ({ value: m.id, label: machineName(m), icon: OS_ICON[m.os] ?? 'machine' }))} />
                : <StartPicker wrapLabel label={t('start-machine')} value={node} disabled={busy} onChange={(id) => { if (id !== node) changeNode(id); }}
                  items={online.map((m) => ({ value: m.id, label: machineName(m), icon: OS_ICON[m.os] ?? 'machine', note: m.agentsRunning > 0 ? t('machine-agents', { count: m.agentsRunning }) : undefined }))} />}
            </div>
          </div>

          {ready && noAgent && <div data-ready-none="" className="@container">
            <Callout tone="info" icon="terminal" title={t('ready-none-title', { name: readyName(ready) })}
              actions={onAddAgent ? <Button variant="primary" size="sm" onClick={onAddAgent}><Icon name="plus" className="size-3.5" />{t('ready-add-agent')}</Button> : undefined}>
              <span className="text-caption text-muted">{t('ready-none-body', { name: readyName(ready), machine: machineLabel })}</span>
            </Callout>
          </div>}
          <div className="start-section grid gap-2">
            <h3 className={H}>{t('ide-folder-chosen')}</h3>
            {info ? <>
              {/* The way back leads, at the side one came from; what the agent does there is a note under the box, not a part of the folder. */}
              <div className="start-folder" data-start-folder="">
                <button type="button" className="start-folder__back" disabled={busy} aria-label={t('ide-folder-change')} title={t('ide-folder-change')} onClick={() => setInfo(undefined)}><Icon name="move" className="size-4 rotate-180 rtl:rotate-0" /><span>{t('start-folder-back')}</span></button>
                <div className="grid min-w-0 flex-1 content-center gap-0.5 px-3 py-2">
                  <p className="m-0 flex min-w-0 items-start gap-2"><Icon name="folder" className="mt-0.5 size-4 flex-none text-accent" /><span dir="ltr" className="min-w-0 break-all font-mono text-body font-medium text-ink">{visible(info.path)}</span></p>
                  {info.branch && info.gitRoot && <p className="m-0 flex min-w-0 items-center gap-2 text-caption text-muted"><Icon name="branch" className="size-4 flex-none p-px" /><span className="truncate" title={visible(info.branch)}>{visible(info.branch)}</span></p>}
                  {info.portable && <p className="m-0 break-all text-caption text-muted">{t('start-project-id', { id: visible(info.projectId) })}</p>}
                </div>
              </div>
              <p className="start-note"><Icon name="info" className="size-3.5" />{t(separate && !resuming ? 'start-in-worktree' : 'start-in-directory')}</p>
            </> : <>
              {/* The field and its button are one control; a clone has an address and a folder of its own, so there they are not shown. */}
              {tab !== 'clone' && <div className="start-path">
                <div className="start-path__field">
                  <input dir="ltr" value={path} disabled={busy} autoFocus={!touch()} className="min-w-0 flex-1 font-mono text-body" aria-label={t('start-directory')} onChange={e => { typed.current = true; changePath(e.target.value); }} onKeyDown={e => { if (e.key === 'Enter' && !e.nativeEvent.isComposing && e.keyCode !== 229 && path.trim() && !busyRef.current) void enter(); }} placeholder={t('start-directory-placeholder')} />
                  {path && <span aria-hidden="true"><FolderPath path={path} /></span>}
                </div>
                <Button variant="primary" className="max-[56rem]:hidden" disabled={!path.trim() || busy} onClick={() => void choose()}>{t('start-select-directory')}</Button>
              </div>}
              {/* One way to a folder at a time: a known one, the machine's folders, or a repository cloned there. A clone that runs holds the tabs. */}
              {tabs.length > 1 && <FolderTabs tabs={tabs} value={tab} disabled={busy || cloneRunning} onChange={pickTab} />}
              {cloneActions && tab === 'clone' && <CloneRepo key={node} guest={guest} node={node} parent={absolute(path.trim())} actions={cloneActions} draft={cloneDraft.current} onCloned={cloned} onRunning={setCloneRunning} />}
              {browse && tab === 'browse' && <FolderBrowser listing={browse.listing} busy={browse.busy} disabled={busy} nearest={browse.nearest}
                failed={browse.failed ? t(browse.reason ?? 'start-browse-failed') : undefined} onOpen={(p) => void look(p)}
                newFolder={makeFolder && browse.listing ? (form) => <NewFolder node={node} parent={browse.listing?.path ?? ''} make={makeFolder} {...form} /> : undefined} />}
              {tab === 'known' && known.length === 0 && tabs.length > 1 && <p data-start-known-none="" className="m-0 text-caption text-muted">{t('start-known-none')}</p>}
              {known.length > 0 && tab === 'known' && <div className="grid min-w-0 grid-cols-1 gap-1">
                {tabs.length < 2 && <span className="text-caption text-muted">{t('ide-folder-known')}</span>}
                <ul className="m-0 grid grid-cols-1 max-h-44 list-none gap-0.5 overflow-y-auto p-0 min-[56rem]:max-h-80">
                  {known.map(p => <li key={p.path} className="flex min-w-0 items-center gap-1"><button type="button" className="kit-row min-w-0 flex-1 py-1.5" disabled={busy} aria-current={p.path === path ? 'true' : undefined} onClick={() => { changePath(p.path); void choose(p.path); }}>
                    <Icon name="folder" className="size-4 text-muted" /><span className="min-w-0 flex-1"><span className="block truncate">{visible(p.label)}</span><span className="block text-caption text-muted"><FolderPath path={p.path} /></span></span>
                    {isGone(node, p.path) && <span data-start-known-missing="" className="kit-tag flex-none" title={t('start-known-missing-hint')}>{t('start-known-missing')}</span>}
                  </button>
                  {forgetting.button(node, p, isGone(node, p.path), busy)}</li>)}
                </ul>
                {forgetting.error}
              </div>}
              {!forTask && <CheckLine label={t('start-portable')} about={t('start-portable-explain')} checked={createIdentity} disabled={busy} onChange={setCreateIdentity} />}
            </>}
          </div>

          {otherProject && forTask && <p role="alert" className="m-0 text-body text-danger">{t('start-for-task-other-project', { project: visible(forTask.project) })}</p>}
          {info && (info.gitRoot || info.previousProjectId) && <div className="start-section grid gap-2" data-start-asks={unanswered || undefined}>
              <h3 className={H}>{t('ide-options')}</h3>
              {info.gitRoot && <CheckLine label={t('start-separate-worktree')} about={resuming ? t('start-session-own-folder') : t('start-separate-explain')} checked={separate && !resuming} disabled={busy || resuming} onChange={setSeparate} />}
              {info.previousProjectId && <CheckLine label={t('start-identity-change')} about={t(info.gitRoot && info.previousProjectId.startsWith('folder:') ? 'start-identity-now-git' : 'start-identity-explain')} checked={acceptIdentityChange} disabled={busy} onChange={(on) => { setAcceptIdentityChange(on); if (on) setStep('agent'); }} />}
            </div>}
          </div>
          <div data-start-column="agent" data-open={open === 'agent' || undefined} className={`${COLUMN} min-[56rem]:flex min-[56rem]:flex-col`}
            onClick={(e) => tapped(e, '.start-row__main, [data-start-card=continue]', () => setStep('how'))}>
          {/* A tap on an agent or on an earlier conversation goes on to the last step; the keyboard, which only moves through them, does not. */}
          <ColumnHead step={2} title={t('ide-agent-pick')} state={info ? 'now' : 'waits'} open={open === 'agent'} disabled={!info} onOpen={() => setStep('agent')}
            chosen={info && startable ? kindName(kind) : undefined} />
          {!info ? wait : <>
            {modes.length > (shellKind ? 0 : 1) && <div className="start-section grid gap-2" data-start-session-choice="">
              <h3 className={H}>{t('start-session-choice')}</h3>
              <StartCards label={t('start-session-choice')} cards={modes} value={mode} disabled={busy} onChange={pickMode} />
              {kind === 'shell' && machineOs === 'windows' && <p className="m-0 text-caption text-muted">{t('start-windows-shell')}</p>}
            </div>}
            {(kind !== 'shell' || !hasAgent) && <div className="start-section grid gap-2">
              <h3 className={H}>{t('start-which')}</h3>
              {kinds === 'loading' ? <p className="muted m-0">{t('start-loading')}</p> : kinds === 'failed' ? <p role="alert" className="m-0 text-danger">{t('start-kinds-failed')}</p> : kinds.length === 0 ? <p className="muted m-0">{t('start-no-kinds')}</p> :
                <KindCards kinds={agentKinds} value={kind} onChange={setKind} disabled={busy} label={t('start-which')} why={(k) => t(...missingNote(k, machineOs)!)} />}
              {startable && <StartLimitHint tool={kind} machineId={node} />}
              {ready && noneSuggested && <p role="note" data-ready-other="" className="m-0 text-caption text-muted">{t('ready-none-suggested', { name: readyName(ready) })}</p>}
              {ready && noFirstMessage && <p role="note" data-ready-terminal="" className="m-0 text-caption text-muted">{t('ready-terminal-note', { name: readyName(ready) })}</p>}
              {Array.isArray(kinds) && initialKind && !kinds.some(k => k.installed && k.kind === initialKind) && <p role="note" className="m-0 text-caption text-muted">{t('start-terminal-missing', { kind: initialKind })}</p>}
            </div>}
          </>}
          </div>
          <div data-start-column="how" data-open={open === 'how' || undefined} className={COLUMN}>
          <ColumnHead step={3} title={t(info && takesEarlier && sessionMode === 'continue' ? 'start-step-earlier' : 'start-step-settings')} closed={t('start-step-settings')} state={info ? 'now' : 'waits'} open={open === 'how'} disabled={!info} onOpen={() => setStep('how')}
            risk={info && risky ? t('start-summary-skips') : undefined}
            chosen={!info || !startable ? undefined : [...(takesEarlier && sessionMode === 'continue' ? [sessionName ?? t('start-session-choose-sheet')] : []), ...sending.map(([, value]) => value)].join(' · ') || (risky ? undefined : t('setting-default-short'))} />
          {!info ? wait : <>
            {/* Which earlier conversation: first in this column, where it has the room, not under the agents where it is out of view. */}
            {takesEarlier && sessionMode === 'continue' && <div className="start-section grid gap-2">
              <SessionPick rows={sessions} value={session} onChange={pickSession} onRefresh={() => loadSessionRows(true)} now={listedAt}
                onOpen={onOpenAgent ? (agentId) => onOpenAgent(node, agentId) : undefined} disabled={busy} />
            </div>}
            {startable && kindTakesAccounts && loadAccounts && <AccountPick rows={accounts} value={account} onChange={setAccount} onRefresh={loadAccountRows} disabled={busy} />}
            {prompts && promptKey && <PromptChoice key={promptKey} draftScope={promptKey} role={ready?.role} source={prompts} project={info.projectId} kind={kind} value={prompt}
              change={value => setPickedPrompt(value ? {key: promptKey, value} : undefined)} disabled={busy} />}
            {takes.length > 0 && <LaunchSettings settings={takes} chosen={chosen} onChange={setChosen} disabled={busy} />}
            {offered.length > 0 && <div className="start-section grid gap-2">
              <h3 className={H}>{t('start-permissions')}</h3>
              {/* ADR-0059: asking is the default. Picking one that skips permissions only asks first, in a dialog of its own and every time, so the
                  cards show the confirmed choice; once confirmed its card is red (ADR-0102). */}
              {skips.length > 0 && <StartCards wide label={t('start-permissions')} value={launch.permission} disabled={busy}
                onChange={(id) => setLaunch((s) => pickPermission(s, id))}
                cards={[{ value: ASK, icon: 'lock', title: t('start-permission-ask'), about: t('start-permission-ask-about') },
                  ...skips.map((o) => ({ value: o.id, icon: 'bolt' as const, risk: true, title: skipName(o), about: t('start-permission-skip-about') }))]} />}
              {plain.map((o) => <label key={o.id} className="flex items-center gap-2 text-body"><input type="checkbox" checked={launch.harmless.includes(o.id)} disabled={busy} onChange={e => { const on = e.target.checked; setLaunch((s) => toggleHarmless(s, o.id, on)); }} />{labelOf(o, t)}</label>)}
            </div>}
            {startable && takes.length === 0 && offered.length === 0 && !(kindTakesAccounts && loadAccounts) && <p data-start-nothing="" className="m-0 text-caption text-muted">{t('start-nothing-to-set', { kind: kindName(kind) })}</p>}
          </>}
          </div>
          </div>
          {!error && info && nowTrusted === node && <p role="status" data-start-now-trusted="" className="m-0 border-t border-edge px-5 py-3 text-ink">{t('trust-now', { machine: machineLabel })}</p>}
          {error && <div className="border-t border-edge px-5 py-3">{error === 'approval-not-trusted' && trust
            ? <TrustHint machine={machineLabel} os={machineOs} binary={binary} fingerprint={trust.fingerprint} goesOn={trusts === false && blocked.current?.at !== 'start'} askApproval={askApproval?.can(node) ? askApproval.ask : undefined} />
            : <p role="alert" className="m-0 text-danger">{typeof error === 'string' ? t(...refusalWords(error, chosenKind?.program)) : refusalSentence(error.refusal, START_OUTCOME, machineLabel)}</p>}</div>}
        </div>}
        {forgetting.dialog}
        <ConfirmDialog stacked keepFirst open={!!pendingOption} icon="bolt" title={t('session-confirm-title')} body={pendingOption ? t('start-confirm-skip-body', { name: skipName(pendingOption) }) : ''}
          cancel={t('session-confirm-no')} confirm={t('start-permission-skip-yes')} onCancel={() => setLaunch(keepAsking)} onConfirm={() => setLaunch(confirmSkip)} />
        <div className="start-foot flex flex-wrap items-center justify-end gap-x-2 gap-y-2.5 border-t border-edge px-5 py-3">
          {info && startable && <div className="me-auto grid min-w-0 flex-1 basis-56 gap-0.5 max-[56rem]:hidden"><AppearsAs kind={kind} />
            {/* What the button starts, read beside it: the last look before it, without one more question. */}
            <p data-start-summary="" className="start-summary" title={summary.join(' · ')}>{risky && <strong>{t('start-summary-skips')} · </strong>}{summary.join(' · ')}</p></div>}
          <Button disabled={busy} onClick={dismiss}>{t('start-cancel')}</Button>
          {/* On a narrow window the folder's button is here, in view however far its list is scrolled, and names the folder it takes. */}
          {!info && online.length > 0 && tab !== 'clone' && <Button variant="primary" className="min-[56rem]:hidden" data-start-use-folder="" disabled={!path.trim() || busy} onClick={() => void choose()}>
            <span className="truncate">{path.trim() ? t('start-use-folder', { name: visible(lastPart(path.trim())) }) : t('start-select-directory')}</span></Button>}
          {info && <Button variant="primary" disabled={busy || !startable || otherProject || !!launch.pending || (!!info.previousProjectId && !acceptIdentityChange) || (kindTakesSessions && !!loadSessions && sessionMode === 'continue' && !session)} onClick={() => void go()}>{kindTakesSessions && loadSessions && sessionMode === 'continue' ? t('start-go-continue') : t('start-go')}</Button>}
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
