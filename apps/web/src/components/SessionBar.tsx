import { useEffect, useMemo, useRef, useState } from 'react';
import { mayHaveHappened } from '../net/errorText';
import { refusalKey, type ActionResult } from '../net/refusal';
import { NoAskBadge } from './NoAskBadge';
import { approvedHere, skipAnswerOf } from '../net/skipApproval';
import { settingName } from './launchSettingsModel';
import { startedWith } from './launchMemory';
import { Icon } from './Icon';
import { Pill, stateTone } from './kit';
import { Mark } from './StateBadge';
import { Menu, type MenuItem } from '../layout/Menu';
import { duration } from '../net/time';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import type { SessionModel, SessionOptionModel, UiState } from '../model';
import type { ConfigOptionModel } from '../model';
import { actsFreely, skippingNow, choices, choiceState, configChoices, configGroups, CONTEXT_WARN_PERCENT, contextFill, contextLabel, elapsedShort, contextPercent, isChange, needsPlaceholder, shortCount, type OptionKind } from './sessionChoice';

// ADR-0090: the word a setting is called in the window. The three the window knows get its own words (the agent's name for them is its
// own and untrusted); any other keeps the agent's name.
const CATEGORY_WORD: Record<string, string> = { mode: 'session-mode', model: 'session-model', thought_level: 'session-effort' };
const configWord = (o: ConfigOptionModel): string => (CATEGORY_WORD[o.category] ? t(CATEGORY_WORD[o.category] as string) : visible(o.name || o.id));

// ADR-0058: the mode and model a chat agent runs with, how full its context is, and what it says it cost. The pickers appear only
// for what the agent reported. A mode or setting in which the agent acts without asking is sent like any other choice: the machine raises
// an approval card the owner signs (ADR-0090 Amendment A); until it is answered the control says it waits and shows no new value.
// `state` and `tokens` belong to the header (`status`): the agent's state as the kit's status pill with its running time, and the tokens used so
// far. This is the one place a chat agent's state and tokens are shown: the window's and the pane's headers leave them out for a chat agent.
// A switch the machine holds until the owner signs the card: which control, the value asked for and the card (`<node>/<approval id>`).
// `asking`: the card waits; `confirming`: this window approved it and the agent has not reported it yet; `late`: that took long, the control shows what the agent reports.
interface Wait { control: string; value: string; approval: string; state: 'asking' | 'confirming' | 'late'; at: number }
// The messages about a held switch that go away once the agent reports the value.
const HELD_NOTES = ['session-skip-approved-pending', 'session-skip-unconfirmed'];
const CONFIRM_MS = 20_000; // how long an approved switch may take to be reported before the window says so
const waitWord = (w: Wait): string => t(w.state === 'confirming' ? 'session-waiting-confirm' : 'session-waiting-approval');
const NOBODY_MS = 30_000; // how long a switch is held when the window has no view of the cards at all
const refusedKey = (control: string, value: string) => `${control}|${value}`;

/** Whether ContextBar draws anything for this session: a row that holds it draws no empty box without it (t-6626). */
export const hasContextBar = (session?: SessionModel): session is SessionModel =>
  !!session && contextPercent(session) !== undefined && !!contextLabel(session);

/** A context nearly full, in words ("85% context"), where no meter is drawn (the phone's top bar, t-11614 slice 2); nothing below the mark. */
export function ContextHigh({ session }: { session?: SessionModel }) {
  const pct = contextPercent(session);
  if (pct === undefined || pct < CONTEXT_WARN_PERCENT) return null;
  return <span className="flex-none text-risk tabular-nums" data-context-high="">{t('context-high', { percent: pct })}</span>;
}

