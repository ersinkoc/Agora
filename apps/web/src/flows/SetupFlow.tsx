// t-6005 (ADR-0169 decisions 5 to 7, docs/ux/flows.md "Set up a flow"): the owner sets a flow up for a project. The steps are drawn from
// the exact text that is signed (flowRead.ts, checked against the node's own reading); each part is given to a role or one agent, with a
// way on when nobody runs it; each machine's own choice is shown, never changed here; the limits and the time are the owner's. Start flow
// stays off, with its reason beside it, while the text is refused or a part has no running agent (agent-224's review).
import * as Dialog from '@radix-ui/react-dialog';
import { useId, useMemo, useRef, useState } from 'react';
import { ReviewConfirm, reviewRefusal } from '../components/BoardReviewSwitch';
import { Icon } from '../components/Icon';
import { Button, SegmentedControl } from '../components/kit';
import { t } from '../i18n';
import { TEAM_ROLES, type TeamRoleName } from '../net/team';
import { visible } from '../net/hidden';
import { slotWord, type Flow, type FlowBinding } from './flow';
import { readFlow, type FlowError } from './flowRead';
import { FlowEditor } from './FlowEditor';
import { PartRoleStart } from './PartRoleStart';
import { LEAD_DEV_REVIEW_TOML } from './flowTemplate';
import { DEFAULT_LIMITS, type FlowLimits, type FlowSource, type FlowTeam, type MachineFlowChoice, type ProjectFlow } from './flowSource';
import './flows.css';

export const FLOW_HOURS: readonly number[] = [1, 2, 4, 8, 12, 24];
export const DEFAULT_FLOW_HOURS = 4;
const TASKS: readonly number[] = [5, 10, 20, 50, 100];
const STEPS: readonly number[] = [20, 50, 100, 200, 500];
const CHECKS: readonly number[] = [5, 10, 20, 60, 120];
const CHOICE_KEY: Record<MachineFlowChoice, string> = { give_and_check: 'flow-machine-give-and-check', give: 'flow-machine-give', off: 'flow-machine-off' };
const enc = new TextEncoder();

