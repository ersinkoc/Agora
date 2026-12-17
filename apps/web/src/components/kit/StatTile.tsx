import { useEffect, useRef, type ReactNode } from 'react';
import { play } from './motion';
import type { Tone } from './Pill';

// A count with its name: a big number and a label with its mark. Only a count that asks for you is tinted (`tone`, used for Needs you),
// and only while it is above zero; a zero is quieter (muted number, still readable). With `onPress` it is a filter button (aria-pressed);
// `title` says what pressing it does. A number that changes settles in from above (the count tick, ADR-0024 Amendment B); the first one
// does not move.
export function StatTile({ value, label, mark, tone, pressed, onPress, title }: {
  value: number | string; label: ReactNode; mark?: ReactNode; tone?: Tone; pressed?: boolean; onPress?: () => void; title?: string;
}) {
  const zero = value === 0;
  const n = useRef<HTMLSpanElement | null>(null);
  const was = useRef(value);
  useEffect(() => {
    if (was.current === value) return;
    was.current = value;
    if (n.current) void play(n.current, [{ transform: 'translateY(-35%)', opacity: 0 }, { transform: 'none', opacity: 1 }], 'duration-3', 'ease-spring');
  }, [value]);
  const cls = ['kit-stat', tone && !zero && `kit-stat--tinted kit-tone-${tone}`, zero && 'kit-stat--zero'].filter(Boolean).join(' ');
  const body = <><span ref={n} className="kit-stat__n">{value}</span><span className="kit-stat__label">{mark}{label}</span></>;
  if (onPress) return <button type="button" className={cls} aria-pressed={!!pressed} title={title} onClick={onPress}>{body}</button>;
  return <div className={cls}>{body}</div>;
}
