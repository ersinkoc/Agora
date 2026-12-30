// t-6175 (ADR-0169 phase (b), docs/ux/flows.md "Editing a flow"): Set up a flow's steps, editable. The same numbered sentences as the
// read-only list, with the edges drawn in two gutters (flowGutter.ts): choosing a step opens its details under its row, every way of it a
// "Goes to" choice, a loop's cap, note and way out beside it. Each change goes through flowEdit.ts, so it is written back as the TOML the
// owner signs and read again as the node reads it; one the reading refuses snaps back with the reading's own words. Alt+↑/↓ moves the
// chosen step, so nothing needs a pointer. A text with comments (#) asks first: a change rewrites it in the one canonical form.
import { useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent as ReactMouseEvent, type PointerEvent as ReactPointerEvent, type ReactNode } from 'react';
import { Button } from '../components/kit';
import { Icon } from '../components/Icon';
import { t } from '../i18n';
import { Menu } from '../layout/Menu';
import { commandLine, isBackEdge, loopMax, slotWord, stepSentence, type Flow, type FlowBinding, type FlowEdge, type FlowStep, type FlowStepKind } from './flow';
import { connect, edgeAt, edgeKeysOf, insert, moveStep, needsTextEdit, remove, setEdge, setStep, settle, type EdgeKey, type EdgePath, type Edited, type NewStep } from './flowEdit';
import { arcPath, arcsOf, arrowPath, capYPositions, LANES, rowAt, slotAt } from './flowGutter';
import { MAX_LOOP, type FlowError } from './flowRead';
import { STEP_ICON } from './FlowSteps';
import { refusalLine } from './SetupFlow';
import './flows.css';

/** Pixels between two lanes of a gutter; widened when multiple lanes carry cap labels (`×3`) so labels never overlap adjacent arcs. */
const LANE = 7;
const CAP_LANE = 16;
const laneStep = (lanes: number, hasCap: boolean) => (hasCap && lanes > 1 ? CAP_LANE : LANE);
/** A gutter's width: as many lanes as its arcs use and one more, or none (the steps keep the room, which a phone needs). */
const gutterOf = (lanes: number, hasCap: boolean) => (lanes === 0 ? 0 : laneStep(lanes, hasCap) * (Math.min(lanes, LANES) + 1));

// A field's ground, line and corners are the window's own (parts/base.css); here only its size.
const FIELD_CLASS = 'min-h-9 min-w-0 px-2 text-sm pointer-coarse:min-h-11';

/** Whether a flow's text holds a TOML comment (a `#` outside every string), which a change in the editor does not keep. */
export function hasComment(text: string): boolean {
  let i = 0;
  while (i < text.length) {
    const c = text[i]!;
    if (c === '#') return true;
    if (c === '"' || c === "'") {
      const triple = text.startsWith(c.repeat(3), i);
      const end = triple ? c.repeat(3) : c;
      i += end.length;
      while (i < text.length && !text.startsWith(end, i)) {
        if (c === '"' && text[i] === '\\') i++;
        else if (!triple && text[i] === '\n') break;
        i++;
      }
      i += end.length;
      continue;
    }
    i++;
  }
  return false;
}

/** The inverse of `commandLine`: whitespace separates words, double-quoted words use JSON escapes. Refuse ambiguous or incomplete input. */
export function commandWords(line: string): string[] | null {
  const words: string[] = [];
  const token = /"(?:[^"\\]|\\.)*"|[^\s"]+/y;
  let at = 0;
  while (at < line.length) {
    if (/\s/.test(line[at]!)) { at++; continue; }
    token.lastIndex = at;
    const match = token.exec(line);
    if (!match || (token.lastIndex < line.length && !/\s/.test(line[token.lastIndex]!))) return null;
    const word = match[0];
    try { words.push(word.startsWith('"') ? JSON.parse(word) as string : word); }
    catch { return null; }
    at = token.lastIndex;
  }
  return words;
}