/** A refusal of the window's reading, in words: the step and what is wrong. */
export function refusalLine(e: FlowError): string {
  const where = e.at ? t('flow-refused-at', { step: e.at }) : '';
  const what = (() => {
    switch (e.code) {
      case 'too_large': return t('flow-refused-too-large');
      case 'not_text': case 'not_toml': return t('flow-refused-not-toml');
      case 'format': return t('flow-refused-format');
      case 'unknown_key': return t('flow-refused-unknown-key', { key: e.key });
      case 'missing': return t('flow-refused-missing', { key: e.key });
      case 'invalid': return e.key === 'argv' ? t('flow-refused-argv') : t('flow-refused-invalid', { key: e.key });
      case 'duplicate_id': return t('flow-refused-duplicate', { step: e.at });
      case 'unknown_step': return t('flow-refused-unknown-step', { key: e.key });
      case 'unknown_slot': return t('flow-refused-unknown-slot', { key: e.key });
      case 'edge': return t('flow-refused-edge', { key: e.key });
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

/** Whether a part has a running agent: its role's holder, or the one agent it is given to. */
function partRuns(binding: FlowBinding | undefined, team: FlowTeam | undefined): { runs: boolean; who?: string; role?: TeamRoleName } {
  if (!binding) return { runs: false };
  if ('role' in binding) {
    const holder = team?.roles.find((r) => r.role === binding.role)?.agent;
    return { runs: !!holder?.running, who: holder ? t('flow-part-who', { agent: visible(holder.name), machine: visible(holder.machine) }) : undefined, role: binding.role };
  }
  const agent = team?.agents.find((a) => a.node === binding.agent.node && a.agent === binding.agent.agent);
  return { runs: !!agent?.running, who: t('flow-part-who', { agent: visible(binding.agent.name), machine: visible(agent?.machine ?? '') }) };
}

const bindingValue = (b: FlowBinding | undefined): string => (!b ? '' : 'role' in b ? `role:${b.role}` : `agent:${b.agent.node}/${b.agent.agent}`);

export function SetupFlowDialog({ source, flowKey, current, onClose }: {
  source: FlowSource; flowKey: string; current?: ProjectFlow; onClose: () => void;
}) {
  const [from, setFrom] = useState<'template' | 'paste'>('template');
  const [text, setText] = useState(LEAD_DEV_REVIEW_TOML);
  const [editing, setEditing] = useState(false);
  const reading = useMemo(() => readFlow(enc.encode(text)), [text]);
  const flow: Flow | undefined = reading.ok ? reading.flow : undefined;
  const [chosen, setChosen] = useState<ReadonlyMap<string, FlowBinding | null>>(new Map());
  const [limits, setLimits] = useState<FlowLimits>(current?.limits ?? DEFAULT_LIMITS);
  const [hours, setHours] = useState(DEFAULT_FLOW_HOURS);
  const [skip, setSkip] = useState(current?.includeSkipPermissions ?? false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const selects = useRef(new Map<string, HTMLSelectElement>());
  const textId = useId();
  const team = source.team?.(flowKey);
  const machines = source.machines(flowKey);
  const slots = flow?.slots ?? [];
  const bindings: FlowBinding[] = slots.flatMap((slot) => {
    const b = chosen.has(slot) ? chosen.get(slot) : firstBinding(slot, current);
    return b ? [b] : [];
  });
  const parts = slots.map((slot) => ({ slot, binding: bindings.find((b) => b.slot === slot), ...partRuns(bindings.find((b) => b.slot === slot), team) }));
  const idle = parts.find((p) => !p.runs);
  const checks = flow ? flow.steps.flatMap((s, i) => (s.kind === 'check' ? [i + 1] : [])) : [];
  // A flow that waits for the owner's review decision runs only on a board with Review (the writer refuses it otherwise).
  const asksReview = !!flow?.steps.some((s) => s.kind === 'ask' && s.on === 'review');
  // A setting of the project, not something waiting on the person: said in the neutral tone (amber only means "needs you", ADR-0102).
  const reviewOff = reading.ok && asksReview && !!source.review && !source.review(flowKey);
  // ADR-0125 Amendment C: the owner turns the shared board's Review on from here, after the same confirm as the board's settings.
  const turnOn = reviewOff ? source.reviewSwitch?.(flowKey) : undefined;
  const [askingReview, setAskingReview] = useState(false);
  const [reviewError, setReviewError] = useState<string>();
  const reason = !reading.ok ? t('flow-setup-text-refused')
    : reviewOff ? t('flow-setup-review-off')
    : idle ? t(idle.binding ? 'flow-setup-part-idle' : 'flow-setup-part-none', { part: slotWord(idle.slot, idle.binding && 'role' in idle.binding ? [idle.binding] : []) }) : undefined;
  const replacing = current && current.state === 'enabled' ? current : undefined;
  const start = () => {
    if (!flow || reason || !source.enable) return;
    setBusy(true); setError(undefined);
    source.enable(flowKey, { text: enc.encode(text), name: flow.name, bindings, limits, hours, includeSkipPermissions: skip })
      .then(onClose, (e: unknown) => { setBusy(false); setError(typeof e === 'string' ? e : 'flow-setup-failed'); });
  };
  const choose = (slot: string, value: string) => {
    const next = new Map(chosen);
    if (value === '') next.set(slot, null);
    else if (value.startsWith('role:')) next.set(slot, { slot, role: value.slice(5) as TeamRoleName });
    else {
      const a = team?.agents.find((x) => `agent:${x.node}/${x.agent}` === value);
      if (a) next.set(slot, { slot, agent: { node: a.node, agent: a.agent, name: a.name, ...(a.firstRun ? { firstRun: a.firstRun } : {}) } });
    }
    setChosen(next);
  };
  return <Dialog.Root open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
    <Dialog.Portal>
      {/* The start window's levels (StartAgent): a role's start opened from a part, later in the page, comes over it. */}
      <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
      <Dialog.Content aria-describedby={undefined} data-flow-setup="" aria-busy={busy || undefined}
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
          {replacing && <p className="flow-replace m-0" data-flow-replace=""><Icon name="warn" className="size-4 flex-none text-needs-you" />{t('flow-setup-replaces', { name: replacing.name })}</p>}
          <div className="flow-setup__cols">
            <div className="grid min-w-0 content-start gap-2">
              <span className="text-xs font-medium text-muted">{t('flow-setup-from')}</span>
              <SegmentedControl label={t('flow-setup-from')} value={from} disabled={busy} onChange={(next) => {
                setFrom(next);
                if (next === 'template') { setText(LEAD_DEV_REVIEW_TOML); setEditing(false); } else setEditing(true);
              }} items={[{ value: 'template' as const, label: t('flow-setup-from-template') }, { value: 'paste' as const, label: t('flow-setup-from-paste') }]} />
              <div className="mt-2 flex items-center gap-2">
                <label htmlFor={editing ? textId : undefined} className="flex-1 text-xs font-medium text-muted">{t(editing ? 'flow-setup-text' : 'flow-steps-title')}</label>
                <Button size="sm" variant="ghost" data-flow-edit-text="" onClick={() => setEditing((e) => !e)}>
                  <Icon name={editing ? 'step' : 'pencil'} className="size-3.5" />{t(editing ? 'flow-setup-show-steps' : 'flow-setup-edit-text')}
                </Button>
              </div>
              {editing
                ? <textarea id={textId} dir="ltr" spellCheck={false} rows={18} value={text} disabled={busy} data-flow-text=""
                  className="flow-setup__text" onChange={(e) => setText(e.target.value)} />
                : flow
                  ? <div className="kit-card"><FlowEditor flow={flow} text={text} bindings={bindings} disabled={busy} onChange={setText} /></div>
                  : null}
              {!reading.ok && <p role="alert" className="flow-replace m-0" data-flow-refused={reading.error.code}><Icon name="warn" className="size-4 flex-none text-danger" />{refusalLine(reading.error)}</p>}
            </div>
            <div className="grid min-w-0 content-start gap-4">
              {flow && <fieldset className="m-0 grid gap-2 border-0 p-0">
                <legend className="mb-1 p-0 text-xs font-medium text-muted">{t('flow-parts-title')}</legend>
                {parts.map((p) => {
                  const word = slotWord(p.slot, p.binding && 'role' in p.binding ? [p.binding] : []);
                  return <div key={p.slot} className="flow-part" data-flow-part={p.slot}>
                    <span className="text-sm">{slotWord(p.slot)}</span>
                    <select className="min-h-9 min-w-0 rounded-s border border-line bg-surface-1 px-2 text-sm pointer-coarse:min-h-11" value={bindingValue(p.binding)} disabled={busy}
                      aria-label={t('flow-part-choose', { part: slotWord(p.slot) })} ref={(el) => { if (el) selects.current.set(p.slot, el); }}
                      onChange={(e) => choose(p.slot, e.target.value)}>
                      <option value="">{t('flow-part-unbound')}</option>
                      <optgroup label={t('flow-part-roles')}>{TEAM_ROLES.map((r) => <option key={r} value={`role:${r}`}>{t(`team-role-${r}`)}</option>)}</optgroup>
                      {!!team?.agents.length && <optgroup label={t('flow-part-agents')}>{team.agents.map((a) => <option key={`${a.node}/${a.agent}`} value={`agent:${a.node}/${a.agent}`}>{visible(a.name)}</option>)}</optgroup>}
                    </select>
                    <span className="flow-part__who">
                      {p.who && <span className="truncate">{p.who}</span>}
                      {!p.runs && <span className="flow-part__idle">
                        <span className="font-medium text-needs-you">{t(p.binding ? (p.who ? 'flow-part-not-running' : 'flow-part-nobody') : 'flow-part-choose-one', { part: word })}</span>
                        {p.role && <PartRoleStart flowKey={flowKey} role={p.role} demo={source.startRole ? () => source.startRole?.(flowKey, p.role as TeamRoleName) : undefined} />}
                        <Button size="sm" data-flow-part-other="" onClick={() => selects.current.get(p.slot)?.focus()}>{t('flow-part-other')}</Button>
                      </span>}
                    </span>
                  </div>;
                })}
              </fieldset>}
              <div className="grid gap-1">
                <span className="text-xs font-medium text-muted">{t('flow-machines-title')}</span>
                <ul className="m-0 grid list-none p-0">{machines.map((m) => <li key={m.id} className="flow-row" data-flow-machine={m.choice}>
                  <Icon name={m.choice === 'off' ? 'shieldOff' : 'machine'} className="size-4 text-muted" />
                  <span className="grid min-w-0"><span className="truncate">{visible(m.name)}</span><span className="truncate text-caption text-muted">{t(CHOICE_KEY[m.choice])}</span></span>
                  {m.choice !== 'off' && <Icon name="check" className="size-4 text-finished" />}
                </li>)}</ul>
                <span className="text-caption text-muted">{t('flow-machines-own')}{checks.length > 0 && <> {t('flow-setup-checks-where', { steps: checks.join(', '), count: checks.length })}</>}</span>
              </div>
              <div className="grid gap-1">
                <span className="text-xs font-medium text-muted">{t('flow-setup-limits')}</span>
                <div className="flow-limits">
                  <Limit label={t('flow-setup-limit-tasks')} value={limits.tasks} values={TASKS} disabled={busy} onChange={(tasks) => setLimits({ ...limits, tasks })} data="tasks" />
                  <Limit label={t('flow-setup-limit-steps')} value={limits.stepsPerTask} values={STEPS} disabled={busy} onChange={(stepsPerTask) => setLimits({ ...limits, stepsPerTask })} data="steps" />
                  <Limit label={t('flow-setup-limit-checks')} value={limits.checksPerHour} values={CHECKS} disabled={busy} onChange={(checksPerHour) => setLimits({ ...limits, checksPerHour })} data="checks" />
                  <Limit label={t('flow-setup-limit-for')} value={hours} values={FLOW_HOURS} disabled={busy} onChange={setHours} data="hours" word={(h) => t('team-permission-hours-value', { hours: h })} />
                </div>
              </div>
              <label className="flex min-h-9 items-start gap-2 text-sm pointer-coarse:min-h-11">
                <input type="checkbox" className="mt-1" checked={skip} disabled={busy} data-flow-skip="" onChange={() => setSkip((s) => !s)} />
                <span className="grid gap-0.5">{t('team-permission-skip')}<span className="text-xs text-muted">{t(skip ? 'flow-setup-skip-on' : 'flow-setup-skip-off')}</span></span>
              </label>
            </div>
          </div>
          {error && <p role="alert" className="m-0 text-sm text-danger">{t(error)}</p>}
          <div className="flow-setup__foot">
            <span className="flow-setup__note"><Icon name="lock" className="size-3.5 flex-none" />{t('flow-setup-only-these')}</span>
            {reason && <span className={`flow-setup__reason ${reviewOff ? 'text-muted' : 'text-needs-you'}`} data-flow-setup-reason="">{reason}</span>}
            {turnOn && <Button size="sm" data-flow-review-on="" onClick={() => setAskingReview(true)}>{t('board-review-turn-on')}</Button>}
            {reviewError && <span role="alert" className="text-caption text-danger">{reviewError}</span>}
            <ReviewConfirm enabled open={askingReview} onCancel={() => setAskingReview(false)} onConfirm={() => {
              setAskingReview(false); setReviewError(undefined);
              turnOn?.(true).catch((e: unknown) => setReviewError(reviewRefusal(e)));
            }} />
            <Button disabled={busy} onClick={onClose}>{t('team-cancel')}</Button>
            <Button variant="primary" disabled={busy || !!reason || !source.enable} data-flow-start="" onClick={start}>{t('flow-setup-start')}</Button>
          </div>
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

function Limit({ label, value, values, disabled, onChange, data, word }: {
  label: string; value: number; values: readonly number[]; disabled: boolean; onChange: (v: number) => void; data: string; word?: (v: number) => string;
}) {
  const id = useId();
  const all = values.includes(value) ? values : [...values, value].sort((a, b) => a - b);
  return <label className="grid min-w-0 gap-1" htmlFor={id}>
    <span className="text-caption text-muted">{label}</span>
    <select id={id} className="min-h-9 min-w-0 rounded-s border border-line bg-surface-1 px-2 text-sm pointer-coarse:min-h-11" value={value} disabled={disabled} data-flow-limit={data}
      onChange={(e) => onChange(Number(e.target.value))}>{all.map((v) => <option key={v} value={v}>{word ? word(v) : v}</option>)}</select>
  </label>;
}

/** Set up a flow… (or Change…, Set up again…) as a button with its dialog, for the owner where this window can enable a flow. */
export function SetupFlowButton({ source, flowKey, current, label, variant = 'secondary', size = 'sm' }: {
  source: FlowSource; flowKey: string; current?: ProjectFlow; label: string; variant?: 'primary' | 'secondary' | 'ghost'; size?: 'sm' | 'md';
}) {
  const [open, setOpen] = useState(false);
  if (!source.owner(flowKey)) return null;
  return <>
    <Button size={size} variant={variant} data-flow-setup-open="" onClick={() => setOpen(true)}><Icon name={current ? 'pencil' : 'flow'} className="size-3.5" />{label}</Button>
    {open && <SetupFlowDialog source={source} flowKey={flowKey} current={current} onClose={() => setOpen(false)} />}
  </>;
}
