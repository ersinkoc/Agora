// t-11010: the flows Set up a flow offers to start from, as cards: each with its name, one line on what it does and a small drawing of
// its steps (each step's kind icon, in the file's order; a loop back drawn at the end). One choice of a few, so a radio group, as the
// segmented control is: one tab stop, the arrow keys move and choose, Home and End go to the ends.
import { useRef, type KeyboardEvent } from 'react';
import { Icon } from '../components/Icon';
import { t } from '../i18n';
import { STEP_ICON } from './FlowSteps';
import { readFlow } from './flowRead';
import { FLOW_TEMPLATES, type FlowTemplate } from './flowTemplate';
import type { FlowStepKind } from './flow';

const enc = new TextEncoder();
const shapes = new Map<string, { kinds: FlowStepKind[]; loops: boolean } | null>();

/** The kinds of a template's steps, read once; null if the window's reading refuses it (the tests keep that from happening). */
function shape(template: FlowTemplate) {
  if (!shapes.has(template.name)) {
    const r = readFlow(enc.encode(template.text));
    shapes.set(template.name, r.ok ? { kinds: r.flow.steps.map((s) => s.kind), loops: r.flow.steps.some((s, i) => 'next' in s && s.next.to <= i) } : null);
  }
  return shapes.get(template.name) ?? null;
}

export function FlowTemplates({ templates = FLOW_TEMPLATES, chosen, onChoose, disabled }: {
  templates?: readonly FlowTemplate[];
  /** The template the dialog started from, or none (pasted or a flow already set up). */
  chosen?: string;
  onChoose: (template: FlowTemplate) => void;
  disabled?: boolean;
}) {
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  const at = templates.findIndex((x) => x.name === chosen);
  const move = (to: number) => {
    const n = (to + templates.length) % templates.length;
    const template = templates[n];
    if (!template) return;
    onChoose(template);
    refs.current[n]?.focus();
  };
  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    if (disabled) return;
    const rtl = getComputedStyle(e.currentTarget).direction === 'rtl';
    const step = { ArrowRight: rtl ? -1 : 1, ArrowLeft: rtl ? 1 : -1, ArrowDown: 1, ArrowUp: -1 }[e.key];
    const from = Math.max(0, at);
    if (step !== undefined) move(from + step);
    else if (e.key === 'Home') move(0);
    else if (e.key === 'End') move(templates.length - 1);
    else return;
    e.preventDefault();
  };
  return (
    <div role="radiogroup" aria-label={t('flow-templates-title')} aria-disabled={disabled || undefined} className="flow-templates"
      data-flow-templates="" onKeyDown={onKey}>
      {templates.map((template, i) => {
        const s = shape(template);
        const on = i === at;
        return (
          <button key={template.name} ref={(el) => { refs.current[i] = el; }} type="button" role="radio" aria-checked={on}
            tabIndex={on || (at < 0 && i === 0) ? 0 : -1} disabled={disabled} className="flow-template" data-flow-template={template.name}
            onClick={() => onChoose(template)}>
            <span className="flow-template__name">{t(`flow-template-${template.name}`)}</span>
            <span className="flow-template__about">{t(`flow-template-${template.name}-about`)}</span>
            {s && (
              <span aria-hidden className="flow-template__steps">
                {s.kinds.map((kind, k) => (
                  <span key={k} className={`flow-template__step flow-step__kind--${kind}`}><Icon name={STEP_ICON[kind]} className="size-3" /></span>
                ))}
                {s.loops && <span className="flow-template__step flow-template__again"><Icon name="wentBack" className="size-3" /></span>}
              </span>
            )}
          </button>
        );
      })}
    </div>
  );
}