/** A whole number typed in a field: `undefined` when left empty, `null` when it is not one (refused as `invalid` for its key). */
export function wholeNumber(v: string): number | undefined | null {
  const s = v.trim();
  return s === '' ? undefined : /^[0-9]+$/.test(s) ? Number(s) : null;
}

/** What a new step of each kind starts as (`insert` gives its id and ways); the person changes it in its details. */
function newStep(kind: Exclude<FlowStepKind, 'branch'>, flow: Flow): NewStep {
  switch (kind) {
    case 'take': return { kind, column: 'todo' };
    case 'give': return { kind, slot: flow.slots[0] ?? '' };
    case 'wait': return { kind, on: 'reported' };
    case 'check': return { kind, argv: ['true'], dir: '.', timeoutS: 600, env: [] };
    case 'move': return { kind, column: 'doing' };
    case 'message': return { kind, to: { leader: true }, text: t('flow-edit-new-message') };
    case 'ask': return { kind, on: 'review' };
  }
}

const ADDABLE: Exclude<FlowStepKind, 'branch'>[] = ['give', 'wait', 'check', 'move', 'message', 'ask', 'take'];

/** A way's name in the details: "Then", "If it passed", … */
function wayLabel(step: FlowStep, path: EdgePath): string {
  if (path.endsWith('.exhausted')) return t('flow-edit-way-exhausted');
  const key = path as EdgeKey;
  if (key === 'next') return t(step.kind === 'check' ? 'flow-edit-way-check' : 'flow-edit-way-next');
  return t(`flow-edit-way-${key.replace('_', '-')}`);
}

