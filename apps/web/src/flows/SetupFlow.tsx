// t-6005 (ADR-0169 decisions 5 to 7, docs/ux/flows.md "Set up a flow"): the owner sets a flow up for a project. The steps are drawn from
// the exact text that is signed (flowRead.ts, checked against the node's own reading); each part is given to a role or one agent, with a
// way on when nobody runs it; machine permissions are available beside their status; the limits and the time are the owner's. Start flow
// stays off, with its reason beside it, while the text is refused or a part has no running agent (agent-224's review).
import './setupWords';
import { teamMaybe, teamRefused } from '../net/teamActions';
import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useId, useMemo, useRef, useState } from 'react';
import { ReviewConfirm, reviewRefusal } from '../components/BoardReviewSwitch';
import { restoreDialogFocus, type DialogReturnFocus } from '../components/kit/dialogFocus';
import { Icon } from '../components/Icon';
import { useDiscardChanges } from '../components/kit/useDiscardChanges';
import { Button, Callout, SegmentedControl } from '../components/kit';
import { onFontsLoaded } from '../design/fontsLoaded';
import { t } from '../i18n';
import { TEAM_ROLES, type TeamRoleName } from '../net/team';
import { hubNow } from '../net/hubClock';
import { resetShortText } from '../net/quota';
import { visible } from '../net/hidden';
import { commandLine, flowOverlap, slotWord, stepSentence, type Flow, type FlowBinding } from './flow';
import { errorText, sharedRefusal } from '../net/errorText';
import { checksByHolder } from './flowCheckHolders';
import { giveAfterAccept, moveAfterGive } from './flowPaths';
import { edgeAt, edgeKeysOf, type EdgePath } from './flowEdit';
import { readFlow, type FlowError } from './flowRead';
import { machineFlowPermissionLabel } from '../components/MachineFlow';
import { FlowSetupMachines, type FlowMachineWarning } from './FlowSetupMachines';
import { FlowEditor } from './FlowEditor';
import { FlowSteps } from './FlowSteps';
import { needsTextEdit } from './flowEdit';
import { confirmedSpecialist } from './SpecialistFlow';
import { MAX_FLOWS, type SpecialistPin } from '../net/flowEnable';
import { RunningRole, PartRoleStart, PartRunAgain, useAssignmentLabels } from './PartRoleStart';
import { templateDrafts, templateOf, type FlowTemplate } from './flowTemplate';
import { FlowTemplates } from './FlowTemplates';
import { agentChoice, SETUP_DEFAULT_LIMITS, flowKeyParts, type FlowLimits, type FlowMachine, type FlowSource, type FlowState, type FlowTeam, type ProjectFlow } from './flowSource';
import './flows.css';

export const FLOW_HOURS: readonly number[] = [1, 2, 4, 8, 12, 24];
export const DEFAULT_FLOW_HOURS = 4;
const TASKS: readonly number[] = [1, 3, 5, 10, 20, 50, 100];
const STEPS: readonly number[] = [20, 50, 100, 200, 500];
const CHECKS: readonly number[] = [5, 10, 20, 60, 120];
const enc = new TextEncoder();

const FRIENDLY_KEY: Record<string, string> = {
  next: 'flow-edit-way-next',
  if_true: 'flow-edit-way-if-true',
  if_false: 'flow-edit-way-if-false',
  given_back: 'flow-edit-way-given-back',
  timeout: 'flow-edit-way-timeout',
  returned: 'flow-edit-way-returned',
  argv: 'flow-edit-command',
  dir: 'flow-edit-dir',
  timeout_s: 'flow-edit-timeout',
  seconds: 'flow-edit-seconds',
};

function friendlyKey(key: string | undefined, flow?: Flow): string {
  if (!key) return '';
  if (!flow) return key;
  if (key.endsWith('.exhausted')) return t('flow-edit-way-exhausted');
  const labelKey = FRIENDLY_KEY[key];
  return labelKey ? t(labelKey) : key;
}

/** A refusal of the window's reading, in words: the step and what is wrong. When `flow` is known (visual editor), shows step number and plain field/way labels instead of raw TOML names. */
export function refusalLine(e: FlowError, flow?: Flow): string {
  const stepIndex = flow && e.at ? flow.steps.findIndex((s) => s.id === e.at) : -1;
  const where = stepIndex >= 0 ? t('flow-refused-at-num', { n: stepIndex + 1 }) : e.at ? t('flow-refused-at', { step: e.at }) : '';
  const key = friendlyKey(e.key, flow);
  const what = (() => {
    switch (e.code) {
      case 'too_large': return t('flow-refused-too-large');
      case 'not_text': case 'not_toml': return t('flow-refused-not-toml');
      case 'format': return t('flow-refused-format');
      case 'unknown_key': return t('flow-refused-unknown-key', { key });
      case 'missing': return t('flow-refused-missing', { key });
      case 'invalid': return e.key === 'argv' ? t('flow-refused-argv') : t('flow-refused-invalid', { key });
      case 'duplicate_id': return t('flow-refused-duplicate', { step: e.at });
      case 'unknown_step': return t('flow-refused-unknown-step', { key });
      case 'unknown_slot': return t('flow-refused-unknown-slot', { key });
      case 'edge': return t('flow-refused-edge', { key });
      case 'branch': return t('flow-refused-branch');
      case 'unreachable': return t('flow-refused-unreachable');
    }
  })();
  return where ? `${where}: ${what}` : what;
}

/** A part's first choice: the role of the slot's own name, else what the flow in force bound it to, else nothing. */
function firstBinding(slot: string, current?: ProjectFlow): FlowBinding | undefined {
  const kept = current?.bindings.find((b) => b.slot === slot);
  if (kept) return kept;
  const role = TEAM_ROLES.find((r) => r === slot.replace(/-/g, '_'));
  return role ? { slot, role } : undefined;
}

function namedAgent(team: FlowTeam | undefined, id: Pick<FlowTeam['agents'][number], 'node' | 'agent' | 'firstRun'>) {
  const key = agentChoice(id);
  return team?.agents.find(a => agentChoice(a) === key);
}

/** Whether a part has a running agent: its role's running holders (with count when more than one), or the one agent it is given to. */
function partRuns(binding: FlowBinding | undefined, team: FlowTeam | undefined): { runs: boolean; who?: string; whoTitle?: string; runningCount: number; role?: TeamRoleName; /** Nobody runs under it, but its agent runs again (t-17060). */ again?: boolean } {
  if (!binding) return { runs: false, runningCount: 0 };
  if ('role' in binding) {
    const holders = team?.roles.filter((r) => r.role === binding.role) ?? [];
    const running = holders.filter((r) => r.agent?.running);
    const holder = running[0]?.agent ?? holders[0]?.agent;
    const who = !holder ? undefined
      : running.length > 1
        ? t('flow-part-who-more', { agent: visible(holder.name), machine: visible(holder.machine), count: running.length - 1 })
        : t('flow-part-who', { agent: visible(holder.name), machine: visible(holder.machine) });
    const whoTitle = running.length > 1
      ? running.map((r) => t('flow-part-who', { agent: visible(r.agent!.name), machine: visible(r.agent!.machine) })).join(', ')
      : who;
    // The agent to name is the one that runs again, when there is one.
    const again = running.length ? undefined : holders.find((r) => r.agent?.again)?.agent;
    const name = again && t('flow-part-who', { agent: visible(again.name), machine: visible(again.machine) });
    return { runs: running.length > 0, who: name ?? who, whoTitle: name ?? whoTitle, runningCount: running.length, role: binding.role, ...(again ? { again: true } : {}) };
  }
  const agent = namedAgent(team, binding.agent);
  const who = t('flow-part-who', { agent: visible(binding.agent.name), machine: visible(agent?.machine ?? '') });
  return { runs: !!agent?.running, who, whoTitle: who, runningCount: agent?.running ? 1 : 0, ...(agent?.again && !agent.running ? { again: true } : {}) };
}

const HOUR_MS = 3_600_000;
/** Node/hub refuse a FlowEnable whose issued_at_ms is off by > 15 min; ask to re-review after 10 min. */
const CONFIRM_MAX_AGE_MS = 10 * 60_000;
const hexOf = (b: Uint8Array): string => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');
async function sha256Hex(bytes: Uint8Array): Promise<string> {
  return hexOf(new Uint8Array(await crypto.subtle.digest('SHA-256', bytes as BufferSource)));
}

