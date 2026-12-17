import { useEffect, useRef, type ReactNode } from 'react';
import { play } from './motion';
import type { UiState } from '../../model';
import { stateTone } from './Pill';

// an agent's state as a ring around its avatar, in the state's kit colour (Pill.tsx's one table) and its own shape:
// working a turning arc (there is no share of work to fill it with), needs you a notched ring with a gentle pulse, finished a whole
// ring, failed a heavy one, idle a thin one, unknown a dashed one. Decoration only: the state's word is written beside it by whoever
// draws it. Motion is CSS on transform and opacity alone, and none with reduced motion (app.css `.state-ring`), except the finished
// settle: when an agent the person is looking at finishes, its ring fills once (the one stroke the ADR-0024 Amendment B allows).
// `size`: m around a 28 px avatar (the pane's head card, rows), l around a 36 px one (tiles).
const R = 14;
const C = 2 * Math.PI * R;

export function StateRing({ state, failed, size = 'm', children }: { state: UiState; failed?: boolean; size?: 'm' | 'l'; children: ReactNode }) {
  const shape = failed ? 'failed' : state;
  const arc = useRef<SVGCircleElement | null>(null);
  const was = useRef(shape);
  useEffect(() => {
    const before = was.current;
    was.current = shape;
    if (shape !== 'finished' || before === 'finished' || !arc.current) return;
    void play(arc.current, [{ strokeDasharray: `${C} ${C}`, strokeDashoffset: `${C}` }, { strokeDasharray: `${C} ${C}`, strokeDashoffset: '0' }], 'duration-enter', 'ease-out');
  }, [shape]);
  const dash = { working: `${C * 0.28} ${C}`, 'needs-you': `${C * 0.86} ${C}`, unknown: '3 3.28' }[shape as string];
  return (
    <span className={`state-ring kit-tone-${failed ? 'danger' : stateTone(state)}${size === 'l' ? ' state-ring--l' : ''}`} data-ring={shape}>
      <svg className="state-ring__line" viewBox="0 0 32 32" aria-hidden>
        {shape === 'working' && <circle className="state-ring__track" cx="16" cy="16" r={R} />}
        <circle ref={arc} className="state-ring__arc" cx="16" cy="16" r={R} strokeDasharray={dash} />
      </svg>
      {children}
    </span>
  );
}