export function FlowEditor({ flow, text, bindings, takeMatches, disabled, onChange }: {
  flow: Flow;
  /** The text `flow` was read from: a change replaces it. */
  text: string;
  bindings?: readonly FlowBinding[];
  /** Live count of open board tasks matching a take step's column and label (t-6976). */
  takeMatches?: (column: 'todo' | 'blocked', label?: string) => number;
  disabled?: boolean;
  /** A change the reading takes: the new text. */
  onChange: (text: string) => void;
}) {
  const [chosen, setChosen] = useState<number>();
  const [refused, setRefused] = useState<FlowError>();
  const [agreed, setAgreed] = useState(false);
  const commented = useMemo(() => hasComment(text), [text]);
  const textOnly = useMemo(() => needsTextEdit(flow), [flow]);
  const locked = disabled || textOnly || (commented && !agreed);
  const apply = (e: Edited, choose?: number) => {
    if (!e.ok) { setRefused(e.error); return; }
    setRefused(undefined);
    if (choose !== undefined) setChosen(choose);
    onChange(e.text);
  };
  const move = (from: number, to: number) => {
    if (locked || to < 0 || to >= flow.steps.length) return;
    apply(moveStep(flow, from, to), to);
  };
  const rowKey = (e: KeyboardEvent, i: number) => {
    if (!e.altKey || (e.key !== 'ArrowUp' && e.key !== 'ArrowDown')) return;
    e.preventDefault();
    move(i, e.key === 'ArrowUp' ? i - 1 : i + 1);
  };

  // The rows' middles, for the gutters.
  const list = useRef<HTMLOListElement>(null);
  const heads = useRef(new Map<number, HTMLElement>());
  const rows = useRef(new Map<number, HTMLElement>());

  // Dragging (t-6175 S3b): a row by its grip to another place, or a way's end (its dot in the details) onto the step it should go to.
  // The keyboard and the selects do the same, so the grip and the dots are pointer-only (aria-hidden).
  const [drag, setDrag] = useState<{ row: number; to: number } | { end: EdgePath; over: number }>();
  const rects = (): (readonly [number, number])[] => flow.steps.map((_, i) => {
    const r = rows.current.get(i)?.getBoundingClientRect();
    return r ? [r.top, r.bottom] as const : [0, 0] as const;
  });
  const dragging = (onMove: (y: number) => void, onDrop: () => void) => ({
    onPointerDown: (e: ReactPointerEvent) => {
      if (locked || e.button !== 0) return;
      e.preventDefault(); e.stopPropagation();
      (e.currentTarget as Element).setPointerCapture?.(e.pointerId);
      onMove(e.clientY);
    },
    onPointerMove: (e: ReactPointerEvent) => { if ((e.currentTarget as Element).hasPointerCapture?.(e.pointerId) ?? drag) onMove(e.clientY); },
    onPointerUp: (e: ReactPointerEvent) => { (e.currentTarget as Element).releasePointerCapture?.(e.pointerId); onDrop(); },
    onPointerCancel: () => setDrag(undefined),
    onClick: (e: ReactMouseEvent) => e.stopPropagation(),
  });
  const rowGrip = (i: number) => dragging(
    (y) => setDrag({ row: i, to: slotAt(rects().map(([a, b]) => (a + b) / 2), i, y) }),
    () => { setDrag(undefined); if (drag && 'row' in drag && drag.to !== drag.row) move(drag.row, drag.to); },
  );
  const wayEnd = (path: EdgePath) => dragging(
    (y) => setDrag({ end: path, over: rowAt(rects(), y) ?? 0 }),
    () => {
      setDrag(undefined);
      if (drag && 'end' in drag && chosen !== undefined && edgeAt(flow.steps[chosen]!, drag.end)?.to !== drag.over) {
        const step = flow.steps[chosen]!;
        const base = drag.end === 'timeout' && step.kind === 'wait' ? withSeconds(flow, chosen, step.seconds ?? NEW_WAIT_SECONDS) : flow;
        apply(connect(base, chosen, drag.end, drag.over));
      }
    },
  );
  // Where a dragged row would land: a line before the row it goes before, or after the last.
  const others = drag && 'row' in drag ? flow.steps.map((_, i) => i).filter((i) => i !== drag.row) : [];
  const dropBefore = drag && 'row' in drag && drag.to !== drag.row ? others[drag.to] : undefined;
  const dropAfter = drag && 'row' in drag && drag.to !== drag.row && drag.to === others.length ? others.at(-1) : undefined;
  const [ys, setYs] = useState<number[]>([]);
  const [height, setHeight] = useState(0);
  useLayoutEffect(() => {
    const el = list.current;
    if (!el) return;
    const measure = () => {
      const top = el.getBoundingClientRect().top;
      setYs(flow.steps.map((_, i) => {
        const r = heads.current.get(i)?.getBoundingClientRect();
        return r ? Math.round(r.top - top + Math.min(r.height, 28) / 2) : 0;
      }));
      setHeight(el.getBoundingClientRect().height);
    };
    measure();
    const observer = typeof ResizeObserver === 'undefined' ? undefined : new ResizeObserver(measure);
    observer?.observe(el);
    return () => observer?.disconnect();
  }, [flow, chosen]);
  const arcs = useMemo(() => arcsOf(flow), [flow]);
  // The gutters are physical sides: a loop is drawn on the left in a right-to-left page too.
  const lanes = (side: 'left' | 'right') => arcs.reduce((m, a) => (a.side === side ? Math.max(m, a.lane + 1) : m), 0);
  const leftLanes = lanes('left'), rightLanes = lanes('right');
  const leftHasCap = arcs.some((a) => a.side === 'left' && a.cap !== undefined);
  const rightHasCap = arcs.some((a) => a.side === 'right' && a.cap !== undefined);
  const leftStep = laneStep(leftLanes, leftHasCap), rightStep = laneStep(rightLanes, rightHasCap);
  const gl = gutterOf(leftLanes, leftHasCap), gr = gutterOf(rightLanes, rightHasCap);
  const capYs = useMemo(() => capYPositions(arcs, ys), [arcs, ys]);
  const width = list.current?.getBoundingClientRect().width ?? 0;

  return (
    <div className="flow-edit" data-flow-editor="" style={{ paddingLeft: gl, paddingRight: gr }}>
      <label className="mb-2 flex flex-wrap items-center gap-2 text-sm">{t('flow-at-once')}
        <select className={FIELD_CLASS} data-flow-at-once="" value={flow.atOnce ?? 1} disabled={locked}
          onChange={event => apply(settle({ ...flow, atOnce: Number(event.target.value) }))}>
          {Array.from({ length: 16 }, (_, i) => <option key={i} value={i + 1}>{i + 1}</option>)}
        </select>
      </label>
      {textOnly && <p className="flow-replace m-0 mb-2" data-flow-edit-text-required="">{t('flow-edit-text-required')}</p>}
      {commented && !agreed && (
        <p className="flow-replace m-0 mb-2" data-flow-edit-comments="">
          <Icon name="warn" className="size-4 flex-none text-needs-you" />
          <span className="flex-1">{t('flow-edit-comments')}</span>
          <Button size="sm" disabled={disabled} data-flow-edit-anyway="" onClick={() => setAgreed(true)}>{t('flow-edit-anyway')}</Button>
        </p>
      )}
      <div className="relative">
        <svg aria-hidden className="flow-edit__gutters" width={width + gl + gr} height={height} style={{ left: -gl }}>
          {arcs.map((a, idx) => {
            const y1 = ys[a.from], y2 = ys[a.to];
            if (y1 === undefined || y2 === undefined) return null;
            const left = a.side === 'left';
            const stepPx = left ? leftStep : rightStep;
            const x0 = left ? gl : gl + width;
            const x = left ? gl - stepPx * (a.lane + 1) : gl + width + stepPx * (a.lane + 1);
            const capY = capYs[idx] ?? (y1 + y2) / 2;
            const active = chosen === a.from || chosen === a.to;
            return (
              <g key={`${a.from}-${a.path}`} className={`flow-edit__arc${a.way ? ` flow-edit__arc--${a.way}` : ''}${a.path.includes('.') ? ' flow-edit__arc--out' : ''}${active ? ' is-active' : ''}`}
                data-flow-arc={`${a.from}:${a.path}:${a.to}`}>
                <path d={arcPath(x0, x, y1, y2)} />
                <path className="flow-edit__head-mark" d={arrowPath(x0, y1 === y2 ? y2 + 5 : y2, left)} />
                {a.cap !== undefined && <text x={x} y={capY} textAnchor="middle" dominantBaseline="middle" className="flow-edit__cap" data-flow-arc-cap={`${a.from}:${a.path}`}>{`×${a.cap}`}</text>}
              </g>
            );
          })}
        </svg>
        <ol ref={list} className="flow-steps flow-edit__list" data-flow-steps="">
          {flow.steps.map((step, i) => {
            const s = stepSentence(flow, i, bindings);
            const open = chosen === i;
            const matched = step.kind === 'take' && takeMatches ? takeMatches(step.column, step.label) : undefined;
            return (
              <li key={step.id} data-flow-step={step.id} ref={(el) => { if (el) rows.current.set(i, el); else rows.current.delete(i); }}
                className={`flow-step flow-edit__row${open ? ' is-chosen' : ''}${drag && 'row' in drag && drag.row === i ? ' is-dragged' : ''}${dropBefore === i ? ' is-drop-before' : ''}${dropAfter === i ? ' is-drop-after' : ''}${drag && 'end' in drag && drag.over === i ? ' is-drop-target' : ''}`}>
                <span aria-hidden className="flow-edit__grip" data-flow-edit-grip={i} title={t('flow-edit-drag')} {...rowGrip(i)}>
                  <Icon name="grip" className="size-3.5" />
                </span>
                <button type="button" className="flow-edit__head" aria-expanded={open} data-flow-edit-step={i}
                  ref={(el) => { if (el) heads.current.set(i, el); else heads.current.delete(i); }}
                  onClick={() => setChosen(open ? undefined : i)} onKeyDown={(e) => rowKey(e, i)}>
                  <span className="flow-step__n">{i + 1}</span>
                  <span className={`flow-step__kind flow-step__kind--${step.kind}`}><Icon name={STEP_ICON[step.kind]} className="size-3.5" /></span>
                  <span className="flow-step__text" dir="auto">
                    {s.text}{s.code !== undefined && <> <code className="flow-step__code">{s.code}</code></>}
                    {step.kind === 'take' && !step.label && <span className="flow-step__sub text-danger" data-flow-take-any-row="">{t('flow-take-any-warning', { column: column(step.column) })}</span>}
                    {(s.sub || matched !== undefined) && (
                      <span className="flow-step__sub">
                        {s.sub}
                        {matched !== undefined && <>
                          {s.sub ? ' · ' : ''}
                          <span data-flow-take-matches={matched}>{t('flow-take-matches', { count: matched })}</span>
                        </>}
                      </span>
                    )}
                    {s.arms && (
                      <span className="flow-step__arms">
                        <span className="flow-step__arm"><b className="flow-step__arm-word flow-step__arm-word--passed">{t('flow-arm-passed')}</b><span>{s.arms.passed}{s.arms.passedLoop && <span className="text-muted"> · {s.arms.passedLoop}</span>}</span></span>
                        <span className="flow-step__arm"><b className="flow-step__arm-word flow-step__arm-word--failed">{t('flow-arm-failed')}</b><span>{s.arms.failed}{s.arms.failedLoop && <span className="text-muted"> · {s.arms.failedLoop}</span>}</span></span>
                      </span>
                    )}
                    {s.then && i !== flow.steps.length - 1 && <span className="flow-step__sub">{s.then}</span>}
                  </span>
                  <Icon name="chevronDown" className={`size-3.5 flex-none text-muted transition-transform ${open ? 'rotate-180' : ''}`} />
                </button>
                {open && <StepDetails flow={flow} index={i} bindings={bindings} locked={locked} apply={apply} move={move} refused={refused} wayEnd={wayEnd} />}
              </li>
            );
          })}
        </ol>
      </div>
      {refused && chosen === undefined && <Refused flow={flow} error={refused} />}
    </div>
  );
}