export function ContextBar({ session, compact }: { session?: SessionModel; compact?: boolean }) {
  const pct = contextPercent(session);
  const label = contextLabel(session);
  if (!hasContextBar(session) || pct === undefined || !label) return null;
  const said = t(label.key, { percent: label.percent });
  const tip = compact
    ? t('session-context-compact', { used: shortCount(session.contextTokens), size: shortCount(session.contextWindow), percent: pct })
    : said;
  return (
    /* Drawn with design tokens, not a native <meter>: Chromium paints its empty track light grey, which reads as full in dark mode. */
    <span role="meter" aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct} aria-label={tip}
      title={compact ? tip : undefined} tabIndex={compact ? 0 : undefined}
      className={`relative h-1.5 ${compact ? 'w-12 flex-none' : 'w-16'} overflow-hidden rounded-full border border-line bg-surface-2`}>
      <span className={`context-fill absolute inset-y-0 start-0 rounded-full transition-[width] duration-150 motion-reduce:transition-none ${contextFill(pct)}`}
        style={{ width: `${session.contextTokens > 0 ? Math.max(pct, 2) : 0}%` }} />
    </span>
  );
}

export function SessionBar({ agentKey, launchSettings, session, choose, setConfig, disabled, startedMs, state, stateWord, tokens, approvals, launchedFree, part = 'all', compact = false }: { part?: 'all' | 'controls' | 'status';
  /** Launch choices the machine applied, including starts from other devices. */
  launchSettings?: readonly [string, string][];
  /** t-11614: a narrow composer draws the controls as one chip naming the current values, whose menu holds the same menus. */
  compact?: boolean; agentKey: string; session: SessionModel; startedMs?: number; state?: UiState; /** The state's own words where they differ from its name (t-10753: "Machine away"). */ stateWord?: string; tokens?: number; choose?: (agentKey: string, kind: OptionKind, id: string) => Promise<ActionResult>; setConfig?: (agentKey: string, configId: string, value: string) => Promise<ActionResult>; disabled?: boolean; approvals?: ReadonlySet<string>; launchedFree?: boolean }) {
  const [waits, setWaits] = useState<Wait[]>([]);
  // Choices this machine's own settings refuse (`agent.option_forbidden`): kept marked unavailable, with the reason, for this agent.
  const [refused, setRefused] = useState<ReadonlySet<string>>(() => new Set());
  const seen = useRef(new Set<string>());
  const agentGen = useRef(0);
  const busyRef = useRef(false);
  const [failed, setFailed] = useState<string | false>(false); // the locale key of what to say when a change did not go through
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    agentGen.current++;
    busyRef.current = false;
    setWaits([]);
    setRefused(new Set());
    seen.current.clear();
    setFailed(false);
    setBusy(false);
  }, [agentKey]);
  const hasChoose = !disabled && !!choose;
  const hasConfig = !disabled && !!setConfig;
  useEffect(() => {
    agentGen.current++;
    busyRef.current = false;
    setBusy(false);
  }, [hasChoose, hasConfig]);
  useEffect(() => () => { agentGen.current++; busyRef.current = false; }, []);
  // How long it has run, when this window saw it start; moves once a second-ish (every 15 s is enough for minutes).
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => { if (!startedMs || disabled) return; const id = setInterval(() => setNow(Date.now()), 30000); return () => clearInterval(id); }, [startedMs, disabled]);
  const elapsed = startedMs && !disabled ? Math.max(0, now - startedMs) : undefined;
  const pct = contextPercent(session);
  const label = contextLabel(session);
  const said = label ? t(label.key, { percent: label.percent }) : '';
  // What the machine answered to a choice: applied, refused (by its own policy or otherwise), or held until the owner signs the card.
  const settle = (r: ActionResult, control: string, value: string) => {
    if (r === true) { setFailed(false); return; }
    if (typeof r === 'object') { setFailed(false); setWaits((w) => [...w.filter((x) => x.control !== control), { control, value, approval: r.approvalNeeded, state: 'asking' as const, at: Date.now() }]); return; }
    const code = typeof r === 'string' ? r : '';
    if (code === 'agent.option_forbidden') setRefused((c) => new Set(c).add(refusedKey(control, value)));
    setFailed(refusalKey(code) ?? (mayHaveHappened({ code }) ? 'session-change-uncertain' : 'session-change-failed'));
  };
  // What the agent reports now for a control: a setting of its own, else the older mode or model.
  const reported = (s: SessionModel, control: string): string | undefined => {
    const c = s.config?.find((o) => o.id === control);
    if (c) return c.current;
    return control === 'mode' ? s.currentMode : control === 'model' ? s.currentModel : undefined;
  };
  const sessionNow = useRef(session);
  sessionNow.current = session;
  // A held switch ends when the agent reports the value (applied). When its card is gone without that: a denial put the control back at once; an
  // approval made here waits for the agent's report (said plainly if it takes long, and cleared when it comes); an outcome this window did not see
  // (answered elsewhere, ran out, withdrawn) gets a short grace, then the control says it was not switched. With no view of the cards at all the wait is bounded.
  useEffect(() => {
    if (waits.length === 0) return;
    const timers: ReturnType<typeof setTimeout>[] = [];
    const done = waits.filter((w) => disabled || reported(session, w.control) === w.value);
    const change = new Map<Wait, Wait | null>();
    for (const w of waits) {
      if (done.includes(w)) continue;
      const later = (ms: number, f: () => void) => timers.push(setTimeout(() => { if (reported(sessionNow.current, w.control) !== w.value) f(); }, ms));
      if (!approvals) { if (w.state !== 'late') later(NOBODY_MS, () => { setWaits((cur) => cur.filter((x) => x !== w)); setFailed('session-skip-unconfirmed'); }); continue; }
      if (approvals.has(w.approval)) { seen.current.add(w.approval); if (w.state !== 'asking') change.set(w, { ...w, state: 'asking' }); continue; }
      const outcome = skipAnswerOf(w.approval);
      if (outcome === 'approved') {
        if (w.state === 'asking') change.set(w, { ...w, state: 'confirming', at: Date.now() });
        else if (w.state === 'confirming') later(Math.max(0, w.at + CONFIRM_MS - Date.now()), () => { setWaits((cur) => cur.map((x) => (x === w ? { ...w, state: 'late' } : x))); setFailed('session-skip-approved-pending'); });
      } else later(outcome === 'denied' ? 300 : seen.current.has(w.approval) ? 2000 : 6000, () => { setWaits((cur) => cur.filter((x) => x !== w)); setFailed('session-skip-not-applied'); });
    }
    if (done.length > 0 || change.size > 0) {
      setWaits((cur) => cur.filter((x) => !done.includes(x)).map((x) => change.get(x) ?? x));
      // The agent reported it after the window had said it was still waiting: that note no longer holds.
      if (done.length > 0) setFailed((f) => (f && HELD_NOTES.includes(f) ? false : f));
    }
    return () => timers.forEach(clearTimeout);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [waits, approvals, session, disabled]);
  const apply = async (kind: OptionKind, id: string) => {
    if (!choose || busyRef.current) return;
    busyRef.current = true;
    const gen = agentGen.current;
    setWaits((w) => w.filter((x) => x.control !== kind));
    setBusy(true);
    try {
      const r = await choose(agentKey, kind, id);
      if (agentGen.current !== gen) return;
      settle(r, kind, id);
    } catch {
      if (agentGen.current === gen) setFailed('session-change-failed');
    } finally {
      if (agentGen.current === gen) { busyRef.current = false; setBusy(false); }
    }
  };
  const pick = (kind: OptionKind, id: string) => {
    if (!isChange(kind === 'mode' ? session.currentMode : session.currentModel, id)) return; // the placeholder and the one in use are not choices
    setFailed(false);
    void apply(kind, id);
  };
  // A custom menu, not a native select: it looks the same on every platform and in both themes, and lists only what the agent reported.
  // t-5394: Mode may take the row's whole width (Model wraps under it) before its name is cut, as "Bypass Permissions (does not ask)" needs.
  const pickerParts = (kind: OptionKind, list: readonly SessionOptionModel[], current: string) => {
    if (list.length === 0) return null;
    const word = t(kind === 'mode' ? 'session-mode' : 'session-model');
    const name = (o: SessionOptionModel) => {
      const shown = visible(o.name || o.id);
      return o.skipsPermissions ? t('session-mode-unasked', { name: shown }) : shown;
    };
    const now = list.find((o) => o.id === current);
    const wait = waits.find((x) => x.control === kind);
    const shown = wait && wait.state !== 'late' ? waitWord(wait) : now ? name(now) : needsPlaceholder(current) ? t('session-not-reported') : visible(current);
    // A choice this machine's settings refuse stays marked unavailable with the reason; any other is sent, a skipping one waits for the owner's card.
    const items: MenuItem[] = choices(list, current).map((o) => { const no = refused.has(refusedKey(kind, o.id)); return { label: name(o), checked: o.id === current, disabled: disabled || busy || !choose || no, hint: no ? t('session-forbidden-hint') : undefined, run: () => pick(kind, o.id) }; });
    return { word, shown, items };
  };
  // t-14151: an ended agent's settings are only read, so each is a plain chip with its value: a button there opened a menu in which nothing
  // could be chosen.
  const readChip = (key: string, word: string, shown: string, wide = false) => (
    <span key={key} className={`ide-chip h-7 min-w-0 session-chip rounded-s px-2.5 ${wide ? 'max-w-full' : 'max-w-56'}`} data-session-read={key}>
      <span className="flex-none">{word}</span>{' '}<span className="min-w-0 truncate font-medium text-ink">{shown}</span>
    </span>
  );
  // t-16001: a chip shows the value alone, and says what it is in its name and tooltip; `word` puts it before the value, where the value says
  // too little by itself ("Default", or an effort without its model).
  const openChip = (key: string, label: string, shown: string, items: MenuItem[], word?: string, wide = false) => (
    <Menu key={key} label={label} items={items} align="start" className={`ide-chip h-7 min-w-0 cursor-pointer session-chip rounded-s px-2.5 hover:border-accent hover:text-ink ${wide ? 'max-w-full' : 'max-w-72'}`}>
      {/* The space (not drawn between flex items) keeps the button's text its name, "Mode Build" in "Mode: Build" (WCAG 2.5.3, t-10983). */}
      {word && <><span className="flex-none">{word}</span>{' '}</>}<span className="min-w-0 truncate font-medium text-ink">{shown}</span><Icon name="chevronDown" className="size-3 flex-none" />
    </Menu>
  );
  // ADR-0090: the agent's own settings. Choosing one sends `AgentSetConfig`; one the node marks as acting without asking is sent the same
  // way and waits for the owner's approval card (Amendment A).
  const groups = useMemo(() => configGroups(session), [session]);
  const applyConfig = async (o: ConfigOptionModel, value: string) => {
    if (!setConfig || busyRef.current || value === o.current) return;
    busyRef.current = true;
    const gen = agentGen.current;
    setFailed(false);
    setWaits((w) => w.filter((x) => x.control !== o.id));
    setBusy(true);
    try {
      const r = await setConfig(agentKey, o.id, value);
      if (agentGen.current !== gen) return;
      settle(r, o.id, value);
    } catch {
      if (agentGen.current === gen) setFailed('session-change-failed');
    } finally {
      if (agentGen.current === gen) { busyRef.current = false; setBusy(false); }
    }
  };
  const choiceName = (o: ConfigOptionModel, c: { id: string; name: string; skipsPermissions: boolean }): string => {
    const base = o.type === 'boolean' ? t(c.id === 'true' ? 'session-on' : 'session-off') : visible(c.name || c.id);
    return c.skipsPermissions ? t('session-mode-unasked', { name: base }) : base;
  };
  const configItems = (o: ConfigOptionModel): MenuItem[] => configChoices(o).map((c) => {
    const st = choiceState(o, c.id);
    const no = refused.has(refusedKey(o.id, c.id));
    return { label: choiceName(o, c), checked: st === 'current', disabled: disabled || busy || !setConfig || no, hint: no ? t('session-forbidden-hint') : undefined, run: () => void applyConfig(o, c.id) };
  });
  const configShown = (o: ConfigOptionModel): string => {
    const w = waits.find((x) => x.control === o.id);
    if (w && w.state !== 'late') return waitWord(w);
    const now = configChoices(o).find((c) => c.id === o.current);
    return now ? choiceName(o, now) : visible(o.current) || t('session-not-reported');
  };
  // A control in the row: the older picker or one of the agent's own settings, the same to draw.
  interface Control { id: string; word: string; shown: string; items: MenuItem[]; plain: boolean }
  const older = (kind: OptionKind, list: readonly SessionOptionModel[], current: string): Control | undefined => {
    const parts = pickerParts(kind, list, current);
    return parts ? { id: kind, ...parts, plain: current === 'default' } : undefined;
  };
  const own = (o: ConfigOptionModel): Control => ({ id: o.id, word: configWord(o), shown: configShown(o), items: configItems(o), plain: o.current === 'default' });
  const chipOf = (c: Control, named: boolean, wide = false) => disabled ? readChip(c.id, c.word, c.shown, wide)
    : openChip(c.id, `${c.word}: ${c.shown}`, c.shown, c.items, named || c.plain ? c.word : undefined, wide);
  const moreItems: MenuItem[] = groups.more.map((o) => ({ label: `${configWord(o)}: ${configShown(o)}`, items: configItems(o) }));
  // An absent list means an older node or no settings chosen. Only then consult this browser’s memory.
  // Keep the live pickers in charge of any setting the agent reports.
  const hasEffort = groups.chips.some((o) => o.category === 'thought_level');
  const started = useMemo(() => (launchSettings ?? startedWith(agentKey))
    .filter(([id]) => !(id === 'model' && (session.models.length > 0 || groups.replaces.model))
      && !(id === 'mode' && (session.modes.length > 0 || groups.replaces.mode)) && !(id === 'effort' && hasEffort))
    .map(([id, value]) => [visible(id), visible(value)] as const),
  [agentKey, launchSettings, session.models.length, session.modes.length, groups, hasEffort]);
  // What makes it act without asking now, in the agent's own words ("Mode: YOLO"), for the sign's tooltip.
  const freeCause = skippingNow(session).map(({ option, value }) => {
    if (option === 'mode') return `${t('session-mode')}: ${visible(session.modes.find((o) => o.id === value)?.name || value)}`;
    const o = (session.config ?? []).find((c) => c.id === option);
    if (!o) return value;
    const shown = o.type === 'boolean' ? t(value === 'true' ? 'session-on' : 'session-off') : visible(configChoices(o).find((c) => c.id === value)?.name || value);
    return `${configWord(o)}: ${shown}`;
  }).join(', ');
  // The acts-without-asking sign (ADR-0059, ADR-0090 Amendment A) stands beside Mode, the control that usually causes it, as a red-tinted tag:
  // the bolt, no words, its meaning in its tooltip and name. Started so (`launchedFree`): for its whole life; switched so: while the agent's
  // current mode or setting skips. Without a Mode control it leads the row.
  const free = launchedFree ? <NoAskBadge key="free" agent={{ skipsPermissions: true }} look="tag" />
    : !disabled && actsFreely(session) ? <NoAskBadge key="free" agent={{ skipsPermissions: true }} session look="tag" cause={freeCause} approved={skippingNow(session).every((x) => approvedHere(agentKey, x.option, x.value))} />
    : null;
  const ownOf = (category: ConfigOptionModel['category']) => { const o = groups.chips.find((c) => c.category === category); return o && own(o); };
  const mode = !groups.replaces.mode ? older('mode', session.modes, session.currentMode) : ownOf('mode');
  const model = !groups.replaces.model ? older('model', session.models, session.currentModel) : ownOf('model');
  const effort = ownOf('thought_level');
  // t-16001: the model and its effort are one chip and one menu, each part under its own name. After a long list of models the efforts
  // would be out of sight, so they come first there.
  const both = (m: Control, e: Control) => {
    const part = (c: Control, divider: boolean) => c.items.map((x, i) => (i === 0 ? { ...x, heading: c.word, divider } : x));
    const effortFirst = m.items.length > 8;
    // "Default" says nothing of whose it is, so it keeps its word here as well.
    const shown = [m, e].map((c) => (c.plain ? `${c.word} ${c.shown}` : c.shown)).join(', ');
    return openChip('model-effort', `${t('session-model-effort')}: ${shown}`, shown, effortFirst ? [...part(e, false), ...part(m, true)] : [...part(m, false), ...part(e, true)]);
  };
  // By the setting itself, not its id: an older mode picker is called "mode" too, and a setting of that id must not fall out of the row.
  const drawn = new Set(['mode', 'model', 'thought_level'].map((c) => groups.chips.find((o) => o.category === c)));
  // What a change answered: drawn after the controls, as one chip or as the row.
  const notes = <>
    {waits.some((w) => w.state === 'asking') && <span role="status" className="text-xs text-needs-you">{t('session-waiting-approval-note')}</span>}
    {failed && <span role="status" className="text-xs text-danger">{t(failed)}</span>}
  </>;
  // The mode is last, so what the agent may do without asking stands beside it, and what the composer puts after the bar ("Asks less") too.
  const controls = <>
    {!mode && free}
    {model && effort && !disabled ? both(model, effort) : <>{model && chipOf(model, false)}{effort && chipOf(effort, true)}</>}
    {groups.chips.filter((o) => !drawn.has(o)).map((o) => chipOf(own(o), true))}
    {disabled ? groups.more.map((o) => chipOf(own(o), true)) : moreItems.length > 0 && openChip('more', t('session-more'), t('session-more'), moreItems)}
    {started.map(([id, value]) =><span key={id} className="ide-chip h-7 session-chip rounded-s px-2.5" title={t('session-started-hint')}>{t('session-started-with', { name: settingName({ id, label: `setting-${id}`, values: [], defaultValue: '' }, t), value })}</span>)}
    {mode && chipOf(mode, false, true)}{mode && free}
    {notes}
  </>;
  const word = stateWord ?? (state ? t(`state-${state}`) : '');
  const contextMeter = pct !== undefined && (
    <span className="flex items-center gap-2 text-xs text-muted" title={t('session-context-detail', { used: shortCount(session.contextTokens), size: shortCount(session.contextWindow) })}>
      <span>{said}</span>
      <ContextBar session={session} />
      <span className="hidden font-mono tabular-nums @2xl:inline">{shortCount(session.contextTokens)} / {shortCount(session.contextWindow)}</span>
    </span>
  );
  const status = <>
    {state && (
      <span className="inline-flex" title={elapsed !== undefined ? t('session-elapsed-hint') : undefined} data-state-pill={state}>
        <Pill tone={stateTone(state)} icon={<Mark state={state} />}>
          {elapsed !== undefined && elapsedShort(elapsed) ? t('chat-state-since', { state: word, time: elapsedShort(elapsed) ?? '' }) : word}
        </Pill>
      </span>
    )}
    {!state && elapsed !== undefined && <span className="ide-chip" title={t('session-elapsed-hint')}><Icon name="clock" className="size-3" />{duration(elapsed)}</span>}
    {state && <span className="flex-1" />}
    {contextMeter}
    {tokens ? <span className="text-xs text-muted tabular-nums">{t('usage-total-tokens', { count: tokens, short: shortCount(tokens) })}</span> : null}
  </>;
  // The controls (mode, model) belong with the composer and the status (context, time) with the header; `all` keeps them in one row.
  if (part === 'controls' && compact) {
    // The same menus as the row, each a submenu of one chip that names the values in use; the acts-without-asking sign and what a change
    // answered stay beside it, never folded away.
    const parts = [!groups.replaces.mode ? pickerParts('mode', session.modes, session.currentMode) : null, !groups.replaces.model ? pickerParts('model', session.models, session.currentModel) : null]
      .filter((x): x is NonNullable<typeof x> => !!x);
    const items: MenuItem[] = [
      ...parts.map((x) => ({ label: `${x.word}: ${x.shown}`, items: x.items })),
      ...groups.chips.map((o) => ({ label: `${configWord(o)}: ${configShown(o)}`, items: configItems(o) })),
      ...moreItems,
      ...started.map(([id, value]) => ({ label: t('session-started-with', { name: settingName({ id, label: `setting-${id}`, values: [], defaultValue: '' }, t), value }), disabled: true, why: t('session-started-hint') })),
    ];
    // Shown as "Fake 1 · Default · Medium" after the settings icon (cut, the icon never); said as "Session settings: Fake 1, Default, Medium".
    const values = [...parts.map((x) => x.shown), ...groups.chips.map(configShown)];
    const summary = values.join(' · ');
    return (
      // It asks for little and takes what is left (`flex-[999_1_8rem]`), so on a phone it stays on the line of the "+" with the sign in it.
      <div className="flex min-w-0 flex-[999_1_8rem] flex-wrap items-center gap-x-2 gap-y-1.5" role="group" aria-label={t('session-header')} data-session-compact="">
        {/* The sign and the chip stay on one line: the chip's values shorten, the sign never sits alone on a row above it. */}
        <div className="flex min-w-0 max-w-full items-center gap-x-2 [&>span:last-child]:min-w-0">
        {free}
        {items.length > 0 && (disabled
          ? <span className="ide-chip h-7 max-w-full min-w-0 session-chip rounded-s px-2.5" data-session-read="all"
            title={[...parts.map((x) => `${x.word}: ${x.shown}`), ...[...groups.chips, ...groups.more].map((o) => `${configWord(o)}: ${configShown(o)}`)].join(', ')}>
            <Icon name="settings" className="size-3.5 flex-none" /><span className="min-w-0 truncate font-medium text-ink">{summary || t('session-more')}</span>
          </span>
          : <Menu label={`${t('session-settings')}: ${summary || t('session-more')}`} items={items} align="start" className="ide-chip h-7 max-w-full min-w-0 cursor-pointer session-chip rounded-s px-2.5 hover:border-accent hover:text-ink">
            <Icon name="settings" className="size-3.5 flex-none" /><span className="min-w-0 truncate font-medium text-ink">{summary || t('session-more')}</span><Icon name="chevronDown" className="size-3 flex-none" />
          </Menu>
        )}
        </div>
        {notes}
      </div>
    );
  }
  if (part === 'controls') return <div className="flex min-w-0 flex-col gap-1.5"><div className="flex flex-wrap items-center gap-x-2 gap-y-1.5" role="group" aria-label={t('session-header')}>{controls}</div></div>;
  if (part === 'status') return pct === undefined && elapsed === undefined && !state && !tokens ? null : <div className="flex w-full flex-wrap items-center gap-x-3 gap-y-1.5">{status}</div>;
  return (
    <div className="flex flex-none flex-col gap-1.5 border-b border-line pb-2">
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1.5" role="group" aria-label={t('session-header')}>{controls}{status}</div>
    </div>
  );
}