/** All holders covered by a part's binding (running or not), for the signing confirmation summary. */
/** t-6990: whether the part's running agent acts without asking, which the writer refuses a give to unless "also give tasks to agents that act without asking" is ticked. */
function partActsFreely(binding: FlowBinding | undefined, team: FlowTeam | undefined): boolean {
  if (!binding) return false;
  if ('role' in binding) return !!team?.roles.some((r) => r.role === binding.role && r.agent?.running && r.agent.actsFreely);
  return !!namedAgent(team, binding.agent)?.actsFreely;
}

function partHolders(binding: FlowBinding | undefined, team: FlowTeam | undefined): { who: string; running: boolean }[] {
  if (!binding) return [];
  if ('role' in binding) {
    return (team?.roles ?? [])
      .filter((r) => r.role === binding.role && r.agent)
      .map((r) => ({ who: t('flow-part-who', { agent: visible(r.agent!.name), machine: visible(r.agent!.machine) }), running: r.agent!.running }));
  }
  const agent = namedAgent(team, binding.agent);
  return [{ who: t('flow-part-who', { agent: visible(binding.agent.name), machine: visible(agent?.machine ?? '') }), running: !!agent?.running }];
}

/** Online machines hosting a bound part's running agents. Match by node id or fall back to the display name when no id is available. */
function boundRunningMachines(
  binding: FlowBinding | undefined,
  team: FlowTeam | undefined,
  machines: readonly FlowMachine[],
): FlowMachine[] {
  if (!binding) return [];
  const refs: { node?: string; machine: string }[] = 'role' in binding
    ? (team?.roles ?? [])
        .filter((r) => r.role === binding.role && r.agent?.running)
        .map((r) => ({ node: r.agent!.node, machine: r.agent!.machine }))
    : (() => {
        const a = namedAgent(team, binding.agent);
        return a?.running ? [{ node: a.node, machine: a.machine }] : [];
      })();
  const seen = new Set<string>();
  const out: FlowMachine[] = [];
  for (const ref of refs) {
    const m = machines.find((x) => ref.node === undefined ? x.name === ref.machine : x.id === ref.node);
    if (m && m.online !== false && !seen.has(m.id)) { seen.add(m.id); out.push(m); }
  }
  return out;
}

/** Policy warnings for bound parts, with a project-wide fallback when no part can be named. */
function computeMachineWarnings(
  flow: Flow | undefined,
  bindings: readonly FlowBinding[],
  team: FlowTeam | undefined,
  machines: readonly FlowMachine[],
): FlowMachineWarning[] {
  const checks = flow ? flow.steps.flatMap((s, i) => (s.kind === 'check' ? [i + 1] : [])) : [];
  const soleMachine = machines.length === 1 ? [machines[0]!.id] : [];
  // A named action must identify one visible machine even for bindings that only report a display name.
  const targets = (matching: typeof machines) => matching
    .filter((match) => !machines.some((machine) => machine.id !== match.id && machine.name === match.name))
    .map((machine) => machine.id);
  const checkSteps = flow && checks.length > 0 ? checksByHolder(flow) : undefined;
  const off: FlowMachineWarning[] = [];
  const noChecks: FlowMachineWarning[] = [];
  for (const slot of flow?.slots ?? []) {
    const b = bindings.find((x) => x.slot === slot);
    const ms = boundRunningMachines(b, team, machines);
    if (ms.length === 0) continue;
    if (ms.every((m) => m.choice === 'off')) {
      off.push({
        kind: 'off',
        slot,
        targets: targets(ms),
        text: t('flow-setup-warn-part-off', { part: slotWord(slot), machines: ms.map((m) => visible(m.name)).join(', ') }),
      });
      continue;
    }
    const steps = checkSteps?.get(slot);
    // A machine that can receive work can be picked before the runner reaches its check.
    const giveOnly = ms.filter((m) => m.choice === 'give');
    if (steps && giveOnly.length > 0) {
      noChecks.push({
        kind: 'no-checks',
        slot,
        targets: targets(giveOnly),
        text: t('flow-setup-warn-part-no-checks', {
          part: slotWord(slot),
          machines: giveOnly.map((m) => visible(m.name)).join(', '),
          steps: steps.join(', '),
          count: steps.length,
        }),
      });
    }
  }
  if (off.length > 0 || noChecks.length > 0) return [...off, ...noChecks];
  // An offline machine's row already says its permission is unavailable. A project-wide claim needs every machine's status.
  if (machines.some((m) => m.online === false)) return [];
  if (machines.every((m) => m.choice === 'off')) {
    return [{ kind: 'off', targets: soleMachine, text: t('flow-setup-warn-no-machines') }];
  }
  if (checks.length > 0 && machines.every((m) => m.choice !== 'give_and_check')) {
    return [{
      kind: 'no-checks', targets: soleMachine,
      text: t('flow-setup-warn-no-checks', { steps: checks.join(', '), count: checks.length }),
    }];
  }
  return [];
}

/** Frozen snapshot of the exact bytes and choices to be signed (t-6976): editing clears it so the person must review again. */
interface PendingSign {
  specialists?: { teamVersion: string; pins: SpecialistPin[] };
  teamVersion: string | undefined;
  /** The selected flow this confirmation was prepared against, not an earlier draft's opening version. */
  flowShaAtConfirm: string | undefined;
  /** The flows in force then, when the statement ends all of them (v1): the board takes it whatever runs by now, so it is asked again
   *  when they changed. With v2 the board itself refuses a flow that is not there any more. */
  endsAtConfirm?: string;
  bytes: Uint8Array;
  flow: Flow;
  sha8?: string;
  bindings: FlowBinding[];
  takes: { n: number; column: 'todo' | 'blocked'; label?: string; matched?: number }[];
  parts: { slot: string; label: string; role?: string; specialist?: { name: string; instructions: string }; holders: { who: string; running: boolean }[] }[];
  checks: { n: number; command: string; dir: string; timeoutS: number; envPairs: string[]; metric?: { after: string; atLeast?: number; atMost?: number } }[];
  messages: { n: number; to: string; text: string }[];
  edgeNotes: { from: number; to: number; note: string; tail: boolean }[];
  machines: FlowMachine[];
  machineWarnings: readonly FlowMachineWarning[];
  limits: FlowLimits;
  hours: number;
  issuedAtMs: number;
  expiresAtMs: number;
  includeSkipPermissions: boolean;
  replacing?: { name: string; state: FlowState; expiresAtMs?: number };
  /** t-13563: the flow in force was changed in another window after this dialog opened. */
  changedElsewhere?: true;
  /** F518993: the whole hash of `bytes`, once known. */
  sha?: string;
  /** F518993: the form's draft as this signing took it (`draftKey`), to tell later edits from it. */
  draft: string;
  /** ADR-0169 Amendment D (t-11088 c3): signed under v2, `''` added beside `beside`, a hash replacing that flow; absent, v1. */
  replaces?: string;
  beside?: string[];
  multipleAfter?: boolean;
  /** v1 where several flows are in force: every one of them ends. */
  replacesAll?: string[];
}

const bindingValue = (b: FlowBinding | undefined): string => (!b ? '' : 'role' in b ? `role:${b.role}` : agentChoice(b.agent));