/** Why the last change was not made, where the person made it: in the open step's details, else under the list. */
function Refused({ flow, error }: { flow: Flow; error: FlowError }) {
  return <p role="alert" className="flow-replace flow-edit__refused m-0" data-flow-edit-refused={error.code}>
    <Icon name="warn" className="size-4 flex-none text-danger" />{t('flow-edit-refused', { reason: refusalLine(error, flow) })}
  </p>;
}

/** The pointer handlers that drag a way's end onto a step. */
type WayEnd = (path: EdgePath) => Record<string, unknown>;

function StepDetails({ flow, index, bindings, locked, apply, move, refused, wayEnd }: {
  flow: Flow; index: number; bindings?: readonly FlowBinding[]; locked: boolean;
  apply: (e: Edited, choose?: number) => void; move: (from: number, to: number) => void; refused?: FlowError; wayEnd: WayEnd;
}) {
  const step = flow.steps[index]!;
  const set = (patch: Record<string, unknown>) => apply(setStep(flow, index, patch as Partial<FlowStep>));
  const ways: EdgePath[] = [];
  for (const key of edgeKeysOf(step)) {
    ways.push(key);
    const e = edgeAt(step, key);
    if (e && isBackEdge(flow, index, e)) ways.push(`${key}.exhausted`);
  }
  const addItems = ADDABLE.map((kind) => ({
    label: t(`flow-edit-kind-${kind}`), icon: STEP_ICON[kind],
    run: () => apply(insert(flow, index, step.kind === 'branch' ? 'if_true' : 'next', newStep(kind, flow)), index + 1),
  }));
  return (
    <div className="flow-edit__details" data-flow-edit-details={step.id}>
      <div className="flow-edit__fields empty:hidden"><StepFields flow={flow} step={step} bindings={bindings} locked={locked} set={set}
        refuse={(key) => apply({ ok: false, error: { code: 'invalid', at: step.id, key } })} /></div>
      {ways.map((path) => <Way key={path} flow={flow} index={index} bindings={bindings} path={path} locked={locked} apply={apply} end={wayEnd(path)} />)}
      {refused && <Refused flow={flow} error={refused} />}
      <div className="flow-edit__actions">
        <Button size="sm" variant="ghost" disabled={locked || index === 0} data-flow-edit-up="" onClick={() => move(index, index - 1)}>
          <Icon name="arrowUp" className="size-3.5" />{t('flow-edit-up')}
        </Button>
        <Button size="sm" variant="ghost" disabled={locked || index === flow.steps.length - 1} data-flow-edit-down="" onClick={() => move(index, index + 1)}>
          <Icon name="arrowUp" className="size-3.5 rotate-180" />{t('flow-edit-down')}
        </Button>
        <Menu label={t('flow-edit-add')} items={addItems} disabled={locked} align="start" className="kit-btn kit-btn--ghost kit-btn--sm">
          <Icon name="plus" className="size-3.5" />{t('flow-edit-add')}
        </Menu>
        <Button size="sm" variant="ghost" className="ms-auto" disabled={locked || flow.steps.length === 1} data-flow-edit-remove="" onClick={() => apply(remove(flow, index), Math.max(0, index - 1))}>
          <Icon name="trash" className="size-3.5" />{t('flow-edit-remove')}
        </Button>
      </div>
    </div>
  );
}

