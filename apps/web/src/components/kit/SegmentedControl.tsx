import { useLayoutEffect, useRef, type KeyboardEvent, type ReactNode } from 'react';
import { slideMark } from './motion';

// One choice out of a few, all visible (Group by, a theme, a view): a radio group. One tab stop; the arrow keys move and choose (mirrored in
// a right-to-left page), Home and End go to the ends. The chosen item is a raised thumb with ink text. `risk`: the chosen item lets an agent
// act without asking, so the control and its thumb are red (ADR-0102); the screen that uses it keeps its own confirm step. When the choice
// changes, the thumb slides from the old item to the new one (the selection slide, ADR-0024 Amendment B): a ghost of it is drawn over the
// new item and moved there from the old one's place, and the item's own thumb shows again when it lands. Nothing slides without motion.
export interface Segment<T extends string> { value: T; label: ReactNode; icon?: ReactNode; title?: string }

// `variant="chips"` (ADR-0024 Amendment C, rule 2): the same one choice drawn as the filter chips above a list (All · Active · Mine), round
// and apart, the chosen one on the accent tint; the keys and the slide are the same.
export function SegmentedControl<T extends string>({ items, value, onChange, label, labelledBy, describedBy, risk, disabled, variant }: {
  items: readonly Segment<T>[]; value: T; onChange: (value: T) => void; label?: string; labelledBy?: string; describedBy?: string; risk?: boolean; disabled?: boolean;
  variant?: 'chips';
}) {
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  const group = useRef<HTMLDivElement | null>(null);
  const at = Math.max(0, items.findIndex((i) => i.value === value));
  const was = useRef(at);
  useLayoutEffect(() => {
    const from = refs.current[was.current];
    const to = refs.current[at];
    const box = group.current;
    was.current = at;
    if (from && to && box) slideMark(box, from, to, 'kit-seg__ghost');
  }, [at]);
  const move = (to: number) => {
    const n = (to + items.length) % items.length;
    const item = items[n];
    if (!item) return;
    onChange(item.value);
    refs.current[n]?.focus();
  };
  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    if (disabled) return;
    const rtl = getComputedStyle(e.currentTarget).direction === 'rtl';
    const step = { ArrowRight: rtl ? -1 : 1, ArrowLeft: rtl ? 1 : -1, ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step !== undefined) move(at + step);
    else if (e.key === 'Home') move(0);
    else if (e.key === 'End') move(items.length - 1);
    else return;
    e.preventDefault();
  };
  return (
    <div ref={group} role="radiogroup" aria-label={label} aria-labelledby={labelledBy} aria-describedby={describedBy} aria-disabled={disabled || undefined}
      className={`kit-seg${risk ? ' kit-seg--risk' : ''}${variant === 'chips' ? ' kit-seg--chips' : ''}`} onKeyDown={onKey}>
      {items.map((it, i) => (
        <button key={it.value} ref={(el) => { refs.current[i] = el; }} type="button" role="radio" aria-checked={i === at} tabIndex={i === at ? 0 : -1}
          title={it.title} disabled={disabled} className="kit-seg__item" onClick={() => onChange(it.value)}>
          {/* The label truncates in its own box: text directly in the flex item would be centred and cut at both ends, without the
              ellipsis, when the item is narrower than its words (a 300 px window). */}
          {it.icon}<span className="min-w-0 truncate">{it.label}</span>
        </button>
      ))}
    </div>
  );
}
