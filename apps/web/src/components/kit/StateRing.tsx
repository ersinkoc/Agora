import { useEffect, useRef, type ReactNode } from 'react';
import { play } from './motion';
import type { UiState } from '../../model';
import { stateTone } from './Pill';

// an agent's state as a ring around its avatar, in the state's kit colour (Pill.tsx's one table) and its own shape:
// working a long turning arc with a fading tail (the maintainer's choice, t-13513; there is no share of work to fill it with), needs you a notched ring with a gentle pulse, finished a whole
// ring, failed a heavy one, idle the lower half, unknown a dashed one. Decoration only: the state's word is written beside it by whoever
// draws it. Motion is CSS on transform and opacity alone, and none with reduced motion (app.css `.state-ring`), except the finished
// settle: when an agent the person is looking at finishes, its ring fills once (the one stroke the ADR-0024 Amendment B allows).
// t-13513: it goes round the logo at every size, and a working agent that has been quiet for a while (net/agentLife.ts) has a still, broken
// ring: nothing turns that shows no sign of work. An agent whose machine is away has a dashed one, one that was stopped none.
// `size`: s around an 18 px logo (rows, tabs), m around a 28 px one (tiles, the phone), l around a 36 px one. The ring lies outside the
// logo and takes no room of its own above and below, so a row keeps its height.
const R = 14.8;
const C = 2 * Math.PI * R;

export type RingShape = UiState | 'quiet' | 'failed' | 'away' | 'stopped';
const TONE_OF: Record<Exclude<RingShape, UiState>, UiState | 'danger'> = { quiet: 'working', failed: 'danger', away: 'unknown', stopped: 'idle' };
const DASH: Partial<Record<RingShape, string>> = {
  idle: `${C * 0.5} ${C}`, quiet: `${C * 0.09} ${C * 0.0767}`, 'needs-you': `${C * 0.78} ${C}`, unknown: '3 3.28', away: '3 3.28',
};

// Where a line begins, as a turn of the circle itself: a CSS transform on a still ring would make the browser draw it as a picture of its own,
// at a half pixel now and then. Needs you leaves its gap at the top right, round the amber dot the logo wears there.
const TURN = (shape: RingShape) => `rotate(${shape === 'idle' ? 0 : shape === 'needs-you' ? -5.4 : -90} 16 16)`;

export function StateRing({ shape, size = 'm', title, children }: { shape: RingShape; size?: 's' | 'm' | 'l'; title?: string; children: ReactNode }) {
  const tone = shape in TONE_OF ? TONE_OF[shape as keyof typeof TONE_OF] : (shape as UiState);
  const arc = useRef<SVGCircleElement | null>(null);
  const was = useRef(shape);
  useEffect(() => {
    const before = was.current;
    was.current = shape;
    if (shape !== 'finished' || before === 'finished' || !arc.current) return;
    void play(arc.current, [{ strokeDasharray: `${C} ${C}`, strokeDashoffset: `${C}` }, { strokeDasharray: `${C} ${C}`, strokeDashoffset: '0' }], 'duration-enter', 'ease-out');
  }, [shape]);
  return (
    <span className={`state-ring kit-tone-${tone === 'danger' ? tone : stateTone(tone)}${size === 'm' ? '' : ` state-ring--${size}`}`} data-ring={shape} title={title}>
      {shape === 'working' ? <span className="state-ring__line state-ring__tail" aria-hidden /> : shape !== 'stopped' && <svg className="state-ring__line" viewBox="0 0 32 32" aria-hidden>
        <circle ref={arc} className="state-ring__arc" cx="16" cy="16" r={R} transform={TURN(shape)} strokeDasharray={DASH[shape]} />
      </svg>}
      {children}
    </span>
  );
}