function Field({ label, wide, children }: { label: string; wide?: boolean; children: (id: string) => ReactNode }) {
  const id = useId();
  return <div className={`flow-edit__field${wide ? ' flow-edit__field--wide' : ''}`}><label htmlFor={id} className="text-xs text-muted">{label}</label>{children(id)}</div>;
}

/** A text the reading checks: sent when the person leaves the field or presses Enter, put back when refused. */
function TextField({ label, value, locked, mono, wide, onCommit, data }: {
  label: string; value: string; locked: boolean; mono?: boolean; wide?: boolean; onCommit: (v: string) => void; data: string;
}) {
  const [draft, setDraft] = useState<string>();
  const commit = () => { if (draft !== undefined && draft !== value) onCommit(draft); setDraft(undefined); };
  return <Field label={label} wide={wide}>{(id) => (
    <input id={id} dir="auto" value={draft ?? value} disabled={locked} data-flow-edit-field={data}
      className={`${FIELD_CLASS}${mono ? ' font-mono' : ''}`} onChange={(e) => setDraft(e.target.value)} onBlur={commit}
      onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing) { e.preventDefault(); commit(); } else if (e.key === 'Escape' && draft !== undefined) { e.stopPropagation(); setDraft(undefined); } }} />
  )}</Field>;
}