export function SetupFlowDialog({ source, flowKey, current, onClose, returnFocus, fallbackFocus }: {
  source: FlowSource; flowKey: string; current?: ProjectFlow; onClose: () => void;
} & DialogReturnFocus) {
  const reviewButton = useRef<HTMLButtonElement>(null);
  const startButton = useRef<HTMLButtonElement>(null);
  const cancelButton = useRef<HTMLButtonElement>(null);
  const supportsSpecialists = source.specialistsOffered?.(flowKey);
  const existing = current?.specialists;
  const [pinned, setPinned] = useState(() => new Map(existing?.pins.map(p => [p.slot, p])));
  // F518992: Change… and Set up again… start from the flow's own signed text (a specialist flow's, else the statement's), so signing
  // it unchanged enables the same flow again; the template only where the window holds no text.
  const [drafts] = useState(templateDrafts);
  const startText = existing?.text ?? current?.text;
  const [from, setFrom] = useState<'template' | 'paste'>(startText ? 'paste' : 'template');
  const [text, setText] = useState(() => startText ? new TextDecoder().decode(startText) : drafts[0]!.text);
  const [openedText, setOpenedText] = useState(text);
  const [editing, setEditing] = useState(false);
  // t-13563: the version of the flow in force this dialog opened on (or started again from); another window's change of it is said,
  // never applied by itself, so the person's own text stays.
  const [openedSha, setOpenedSha] = useState(current?.sha);
  // F518993: the statement this window sent whose answer was lost (its version and issue time: an unchanged text has the version already
  // in force). It is never sent again by itself; when a flow in force comes back as this very statement, it was done, and the dialog ends
  // as on its answer. Set only on a lost answer, cleared by a real refusal and by the next signing.
  const sentLost = useRef<{ sha: string; issuedAtMs: number; draft: string; edited?: true } | undefined>(undefined);
  const [template, setTemplate] = useState<string | undefined>(() => templateOf(text, drafts)?.name);
  /** The template the person chose while the text holds their own edits: it replaces them only after they confirm. */
  const [confirmReset, setConfirmReset] = useState<FlowTemplate>();
  const applyTemplate = (next: FlowTemplate) => {
    clearPending(); setConfirmReset(undefined); setFrom('template'); setTemplate(next.name); setText(next.text); setEditing(false);
  };
  const chooseTemplate = (next: FlowTemplate) => {
    clearPending();
    if (templateOf(text, drafts) || text.trim() === '') applyTemplate(next);
    else setConfirmReset(next);
  };
  const reading = useMemo(() => readFlow(enc.encode(text)), [text]);
  const flow: Flow | undefined = reading.ok ? reading.flow : undefined;
  const textOnly = useMemo(() => !!flow && needsTextEdit(flow), [flow]);
  const lastValidFlow = useRef<Flow | undefined>(flow);
  if (flow) lastValidFlow.current = flow;
  const partsFlow = flow ?? lastValidFlow.current;
  const [chosen, setChosen] = useState<ReadonlyMap<string, FlowBinding | null>>(new Map());
  const [limits, setLimits] = useState<FlowLimits>(current?.limits ?? SETUP_DEFAULT_LIMITS);
  const [hours, setHours] = useState(DEFAULT_FLOW_HOURS);
  const [skip, setSkip] = useState(current?.includeSkipPermissions ?? false);
  // ADR-0169 Amendment D (t-11088 c3): where the board takes several flows, this one is added beside the flows in force ('add') or
  // replaces the one named by its hash; changing a flow in force starts on replacing it.
  const inForce = (source.flows?.(flowKey) ?? []).filter((f) => f.state === 'enabled' || f.state === 'budget_spent');
  const [placement, setPlacement] = useState<string>(() => (current && (current.state === 'enabled' || current.state === 'budget_spent') ? current.sha : 'add'));
  const [pendingSign, setPendingSign] = useState<PendingSign>();
  const signSeq = useRef(0);
  const signingRef = useRef(false);
  const enableGen = useRef(0);
  const [askingReview, setAskingReview] = useState(false);
  const [turningReview, setTurningReview] = useState(false);
  const [reviewError, setReviewError] = useState<string>();
  const turningReviewRef = useRef(false);
  const reviewGen = useRef(0);
  const [busy, setBusy] = useState(false);
  // Why the flow was not started: a words key, and for a refusal with no words of its own here what the machine answered (t-11979).
  const [error, setError] = useState<{ key: string; refusal?: unknown }>();
  const assignmentGen = useRef(0);
  const [assigning, setAssigning] = useState(false);
  const locked = busy || assigning || !!pendingSign;
  const clearPending = () => { signSeq.current++; setPendingSign(undefined); };
  useEffect(() => {
    assignmentGen.current++;
    setAssigning(false);
    enableGen.current += 1;
    reviewGen.current += 1;
    signingRef.current = false;
    turningReviewRef.current = false;
    setBusy(false);
    setError(undefined);
    setAskingReview(false);
    setTurningReview(false);
    setReviewError(undefined);
    clearPending();
    return () => {
      assignmentGen.current++;
      enableGen.current += 1;
      reviewGen.current += 1;
      signingRef.current = false;
      turningReviewRef.current = false;
    };
  }, [flowKey]);
  const selects = useRef(new Map<string, HTMLSelectElement>());
  const [dialogEl, setDialogEl] = useState<HTMLDivElement | null>(null);
  const [moreBelow, setMoreBelow] = useState(false);
  const textId = useId();
  useEffect(() => {
    if (!dialogEl) return;
    const update = () => setMoreBelow(dialogEl.scrollHeight - dialogEl.clientHeight - dialogEl.scrollTop > 8);
    update();
    dialogEl.addEventListener('scroll', update, { passive: true });
    const observer = typeof ResizeObserver === 'undefined' ? undefined : new ResizeObserver(update);
    observer?.observe(dialogEl);
    // Wrapping can change the scroll height while the dialog stays at its maximum height.
    const stopFonts = onFontsLoaded(update);
    return () => { stopFonts(); dialogEl.removeEventListener('scroll', update); observer?.disconnect(); };
  }, [dialogEl, flow?.steps.length, editing, confirmReset]);
  const team = source.team?.(flowKey);
  const specialties = useAssignmentLabels(flowKey);
  const machines = source.machines(flowKey);
  const slots = partsFlow?.slots ?? [];
  const bindings: FlowBinding[] = slots.flatMap((slot) => {
    const b = chosen.has(slot) ? chosen.get(slot) : firstBinding(slot, current);
    return b && ('role' in b || namedAgent(team, b.agent)) ? [b] : [];
  });
  const parts = slots.map((slot) => ({ slot, binding: bindings.find((b) => b.slot === slot), ...partRuns(bindings.find((b) => b.slot === slot), team) }));
  const idle = parts.find((p) => !p.runs);
  const givenSlots = new Set(flow?.steps.flatMap((s) => (s.kind === 'give' ? [s.slot] : [])) ?? partsFlow?.steps.flatMap((s) => (s.kind === 'give' ? [s.slot] : [])));
  const checks = flow ? flow.steps.flatMap((s, i) => (s.kind === 'check' ? [i + 1] : [])) : [];
  const machineWarnings = computeMachineWarnings(flow, bindings, team, machines);
  // A flow that waits for the owner's review decision runs only on a board with Review (the writer refuses it otherwise).
  const asksReview = !!flow?.steps.some((s) => (s.kind === 'ask' && s.on === 'review') || (s.kind === 'wait' && s.on === 'review_decided'));
  const acceptedGive = flow && giveAfterAccept(flow);
  const givenMove = flow && moveAfterGive(flow);
  // A setting of the project, not something waiting on the person: said in the neutral tone (amber only means "needs you", ADR-0102).
  const reviewOff = reading.ok && asksReview && !!source.review && !source.review(flowKey);
  // ADR-0125 Amendment C: the owner turns the shared board's Review on from here, after the same confirm as the board's settings.
  const turnOn = reviewOff && !source.lastKnown?.(flowKey) ? source.reviewSwitch?.(flowKey) : undefined;
  const canEnable = !!source.enable;
  const canTurnReview = !!turnOn;
  useEffect(() => {
    enableGen.current += 1;
    signingRef.current = false;
    setBusy(false);
    clearPending();
    return () => { enableGen.current += 1; signingRef.current = false; };
  }, [flowKey, canEnable]);
  useEffect(() => {
    reviewGen.current += 1;
    turningReviewRef.current = false;
    setTurningReview(false);
    setAskingReview(false);
    setReviewError(undefined);
    return () => { reviewGen.current += 1; turningReviewRef.current = false; };
  }, [flowKey, canTurnReview]);
  const mountedRef = useRef(true);
  useEffect(() => {
    mountedRef.current = true;
    return () => { mountedRef.current = false; turningReviewRef.current = false; };
  }, []);
  const idleReason = idle ? t(idle.again ? 'flow-setup-part-again' : idle.binding ? 'flow-setup-part-idle' : 'flow-setup-part-none', { part: slotWord(idle.slot, idle.binding && 'role' in idle.binding ? [idle.binding] : []) }) : undefined;
  const pins = [...pinned.values()].filter(p => slots.includes(p.slot));
  const invalid = pins.find(p => !supportsSpecialists || !team?.version || !confirmedSpecialist(p, bindings, team, specialties?.names));
  // A pinned enable keeps v1's meaning (ADR-0185: it replaces every flow), so the choice is offered for the others only.
  // While the machine is away a draft beside others stays one: it does not turn into one that replaces them all.
  const lastKnown = source.lastKnown?.(flowKey);
  const manyChoice = (!!source.manyOffered?.(flowKey) || (!!lastKnown && !current)) && inForce.length > 0 && pins.length === 0;
  const replaced = manyChoice ? inForce.find((f) => f.sha === placement) : undefined;
  const beside = manyChoice ? inForce.filter((f) => f !== replaced) : [];
  const overlapped = manyChoice && flow ? flowOverlap(flow, beside.flatMap((f) => (f.flow ? [{ name: f.name, flow: f.flow }] : []))) : undefined;
  const tooMany = manyChoice && !replaced && inForce.length >= MAX_FLOWS;
  const overlapStep = overlapped && flow ? stepSentence(flow, flow.steps.findIndex((step) => step.id === overlapped.step), bindings).text : undefined;
  const placeReason = overlapped ? errorText('flow.overlap', { flow: visible(overlapped.flow), step: overlapStep ?? '' }) ?? t('flow-refused-overlap')
    : tooMany ? errorText('flow.too_many', { limit: MAX_FLOWS }) ?? t('flow-refused-too-many') : undefined;
  // Where the statement takes the place of every flow in force, the only one is named too when this dialog was not opened on it: another
  // flow added with a specialist part, or an ended one set up again.
  const replacing = manyChoice ? replaced : current && (current.state === 'enabled' || current.state === 'budget_spent') ? current : inForce.length === 1 ? inForce[0] : undefined;
  // Only a flow this dialog opened on (opened on none, "This replaces …" says the new one), and never while this window's own signing is on
  // its way (its own flow comes back as the current one before the enable answers).
  const inForceNow = !!current && (current.state === 'enabled' || current.state === 'budget_spent');
  // F518993 (agent-301's catch): the draft as it was sent; once the person changes anything after the send, the dialog never closes by
  // itself again, so newer words are never lost to the earlier statement coming back in force.
  const draftKey = JSON.stringify([text, [...chosen.entries()], limits, hours, skip, [...pinned.entries()], placement]);
  const lost = sentLost.current;
  // Derived here, latched in an effect (render stays pure): once edited, the undoing of a change does not re-arm the close.
  const edited = !!lost && (!!lost.edited || draftKey !== lost.draft);
  useEffect(() => { const held = sentLost.current; if (edited && held && !held.edited) held.edited = true; });
  const sentInForce = !!lost && [...(source.flows?.(flowKey) ?? []), ...(current ? [current] : [])]
    .some((f) => (f.state === 'enabled' || f.state === 'budget_spent') && f.sha === lost.sha && f.issuedAtMs === lost.issuedAtMs);
  const changedElsewhere = inForceNow && openedSha !== undefined && !busy && !sentInForce && current?.sha !== openedSha;
  const currentText = current?.specialists?.text ?? current?.text;
  const startAgain = changedElsewhere && current && currentText ? () => {
    clearPending();
    openedChoices.current = undefined;
    const s = new TextDecoder().decode(currentText);
    setOpenedText(s);
    setConfirmReset(undefined); setFrom('paste'); setText(s); setTemplate(templateOf(s, drafts)?.name); setEditing(false);
    setPinned(new Map(current.specialists?.pins.map((p) => [p.slot, p])));
    // Everything the other window signed: its parts, limits and skip choice too, so nothing it took back is signed again unseen.
    setChosen(new Map()); setLimits(current.limits); setSkip(current.includeSkipPermissions);
    setPlacement(current.sha); setOpenedSha(current.sha);
  } : undefined;
  // Today's statement where the board cannot take several: it ends every flow in force, so each is named.
  const replacesAll = !manyChoice && inForce.length > 1 ? inForce.map((f) => f.name) : undefined;
  // F518993: the enable whose answer the link lost turned out done: the flow in force is the one sent, so the dialog ends as on its answer.
  const sentNewer = sentInForce && edited;
  useEffect(() => { if (sentInForce && !edited && !busy) onClose(); }, [sentInForce, edited, busy]);
  // F518993: while the link is away the dialog stays with what was typed, and Start waits for it.
  // With no flow known, the words are the draft's: there is no last flow information to speak of.
  const awayReason = lastKnown && t(source.flow(flowKey) ? (lastKnown === 'offline' ? 'flow-machine-offline' : 'flow-machine-reconnecting')
    : lastKnown === 'offline' ? 'flow-draft-offline' : 'flow-draft-reconnecting');
  const cutOff = source.away ? t('link-offline') : awayReason;
  const reason = cutOff ? cutOff : invalid ? t('flow-specialist-stale', { part: visible(slotWord(invalid.slot)) }) : !reading.ok ? t('flow-setup-text-refused')
    : acceptedGive !== undefined ? t('flow-setup-give-accepted', { n: acceptedGive + 1 })
    : givenMove !== undefined ? t('flow-setup-move-given', { n: givenMove + 1 })
    : placeReason ? placeReason
    : reviewOff ? (idleReason ? `${t('flow-setup-review-off')} · ${idleReason}` : t('flow-setup-review-off'))
    : idleReason;
  const inForceShas = inForce.map((f) => f.sha).sort().join(' ');
  const changedSinceConfirm = !!pendingSign && (pendingSign.flowShaAtConfirm !== current?.sha
    || (pendingSign.endsAtConfirm !== undefined && pendingSign.endsAtConfirm !== inForceShas));
  const openSignConfirm = () => {
    if (!flow || reason || !source.enable || busy) return;
    // Freeze the exact UTF-8 bytes and parse them fresh so the summary and the signed payload cannot diverge.
    const bytes = enc.encode(text);
    const parsed = readFlow(bytes);
    if (!parsed.ok) return;
    const seq = ++signSeq.current;
    const snapFlow = parsed.flow;
    const snapBindings = bindings.map((b) => ('role' in b ? { ...b } : { slot: b.slot, agent: { ...b.agent } }));
    const snapTakes = snapFlow.steps.flatMap((s, i) => (s.kind === 'take'
      ? [{ n: i + 1, column: s.column, ...(s.label ? { label: s.label } : {}), ...(source.matchingTasks ? { matched: source.matchingTasks(flowKey, s.column, s.label) } : {}) }]
      : []));
    const snapChecks = snapFlow.steps.flatMap((s, i) => (s.kind === 'check'
      ? [{ n: i + 1, command: commandLine(s.argv), dir: s.dir, timeoutS: s.timeoutS, envPairs: s.env.map(([k, v]) => `${k}=${v}`), ...(s.metric ? { metric: { ...s.metric } } : {}) }]
      : []));
    const snapMessages = snapFlow.steps.flatMap((s, i) => (s.kind === 'message'
      ? [{ n: i + 1, to: 'leader' in s.to ? t('flow-to-leader') : 'person' in s.to ? t('flow-to-you') : slotWord(s.to.slot, snapBindings), text: s.text }]
      : []));
    const snapEdgeNotes: PendingSign['edgeNotes'] = [];
    snapFlow.steps.forEach((s, i) => {
      for (const k of edgeKeysOf(s)) {
        for (const path of [k, `${k}.exhausted`] as EdgePath[]) {
          const e = edgeAt(s, path);
          if (e?.note) snapEdgeNotes.push({ from: i + 1, to: e.to + 1, note: e.note, tail: !!e.tail });
        }
      }
    });
    const snapMachines = machines.map((m) => ({ ...m }));
    const snapWarnings = computeMachineWarnings(snapFlow, snapBindings, team, snapMachines);
    const issuedAtMs = source.now ?? hubNow();
    const snapParts = snapFlow.slots.map((slot) => {
      const b = snapBindings.find((x) => x.slot === slot);
      const pin = pinned.get(slot);
      const specialist = pin && confirmedSpecialist(pin, snapBindings, team, specialties?.names);
      return { slot, label: slotWord(slot), specialist, role: b && 'role' in b ? t(`team-role-${b.role}`) : undefined, holders: partHolders(b, team) };
    });
    const snapLimits = { ...limits };
    const snapHours = hours;
    const snapSkip = skip;
    const snapReplacing = replacing
      ? { name: replacing.name, state: replacing.state, ...(!replacing.known && replacing.expiresAtMs > issuedAtMs ? { expiresAtMs: replacing.expiresAtMs } : {}) }
      : undefined;
    setError(undefined);
    const snap: PendingSign = {
      ...(team?.version && pins.length ? { specialists: { teamVersion: team.version, pins } } : {}),
      teamVersion: team?.version,
      flowShaAtConfirm: current?.sha,
      ...(manyChoice ? {} : { endsAtConfirm: inForceShas }),
      bytes, flow: snapFlow, bindings: snapBindings, takes: snapTakes, parts: snapParts, checks: snapChecks, messages: snapMessages, edgeNotes: snapEdgeNotes,
      machines: snapMachines, machineWarnings: snapWarnings, limits: snapLimits, hours: snapHours,
      draft: draftKey,
      issuedAtMs, expiresAtMs: issuedAtMs + snapHours * HOUR_MS, includeSkipPermissions: snapSkip,
      replacing: snapReplacing,
      ...(changedElsewhere ? { changedElsewhere: true as const } : {}),
      ...(manyChoice ? { multipleAfter: beside.length > 0, replaces: replaced?.sha ?? '', ...(replaced ? {} : { beside: beside.map((f) => f.name) }) } : {}),
      ...(replacesAll ? { replacesAll } : {}),
    };
    setPendingSign(snap);
    sha256Hex(bytes).then((sha) => {
      if (signSeq.current !== seq) return;
      setPendingSign((cur) => (cur === snap ? { ...cur, sha8: sha.slice(0, 8), sha } : cur));
    }, () => { if (signSeq.current === seq) { clearPending(); setError({ key: 'flow-sign-preview-failed' }); } });
  };
  const signAndStart = () => {
    if (!pendingSign || !pendingSign.sha8 || !source.enable || source.away || source.lastKnown?.(flowKey) || busy || signingRef.current) return;
    if (changedSinceConfirm) {
      clearPending(); setError({ key: 'flow-machine-changed' }); return;
    }
    const snap = pendingSign;
    const nowMs = source.now ?? hubNow();
    const latest = source.team?.(flowKey);
    const changed = snap.teamVersion !== latest?.version || (snap.specialists && (!supportsSpecialists
      || snap.specialists.pins.some(p => !confirmedSpecialist(p, snap.bindings, latest, specialties?.names))));
    if (changed || nowMs - snap.issuedAtMs > CONFIRM_MAX_AGE_MS) {
      clearPending();
      setError({ key: changed ? 'flow-refused-team-changed' : 'flow-sign-stale' });
      return;
    }
    signingRef.current = true;
    sentLost.current = undefined;
    const mine = ++enableGen.current;
    setBusy(true); setError(undefined);
    source.enable(flowKey, {
      ...(snap.specialists ? { specialists: snap.specialists } : {}),
      text: snap.bytes, name: snap.flow.name, bindings: snap.bindings, limits: snap.limits, hours: snap.hours,
      issuedAtMs: snap.issuedAtMs, includeSkipPermissions: snap.includeSkipPermissions,
      ...(snap.replaces !== undefined ? { replaces: snap.replaces } : {}),
    }).then(
      () => { if (mountedRef.current && enableGen.current === mine) onClose(); },
      (e: unknown) => {
        if (!mountedRef.current || enableGen.current !== mine) return;
        sentLost.current = e === 'flow-setup-answer-lost' && snap.sha ? { sha: snap.sha, issuedAtMs: snap.issuedAtMs, draft: snap.draft } : undefined;
        signingRef.current = false; setBusy(false); clearPending(); setError(typeof e === 'string' ? { key: e } : { key: 'flow-setup-failed', refusal: e });
      },
    );
  };
  const choose = (slot: string, value: string, asSpecialist = false) => {
    clearPending();
    const updated = new Map(pinned);
    if (asSpecialist) {
      const match = specialties?.names.get(value);
      if (!match) return;
      const { id, revision, run } = match;
      updated.set(slot, { slot, id, revision, run });
    } else updated.delete(slot);
    setPinned(updated);
    const next = new Map(chosen);
    if (value === '') next.set(slot, null);
    else if (value.startsWith('role:')) next.set(slot, { slot, role: value.slice(5) as TeamRoleName });
    else {
      const a = team?.agents.find((x) => agentChoice(x) === value);
      if (a) next.set(slot, { slot, agent: { node: a.node, agent: a.agent, name: a.name, ...(a.firstRun ? { firstRun: a.firstRun } : {}) } });
    }
    setChosen(next);
  };
  // Looking through built-in templates leaves nothing the person cannot reopen.
  const choices = JSON.stringify({
    chosen: [...chosen].filter(([slot, binding]) => bindingValue(binding ?? undefined) !== bindingValue(firstBinding(slot, current))).sort(([a], [b]) => a.localeCompare(b)),
    pins: [...pinned.values()].sort((a, b) => a.slot.localeCompare(b.slot)),
    limits, hours, skip, placement,
  });
  const openedChoices = useRef<string | undefined>(undefined);
  openedChoices.current ??= choices;
  const unsaved = (text !== openedText && !(templateOf(openedText, drafts) && templateOf(text, drafts))) || choices !== openedChoices.current;
  // t-17060: where Set up is left for, when a machine does not trust this device: the same question about unsaved changes first.
  const leaveTo = useRef<string | undefined>(undefined);
  const { requestClose: askClose, question } = useDiscardChanges(unsaved, () => {
    onClose();
    if (leaveTo.current) location.hash = leaveTo.current;
  }, () => cancelButton.current);
  const leave = (to?: string) => { leaveTo.current = to; askClose(); };
  const requestClose = () => leave();
  return <Dialog.Root open onOpenChange={(open) => { if (!open && !busy) requestClose(); }}>
    <Dialog.Portal>
      {/* The start window's levels (StartAgent): a role's start opened from a part, later in the page, comes over it. */}
      <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
      <Dialog.Content ref={setDialogEl} aria-describedby={undefined} data-flow-setup="" aria-busy={busy || undefined}
        onCloseAutoFocus={(event) => restoreDialogFocus(event, returnFocus, fallbackFocus)}
        onEscapeKeyDown={(e) => { if (busy) e.preventDefault(); }} onPointerDownOutside={(e) => { if (busy) e.preventDefault(); }}
        className="kit-dialog flow-setup z-50 w-[min(66rem,calc(100vw-1rem))] max-h-[calc(100dvh-2rem)] overflow-y-auto">
        <div className="col-span-2 grid min-w-0 gap-4">
          <div className="flex items-start gap-3">
            <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="flow" /></span>
            <div className="grid min-w-0 flex-1">
              <Dialog.Title className="kit-dialog__title">{t('flow-setup-title')}</Dialog.Title>
              <span className="text-caption text-muted">{t('flow-setup-signed')}</span>
            </div>
          </div>
          {manyChoice && <fieldset className="flow-place m-0 grid gap-1 border-0 p-0" data-flow-place="">
            <legend className="mb-1 text-xs font-medium text-muted">{t('flow-setup-place')}</legend>
            <label className="flow-place__option"><input type="radio" name="flow-place" value="add" checked={!replaced} onChange={() => { clearPending(); setPlacement('add'); }} />
              <span>{t('flow-setup-place-add', { count: inForce.length })}</span></label>
            {inForce.map((f) => <label key={f.sha} className="flow-place__option"><input type="radio" name="flow-place" value={f.sha} checked={replaced?.sha === f.sha}
              onChange={() => { clearPending(); setPlacement(f.sha); }} /><span>{t('flow-setup-place-replace', { name: visible(f.name) })}</span></label>)}
          </fieldset>}
          {changedElsewhere && <div role="status" className="flow-replace flex flex-wrap items-center gap-2" data-flow-changed-elsewhere="">
            <Icon name="warn" className="size-4 flex-none text-needs-you" /><span className="flex-1">{t('flow-setup-changed-elsewhere')}</span>
            {startAgain && <Button size="sm" variant="secondary" disabled={locked} data-flow-start-again="" onClick={startAgain}>{t('flow-setup-start-again-current')}</Button>}
          </div>}
          {replacing && <p className="flow-replace m-0" data-flow-replace=""><Icon name="warn" className="size-4 flex-none text-needs-you" />{t('flow-setup-replaces', { name: replacing.name })}</p>}
          {replacesAll && <p className="flow-replace m-0" data-flow-replace="all"><Icon name="warn" className="size-4 flex-none text-needs-you" />{t('flow-setup-replaces-all', { names: replacesAll.map(visible).join(', ') })}</p>}
          <div className="flow-setup__cols">
            <div className="grid min-w-0 content-start gap-2">
              <span className="text-xs font-medium text-muted">{t('flow-setup-from')}</span>
              <SegmentedControl label={t('flow-setup-from')} value={from} disabled={locked} onChange={(next) => {
                clearPending();
                if (next === 'paste') {
                  setConfirmReset(undefined);
                  setFrom('paste');
                  setEditing(true);
                  return;
                }
                chooseTemplate(drafts.find((x) => x.name === template) ?? drafts[0]!);
              }} items={[{ value: 'template' as const, label: t('flow-setup-from-template') }, { value: 'paste' as const, label: t('flow-setup-from-paste') }]} />
              {from === 'template' && <FlowTemplates templates={drafts} chosen={template} disabled={locked} onChoose={chooseTemplate} />}
              {confirmReset && (
                <div role="alert" className="flow-replace flex flex-wrap items-center gap-2" data-flow-reset-confirm="">
                  <Icon name="warn" className="size-4 flex-none text-danger" />
                  <span className="flex-1 text-sm">{t('flow-setup-reset-confirm')}</span>
                  <Button size="sm" variant="danger-ghost" disabled={locked} data-flow-reset-go="" onClick={() => {
                    applyTemplate(confirmReset);
                  }}>{t('flow-setup-reset-go')}</Button>
                  <Button size="sm" variant="ghost" disabled={locked} data-flow-reset-keep="" onClick={() => setConfirmReset(undefined)}>
                    {t('flow-setup-reset-keep')}
                  </Button>
                </div>
              )}
              <div className="mt-2 flex min-w-0 items-center gap-2">
                <label htmlFor={editing || !flow ? textId : undefined} className="flex-none text-xs font-medium text-muted">{t(editing || !flow ? 'flow-setup-text' : 'flow-steps-title')}</label>
                {!editing && flow && <code className="flow-step__code truncate" data-flow-setup-name="">{visible(flow.name)}</code>}
                <Button size="sm" variant="ghost" className="ms-auto" disabled={locked || ((editing || !flow) && !reading.ok)} data-flow-edit-text="" onClick={() => {
                  if ((editing || !flow) && !reading.ok) return;
                  clearPending();
                  setEditing((e) => !e);
                }}>
                  <Icon name={editing || !flow ? 'step' : 'pencil'} className="size-3.5" />{t(editing || !flow ? 'flow-setup-show-steps' : 'flow-setup-edit-text')}
                </Button>
              </div>
              {editing || !flow
                ? <textarea id={textId} dir="ltr" spellCheck={false} rows={18} value={text} disabled={locked} data-flow-text=""
                  className="flow-setup__text" onChange={(e) => { clearPending(); setConfirmReset(undefined); setText(e.target.value); }} />
                : textOnly ? <div className="kit-card"><p className="flow-replace m-0 mb-2" data-flow-edit-text-required="">{t('flow-edit-text-required')}</p><FlowSteps flow={flow} bindings={bindings} /></div>
                : <div className="kit-card"><FlowEditor flow={flow} text={text} bindings={bindings}
                  takeMatches={source.matchingTasks ? (col, label) => source.matchingTasks!(flowKey, col, label) : undefined}
                  disabled={locked} onChange={(next) => { clearPending(); setConfirmReset(undefined); setText(next); }} /></div>}
              {!reading.ok && <p role="alert" className="flow-replace m-0" data-flow-refused={reading.error.code}><Icon name="warn" className="size-4 flex-none text-danger" />{refusalLine(reading.error)}</p>}
            </div>
            <div className="grid min-w-0 content-start gap-4">
              {partsFlow && <fieldset className="m-0 grid gap-2 border-0 p-0">
                <legend className="mb-1 p-0 text-xs font-medium text-muted">{t('flow-parts-title')}</legend>
                {parts.map((p) => {
                  const word = slotWord(p.slot, p.binding && 'role' in p.binding ? [p.binding] : []);
                  const other = <Button size="sm" disabled={locked} data-flow-part-other="" onClick={() => selects.current.get(p.slot)?.focus()}>{t('flow-part-other')}</Button>;
                  const pin = pinned.get(p.slot);
                  const specialty = pin && confirmedSpecialist(pin, bindings, team, specialties?.names);
                  const selected = p.binding && 'agent' in p.binding ? p.binding.agent : undefined;
                  return <div key={p.slot} className="flow-part" data-flow-part={p.slot}>
                    <span className="text-sm">{slotWord(p.slot)}</span>
                    <select className="min-h-9 min-w-0 px-2 text-sm pointer-coarse:min-h-11" value={bindingValue(p.binding)} disabled={locked || !flow}
                      aria-label={t('flow-part-choose', { part: slotWord(p.slot) })} ref={(el) => { if (el) selects.current.set(p.slot, el); }}
                      onChange={(e) => choose(p.slot, e.target.value)}>
                      <option value="">{t('flow-part-unbound')}</option>
                      <optgroup label={t('flow-part-roles')}>{TEAM_ROLES.map((r) => <option key={r} value={`role:${r}`}>{t(`team-role-${r}`)}</option>)}</optgroup>
                      {!!team?.agents.length && <optgroup label={t('flow-part-agents')}>{team.agents.map((a) => <option key={agentChoice(a)} value={agentChoice(a)}>{visible(supportsSpecialists ? a.name : specialties?.label(a) ?? a.name)}</option>)}</optgroup>}
                    </select>
                    <span className="flow-part__who" data-flow-part-running={p.runningCount}>
                      {specialties && team && <specialties.Picker names={specialties.names} agents={team.agents} slot={p.slot}
                        selected={!supportsSpecialists || specialty ? selected : undefined} disabled={locked || !flow || (!!pin && !supportsSpecialists)}
                        choose={value => choose(p.slot, value, supportsSpecialists)} />}
                      {specialty && <span className="w-full break-words">{t('flow-specialist-use', { role: visible(specialty.name) })}</span>}
                      {pin && selected && <Button data-flow-specialist-clear="" size="sm" disabled={locked} onClick={() => choose(p.slot, agentChoice(selected))}>{t('flow-specialist-agent-only')}</Button>}
                      {p.who && <span className="truncate" title={p.whoTitle}>{p.who}</span>}
                      {!skip && p.runs && givenSlots.has(p.slot) && partActsFreely(p.binding, team) && <span className="text-caption text-danger" data-flow-part-refused={p.slot}>{t('flow-part-refused-skip')}</span>}
                      {!p.runs && <span className="flow-part__idle">
                        <span className="font-medium text-needs-you">{t(p.again ? 'flow-part-again' : p.binding ? (p.who ? 'flow-part-not-running' : 'flow-part-nobody') : 'flow-part-choose-one', { part: word })}</span>
                        {!lastKnown && p.again && p.binding && <PartRunAgain flowKey={flowKey} binding={p.binding} />}
                        {!lastKnown && p.role && <PartRoleStart flowKey={flowKey} role={p.role} demo={source.startRole ? () => source.startRole?.(flowKey, p.role as TeamRoleName) : undefined} />}
                        {!lastKnown && p.role && !source.startRole && source.owner(flowKey) ?
                          <RunningRole key={JSON.stringify([flowKey, p.role])} flowKey={flowKey} role={p.role} disabled={locked || !flow} warnSkip={!skip && givenSlots.has(p.slot)} fallback={other}
                            assign={async (agent, give) => {
                              const gen = ++assignmentGen.current;
                              setAssigning(true);
                              try {
                                try { await give(); } catch (e) {
                                  if (gen !== assignmentGen.current) return;
                                  if (!teamMaybe(teamRefused(e))) throw e;
                                  setError({ key: 'team-answer-lost' });
                                }
                                // A lost reply never widens the choice to the whole role. Until the team shows
                                // this exact identity, namedAgent leaves this slot empty and Start stays off.
                                if (gen !== assignmentGen.current) return;
                                clearPending();
                                setChosen(prev => new Map(prev).set(p.slot, { slot: p.slot, agent }));
                                setPinned(prev => { const next = new Map(prev); next.delete(p.slot); return next; });
                              } finally { if (gen === assignmentGen.current) setAssigning(false); }
                            }} /> : other}
                      </span>}
                    </span>
                  </div>;
                })}
              </fieldset>}
              <div className="grid gap-1">
                <span className="text-xs font-medium text-muted">{t('flow-machines-title')}</span>
                <FlowSetupMachines machines={machines} owner={source.owner(flowKey)} warnings={machineWarnings} onDevice={() => leave('#/device')} />
                <span className="text-caption text-muted">{t('flow-machines-own')}{checks.length > 0 && <> {t('flow-setup-checks-where', { steps: checks.join(', '), count: checks.length })}</>}</span>
              </div>
              <div className="grid gap-1">
                <span className="text-xs font-medium text-muted">{t('flow-setup-limits')}</span>
                <div className="flow-limits">
                  <Limit label={t('flow-setup-limit-tasks')} value={limits.tasks} values={TASKS} disabled={locked} onChange={(tasks) => { clearPending(); setLimits({ ...limits, tasks }); }} data="tasks" />
                  <Limit label={t('flow-setup-limit-steps')} value={limits.stepsPerTask} values={STEPS} disabled={locked} onChange={(stepsPerTask) => { clearPending(); setLimits({ ...limits, stepsPerTask }); }} data="steps" />
                  <Limit label={t('flow-setup-limit-checks')} value={limits.checksPerHour} values={CHECKS} disabled={locked} onChange={(checksPerHour) => { clearPending(); setLimits({ ...limits, checksPerHour }); }} data="checks" />
                  <Limit label={t('flow-setup-limit-for')} value={hours} values={FLOW_HOURS} disabled={locked} onChange={(h) => { clearPending(); setHours(h); }} data="hours" word={(h) => t('team-permission-hours-value', { hours: h })} />
                </div>
              </div>
              <label className="flex min-h-9 items-start gap-2 text-sm pointer-coarse:min-h-11">
                <input type="checkbox" className="mt-1" checked={skip} disabled={locked} data-flow-skip="" onChange={() => { clearPending(); setSkip((s) => !s); }} />
                <span className="grid gap-0.5">{t('team-permission-skip')}<span className="text-xs text-muted">{t(skip ? 'flow-setup-skip-on' : 'flow-setup-skip-off')}</span></span>
              </label>
            </div>
          </div>
          {sentNewer ? <p className="m-0 text-sm text-needs-you" role="status" data-flow-sent-in-force="">{t('flow-setup-sent-in-force-newer')}</p>
            : error && <SetupRefused error={error} />}
          <div className="flow-setup__foot">
            {/* On a very narrow screen the rest of the foot scrolls away; this stays in sight (flows.css). */}
            {(moreBelow || cutOff) && <div className="flow-setup__held">
              {moreBelow && <button type="button" className="flow-setup__scroll-cue" data-flow-scroll-cue=""
                onClick={() => dialogEl?.scrollBy?.({ top: 240, behavior: 'smooth' })}>
                <Icon name="chevronDown" className="size-3.5" />{t('flow-setup-more-steps')}
              </button>}
              {cutOff && <span role="status" className="flow-setup__reason text-needs-you" data-flow-setup-reason="">{cutOff}</span>}
            </div>}
            <span className="flow-setup__note"><Icon name="lock" className="size-3.5 flex-none" />{t('flow-setup-only-these')}</span>
            {reason && !cutOff && <span className={`flow-setup__reason ${reviewOff ? 'text-muted' : 'text-needs-you'}`} data-flow-setup-reason="">{reason}</span>}
            {reviewError && <span role="alert" className="text-caption text-danger">{reviewError}</span>}
            <ReviewConfirm enabled open={askingReview} returnFocus={() => reviewButton.current} fallbackFocus={() => cancelButton.current} onCancel={() => setAskingReview(false)} onConfirm={() => {
              if (!turnOn || turningReviewRef.current) return;
              turningReviewRef.current = true;
              const gen = ++reviewGen.current;
              setTurningReview(true);
              setAskingReview(false);
              setReviewError(undefined);
              void turnOn(true).catch((e: unknown) => {
                if (mountedRef.current && reviewGen.current === gen) setReviewError(reviewRefusal(e));
              }).finally(() => {
                if (reviewGen.current === gen) {
                  turningReviewRef.current = false;
                  if (mountedRef.current) setTurningReview(false);
                }
              });
            }} />
            <span className="flow-setup__actions">
              {turnOn && <Button ref={reviewButton} disabled={locked || turningReview} data-flow-review-on="" onClick={() => setAskingReview(true)}>{t('board-review-turn-on')}</Button>}
              <Button ref={cancelButton} disabled={busy} onClick={requestClose}>{t('team-cancel')}</Button>
              <Button ref={startButton} variant="primary" disabled={locked || !!reason || !source.enable} data-flow-start="" onClick={openSignConfirm}>{t('flow-setup-start')}</Button>
            </span>
          </div>
          {question}
          {pendingSign && (
            <FlowSignConfirm
              pending={pendingSign}
              project={visible(source.project?.(flowKey) ?? flowKeyParts(flowKey).projectId)}
              device={source.device ? visible(source.device) : undefined}
              busy={busy}
              disabledReason={cutOff ? cutOff
                : !busy && !sentInForce && changedSinceConfirm ? t('flow-machine-changed') : undefined}
              returnFocus={() => startButton.current}
              fallbackFocus={() => cancelButton.current}
              onCancel={() => { if (!busy) clearPending(); }}
              onConfirm={signAndStart}
            />
          )}
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

/** Separate signing confirmation step derived from the exact frozen bytes passed to FlowEnable (t-6976). */
function FlowSignConfirm({ pending, project, device, busy, disabledReason, onCancel, onConfirm, returnFocus, fallbackFocus }: {
  pending: PendingSign;
  project: string;
  device?: string;
  busy: boolean;
  disabledReason?: string;
  onCancel: () => void;
  onConfirm: () => void;
} & DialogReturnFocus) {
  const { flow, sha8, takes, parts, checks, messages, edgeNotes, machines, machineWarnings, limits, issuedAtMs, expiresAtMs, includeSkipPermissions, replacing, beside, replacesAll, changedElsewhere } = pending;
  const endTime = resetShortText(expiresAtMs, issuedAtMs);
  const stateKey = replacing ? `flow-state-${replacing.state.replace('_', '-')}` : undefined;
  const replacingLeft = replacing?.expiresAtMs && replacing.expiresAtMs > issuedAtMs ? (() => {
    const mins = Math.max(1, Math.round((replacing.expiresAtMs - issuedAtMs) / 60_000));
    const until = resetShortText(replacing.expiresAtMs, issuedAtMs);
    if (mins < 60) return t('flow-sign-left-min', { minutes: mins, time: until });
    const h = Math.floor(mins / 60), m = mins % 60;
    return m === 0 ? t('flow-sign-left-hours', { hours: h, time: until }) : t('flow-sign-left-hm', { hours: h, minutes: m, time: until });
  })() : undefined;
  return (
    <Dialog.Root open onOpenChange={(o) => { if (!o && !busy) onCancel(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="kit-overlay" />
        <Dialog.Content className="kit-dialog w-[min(42rem,calc(100vw-1.5rem))] max-h-[calc(100dvh-2rem)]" data-flow-sign-confirm="" aria-busy={busy || undefined}
          onCloseAutoFocus={(event) => restoreDialogFocus(event, returnFocus, fallbackFocus)}
          onEscapeKeyDown={(e) => { if (busy) e.preventDefault(); }} onPointerDownOutside={(e) => { if (busy) e.preventDefault(); }}>
          <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="lock" /></span>
          <Dialog.Title className="kit-dialog__title">{t('flow-sign-title', { name: visible(flow.name) })}</Dialog.Title>
          <Dialog.Description className="kit-dialog__body" data-flow-sign-identity="">
            {device
              ? t('flow-sign-identity-device', { device, project, name: visible(flow.name), sha: sha8 ?? '…' })
              : t('flow-sign-identity', { project, name: visible(flow.name), sha: sha8 ?? '…' })}
          </Dialog.Description>
          <div className="col-span-2 mt-2 grid gap-3">
            {disabledReason && <p role="status" className="m-0 text-sm text-muted" data-flow-sign-held="">{disabledReason}</p>}
            {changedElsewhere && <p className="flow-replace m-0" data-flow-sign-changed-elsewhere="">
              <Icon name="warn" className="size-4 flex-none text-danger" />{t('flow-sign-changed-elsewhere')}</p>}
            {replacing && stateKey && (
              <p className="flow-replace m-0" data-flow-sign-replaces="">
                <Icon name="warn" className="size-4 flex-none text-danger" />
                {replacingLeft
                  ? t('flow-sign-replaces-left', { name: visible(replacing.name), state: t(stateKey), left: replacingLeft })
                  : t('flow-sign-replaces', { name: visible(replacing.name), state: t(stateKey) })}{' '}
                {t('flow-setup-replaces-keep')}
              </p>
            )}
            {beside && beside.length > 0 && <p className="flow-replace m-0" data-flow-sign-beside="">
              <Icon name="flow" className="size-4 flex-none text-muted" />{t('flow-sign-beside', { names: beside.map(visible).join(', ') })}</p>}
            {replacesAll && <p className="flow-replace m-0" data-flow-sign-replaces="all">
              <Icon name="warn" className="size-4 flex-none text-danger" />{t('flow-sign-replaces-all', { names: replacesAll.map(visible).join(', ') })}{' '}{t('flow-setup-replaces-keep')}</p>}
            <dl className="flow-kv">
              {takes.length > 0 && <>
                <dt>{t('flow-sign-take')}</dt>
                <dd className="grid gap-1" data-flow-sign-takes="">
                  {takes.map((tk) => {
                    const col = t(`board-col-${tk.column}`);
                    const base = tk.label
                      ? t('flow-sign-take-label', { n: tk.n, column: col, label: visible(tk.label) })
                      : t('flow-sign-take-any', { n: tk.n, column: col });
                    return (
                      <span key={tk.n} data-flow-sign-take={tk.n}>
                        {base}
                        {!tk.label && <> · <b className="text-danger" data-flow-sign-take-any="">{t('flow-take-any-warning', { column: col })}</b></>}
                        {tk.matched !== undefined && <> · <span className="text-caption text-muted">{t('flow-take-matches', { count: tk.matched })}</span></>}
                      </span>
                    );
                  })}
                </dd>
              </>}
              <dt>{t('flow-sign-checks')}</dt>
              <dd className="grid gap-1" data-flow-sign-checks="">
                {checks.length === 0 ? <span>{t('flow-sign-checks-none')}</span> : <>
                  {checks.map((c) => {
                    const passRule = c.metric
                      ? c.metric.atLeast !== undefined
                        ? t('flow-step-check-at-least', { after: visible(c.metric.after), bound: c.metric.atLeast })
                        : t('flow-step-check-at-most', { after: visible(c.metric.after), bound: c.metric.atMost ?? 0 })
                      : t('flow-sign-check-exit0');
                    const envText = c.envPairs.length > 0
                      ? t('flow-sign-check-env', { names: c.envPairs.map(visible).join(', ') })
                      : t('flow-sign-check-env-clean');
                    return (
                      <span key={c.n} data-flow-sign-check={c.n}>
                        {t('flow-sign-check-step', { n: c.n })}{' '}
                        <code className="flow-step__code">{visible(c.command)}</code>{' '}
                        <span className="text-caption text-muted">
                          · {t('flow-sign-check-meta', { dir: visible(c.dir), seconds: c.timeoutS })} · {envText} · {passRule}
                        </span>
                      </span>
                    );
                  })}
                  <span className="text-caption text-muted" data-flow-sign-check-context="">{t('flow-sign-check-context')}</span>
                </>}
              </dd>
              <dt>{t('flow-machines-title')}</dt>
              <dd className="grid gap-1" data-flow-sign-machines="">
                {machines.length === 0
                  ? <span>{t('flow-sign-machines-none')}</span>
                  : machines.map((m) => (
                    <span key={m.id} data-flow-sign-machine={m.choice}>
                      {t('flow-sign-machine', { machine: visible(m.name), choice: machineFlowPermissionLabel(m) })}
                    </span>
                  ))}
              </dd>
              <dt>{t('flow-parts-title')}</dt>
              <dd className="grid gap-1">
                {parts.map((p) => {
                  const holdersText = p.holders.map((h) => t(h.running ? 'flow-sign-holder-running' : 'flow-sign-holder-stopped', { who: h.who })).join(', ');
                  return (
                    <span key={p.slot} data-flow-sign-part={p.slot}>
                      <b>{p.label}:</b>{' '}
                      {p.role && p.role !== p.label ? t('flow-sign-part-role', { role: p.role, agents: holdersText }) : holdersText}
                      {p.specialist && <span className="my-1 grid min-w-0 gap-1 break-words rounded-m border border-line bg-surface-1 p-2">
                        <bdi className="font-medium">{visible(p.specialist.name)}</bdi>
                        <span className="text-caption text-muted">{t('flow-specialist-review')}</span>
                        <span dir="auto" className="whitespace-pre-wrap">{visible(p.specialist.instructions)}</span>
                      </span>}
                    </span>
                  );
                })}
                <span className="text-caption text-muted" data-flow-sign-skip={includeSkipPermissions ? 'on' : 'off'}>
                  {t(includeSkipPermissions ? 'flow-sign-skip-on' : 'flow-sign-skip-off')}
                </span>
              </dd>
              <dt>{t('flow-sign-says')}</dt>
              <dd className="grid gap-1" data-flow-sign-says="">
                {messages.length === 0 && edgeNotes.length === 0 ? <span>{t('flow-sign-says-none')}</span> : <>
                  {messages.map((m) => (
                    <span key={`m-${m.n}`} data-flow-sign-message={m.n}>
                      {t('flow-sign-message', { n: m.n, to: m.to, text: visible(m.text) })}
                    </span>
                  ))}
                  {edgeNotes.map((b, idx) => (
                    <span key={`e-${b.from}-${b.to}-${idx}`} data-flow-sign-note={`${b.from}:${b.to}`}>
                      {t(b.tail ? 'flow-sign-back-note-tail' : 'flow-sign-back-note', { from: b.from, to: b.to, note: visible(b.note) })}
                    </span>
                  ))}
                </>}
              </dd>
              <dt>{t('flow-sign-actions')}</dt>
              <dd data-flow-sign-actions="">
                {t('flow-sign-actions-line', { tasks: limits.tasks })}
              </dd>
              <dt>{t('flow-setup-limits')}</dt>
              <dd data-flow-sign-limits="">
                {t('flow-sign-limits-line', { tasks: limits.tasks, steps: limits.stepsPerTask, checks: limits.checksPerHour })} · {t('flow-sign-until', { time: endTime })}
              </dd>
              <dt>{t('flow-sign-stop-label')}</dt>
              <dd className="text-caption text-muted" data-flow-sign-stop="">{t(pending.multipleAfter ? 'flow-sign-stop-many' : 'flow-sign-stop-line')}</dd>
            </dl>
            {machineWarnings.map(({ kind, slot, text }) =>
              <p key={slot ?? kind} role="alert" className="flow-replace m-0" data-flow-sign-warn={kind}>
                <Icon name="warn" className="size-4 flex-none text-danger" />{text}
              </p>)}
          </div>
          <div className="kit-dialog__actions">
            <Button disabled={busy} data-flow-sign-cancel="" onClick={onCancel}>{t('team-cancel')}</Button>
            <Button variant="primary" disabled={busy || !!disabledReason || !sha8} data-flow-sign-go="" onClick={onConfirm}>{t('flow-sign-go')}</Button>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function Limit({ label, value, values, disabled, onChange, data, word }: {
  label: string; value: number; values: readonly number[]; disabled: boolean; onChange: (v: number) => void; data: string; word?: (v: number) => string;
}) {
  const id = useId();
  const all = values.includes(value) ? values : [...values, value].sort((a, b) => a - b);
  return <label className="flow-limit" htmlFor={id}>
    <span className="text-caption text-muted">{label}</span>
    <select id={id} className="min-h-9 min-w-0 px-2 text-sm pointer-coarse:min-h-11" value={value} disabled={disabled} data-flow-limit={data}
      onChange={(e) => onChange(Number(e.target.value))}>{all.map((v) => <option key={v} value={v}>{word ? word(v) : v}</option>)}</select>
  </label>;
}

/** A refused start: the window's own short sentence, or for a code it has no words for, the shared error words (t-11979) in a danger
 *  callout under a short title, so a long sentence reads as body text. */
function SetupRefused({ error }: { error: { key: string; refusal?: unknown } }) {
  const shared = sharedRefusal(error.key, 'flow-setup-failed', error.refusal);
  if (shared) return <Callout tone="danger" icon="warn" title={t('flow-setup-failed-title')} alert>{shared}</Callout>;
  return <p role="alert" className="m-0 text-sm text-danger">{t(error.key)}</p>;
}