function Choice<V extends string>({ label, value, options, locked, onChange, data }: {
  label: string; value: V; options: readonly (readonly [V, string])[]; locked: boolean; onChange: (v: V) => void; data: string;
}) {
  return <Field label={label}>{(id) => (
    <select id={id} value={value} disabled={locked} data-flow-edit-field={data} className={FIELD_CLASS} onChange={(e) => onChange(e.target.value as V)}>
      {options.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
    </select>
  )}</Field>;
}

const column = (c: string) => t(`board-col-${c}`);

function StepFields({ flow, step, bindings, locked, set, refuse }: {
  flow: Flow; step: FlowStep; bindings?: readonly FlowBinding[]; locked: boolean; set: (patch: Record<string, unknown>) => void; refuse: (key: string) => void;
}) {
  const slots = flow.slots.map((s) => [s, slotWord(s, bindings)] as const);
  switch (step.kind) {
    case 'take':
      return <>
        <Choice label={t('flow-edit-column')} value={step.column} locked={locked} data="column" onChange={(c) => set({ column: c })}
          options={[['todo', column('todo')], ['blocked', column('blocked')]]} />
        <TextField label={t('flow-edit-label')} value={step.label ?? ''} locked={locked} data="label" onCommit={(v) => set({ label: v === '' ? undefined : v })} />
        {step.label
          ? <p className="flow-edit__hint m-0 text-caption text-muted" data-flow-take-hint="">{t('flow-edit-label-hint', { column: column(step.column) })}</p>
          : <p className="flow-edit__hint m-0 text-caption text-danger" data-flow-take-any="">{t('flow-take-any-warning', { column: column(step.column) })}</p>}
      </>;
    case 'give':
      return <Choice label={t('flow-edit-slot')} value={step.slot} locked={locked} data="slot" onChange={(slot) => set({ slot })} options={slots} />;
    case 'wait':
      return <>
        <Choice label={t('flow-edit-wait-for')} value={step.on} locked={locked} data="for" onChange={(on) => set({ on })}
          options={[['reported', t('flow-edit-wait-reported')], ['given_back', t('flow-edit-wait-given-back')], ['review_decided', t('flow-edit-wait-review-decided')]]} />
      </>;
    case 'check':
      return <>
        <TextField label={t('flow-edit-command')} value={commandLine(step.argv)} locked={locked} mono data="argv" onCommit={(v) => { const argv = commandWords(v); if (argv === null) refuse('argv'); else set({ argv }); }} />
        <TextField label={t('flow-edit-dir')} value={step.dir} locked={locked} mono data="dir" onCommit={(v) => set({ dir: v.trim() === '' ? undefined : v })} />
        <TextField label={t('flow-edit-timeout')} value={String(step.timeoutS)} locked={locked} data="timeout_s" onCommit={(v) => { const n = wholeNumber(v); if (n === null) refuse('timeout_s'); else set({ timeoutS: n }); }} />
        {(step.env.length > 0 || step.metric) && <p className="m-0 text-caption text-muted">{t('flow-edit-more-in-text')}</p>}
      </>;
    case 'branch':
      return null;
    case 'move':
      return <Choice label={t('flow-edit-column')} value={step.column} locked={locked} data="column" onChange={(c) => set({ column: c })}
        options={[['todo', column('todo')], ['doing', column('doing')], ['blocked', t('flow-step-set-aside')]]} />;
    case 'message': {
      const to = 'leader' in step.to ? 'leader' : 'person' in step.to ? 'person' : `slot:${step.to.slot}`;
      return <>
        <Choice label={t('flow-edit-to')} value={to} locked={locked} data="to"
          onChange={(v) => set({ to: v === 'leader' ? { leader: true } : v === 'person' ? { person: true } : { slot: v.slice(5) } })}
          options={[['leader', t('flow-edit-to-leader')], ['person', t('flow-edit-to-person')], ...slots.map(([s, w]) => [`slot:${s}`, w] as const)]} />
        <TextField label={t('flow-edit-text')} value={step.text} locked={locked} data="text" onCommit={(v) => set({ text: v === '' ? undefined : v })} />
      </>;
    }
    case 'ask':
      // A machine does not take a "Go on?" question yet (flows.md, "A machine's part"): it is not offered, only kept or turned into a Review.
      return step.on === 'go_on' ? <>
        <Choice label={t('flow-edit-ask-for')} value={step.on} locked={locked} data="for" onChange={(on) => set({ on, text: undefined })}
          options={[['review', t('flow-edit-ask-review')], ['go_on', t('flow-edit-ask-go-on')]]} />
        <TextField label={t('flow-edit-text')} value={step.text ?? ''} locked={locked} data="text" onCommit={(v) => set({ text: v === '' ? undefined : v })} />
      </> : null;
  }
}

/** A wait's time limit goes with its `timeout` way (the reading needs both or neither): `flow` with that step's `seconds` set or gone,
 *  not yet read again, for the one change that also sets or removes the way. */
function withSeconds(flow: Flow, index: number, seconds: number | undefined): Flow {
  const steps = flow.steps.map((s, i) => {
    if (i !== index || s.kind !== 'wait') return s;
    const { seconds: _gone, ...rest } = s;
    return (seconds === undefined ? rest : { ...rest, seconds }) as FlowStep;
  });
  return { ...flow, steps };
}

/** A new time limit's seconds: ten minutes, as a check's. */
const NEW_WAIT_SECONDS = 600;

/** One way of a step: where it goes, and for a loop its cap, note and way out. */
function Way({ flow, index, bindings, path, locked, apply, end }: {
  flow: Flow; index: number; bindings?: readonly FlowBinding[]; path: EdgePath; locked: boolean; apply: (e: Edited) => void; end: Record<string, unknown>;
}) {
  const step = flow.steps[index]!;
  const edge: FlowEdge | undefined = edgeAt(step, path);
  const exhausted = path.endsWith('.exhausted');
  const optional = exhausted || path === 'given_back' || path === 'timeout' || path === 'returned';
  const back = edge !== undefined && !exhausted && isBackEdge(flow, index, edge);
  const name = (i: number) => {
    const s = stepSentence(flow, i, bindings);
    const text = s.code === undefined ? s.text : `${s.text} ${s.code}`;
    return `${i + 1} · ${text.length > 48 ? `${text.slice(0, 47)}…` : text}`;
  };
  const none = exhausted || (path === 'given_back' && step.kind === 'wait' && step.on === 'reported')
    ? t('flow-edge-exhausted-default')
    : path === 'returned' && step.kind === 'ask'
      ? t('flow-edge-run-ends')
      : t('flow-edit-way-none');
  return (
    <div className={`flow-edit__way${exhausted ? ' flow-edit__way--out' : ''}`} data-flow-edit-way={path}>
      <Field label={wayLabel(step, path)}>{(id) => (
        <span className="flex min-w-0 items-center gap-1.5">
        <span aria-hidden className="flow-edit__end" data-flow-edit-end={path} title={t('flow-edit-drag-end')} {...end} />
        <select id={id} value={edge ? String(edge.to) : ''} disabled={locked} data-flow-edit-goes="" className={`${FIELD_CLASS} flex-1`}
          onChange={(e) => {
            const to = e.target.value === '' ? undefined : Number(e.target.value);
            // A wait's time limit comes and goes with its way.
            const base = path === 'timeout' && step.kind === 'wait' ? withSeconds(flow, index, to === undefined ? undefined : step.seconds ?? NEW_WAIT_SECONDS) : flow;
            apply(connect(base, index, path, to));
          }}>
          {optional && <option value="">{none}</option>}
          {flow.steps.map((_, i) => <option key={i} value={i}>{name(i)}</option>)}
        </select>
        </span>
      )}</Field>
      {path === 'timeout' && step.kind === 'wait' && step.seconds !== undefined && (
        <TextField label={t('flow-edit-seconds')} value={String(step.seconds)} locked={locked} data="seconds"
          onCommit={(v) => {
            const n = wholeNumber(v);
            apply(n === null ? { ok: false, error: { code: 'invalid', at: step.id, key: 'seconds' } } : setStep(flow, index, { seconds: n } as Partial<FlowStep>));
          }} />
      )}
      {back && edge && <>
        <Field label={t('flow-edit-max')}>{(id) => (
          <select id={id} value={loopMax(edge)} disabled={locked} data-flow-edit-max="" className={FIELD_CLASS}
            onChange={(e) => apply(setEdge(flow, index, path, { max: Number(e.target.value) }))}>
            {Array.from({ length: MAX_LOOP }, (_, n) => n + 1).map((n) => <option key={n} value={n}>{t('flow-edit-times', { count: n })}</option>)}
          </select>
        )}</Field>
      </>}
      {edge && (back || edge.note !== undefined) && (
        <TextField wide label={t('flow-edit-note')} value={edge.note ?? ''} locked={locked} data="note" onCommit={(v) => apply(setEdge(flow, index, path, { note: v === '' ? undefined : v }))} />
      )}
      {edge && step.kind === 'branch' && !exhausted && (
        <label className="flow-edit__field--wide flex min-h-9 items-center gap-2 text-sm pointer-coarse:min-h-11">
          <input type="checkbox" checked={!!edge.tail} disabled={locked} data-flow-edit-tail="" onChange={(e) => apply(setEdge(flow, index, path, { tail: e.target.checked }))} />
          {t('flow-edit-tail')}
        </label>
      )}
    </div>
  );
}
