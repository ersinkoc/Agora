import type { ReactNode } from 'react';
import { t } from '../../i18n';
import type { UiState } from '../../model';
import { Mark } from '../StateBadge';

// A tone is a colour, its soft tint and its hairline (app.css `.kit-tone-*`). One meaning per colour (ADR-0102): amber is only "needs you",
// red only danger, the accent is the brand and selection, green is finished, blue is working; plain is a neutral fact.
export type Tone = 'accent' | 'working' | 'needs' | 'finished' | 'danger' | 'idle' | 'plain';

export function Pill({ tone = 'plain', icon, children }: { tone?: Tone; icon?: ReactNode; children: ReactNode }) {
  return <span className={`kit-pill kit-tone-${tone}`}>{icon}{children}</span>;
}

// The one table from an agent's state to its tone: every pill, mark and count of a state takes its colour here, so amber follows Needs you
// and nothing else (the amber test counts this table, amberOnlyNeedsYou.test.ts).
const STATE_TONE: Record<UiState, Tone> = { working: 'working', 'needs-you': 'needs', finished: 'finished', idle: 'idle', unknown: 'plain' };
export const stateTone = (state: UiState): Tone => STATE_TONE[state];

// An agent's state as a pill: colour, shape and word, never colour alone. Failed is red with a cross in a ring (ADR-0102). Only the two
// states that ask something of the person, Needs you and Failed, are filled; the others are their mark and coloured word without a fill
// (ADR-0024 Amendment B), so a page of tiles is not a page of coloured pills and the one that needs you stands out.
// `ringed`: the agent's avatar beside it already draws the state's shape in its ring (StateRing), so a quiet state's pill is its word
// alone; Needs you and Failed keep their mark (ADR-0102's cross).
export function StatusPill({ state, failed, label, ringed }: { state: UiState; failed?: boolean; label?: string; ringed?: boolean }) {
  const filled = failed || state === 'needs-you';
  return (
    <span className={`kit-pill kit-tone-${failed ? 'danger' : stateTone(state)}${filled ? '' : ' kit-pill--bare'}`}>
      {(filled || !ringed) && <Mark state={state} failed={failed} />}
      {label ?? t(failed ? 'fleet-failed' : `state-${state}`)}
    </span>
  );
}

// The state's shape alone, in its kit colour (failed in red), for dense rows and counts; its word stays for screen readers.
// `label`: words of its own for the shape (an agent stopped with its machine is drawn idle and says so, not "Idle").
export function StatusMark({ state, failed, label }: { state: UiState; failed?: boolean; label?: string }) {
  const words = label ?? t(failed ? 'fleet-failed' : `state-${state}`);
  return (
    <span className={`kit-mark kit-tone-${failed ? 'danger' : stateTone(state)}`} title={words}>
      <Mark state={state} failed={failed} />
      <span className="sr-only">{words}</span>
    </span>
  );
}

// A neutral fact (an OS, a version, a branch, a count): grey, never a state colour. `mono` for versions, ids and branches.
export function Tag({ mono, children }: { mono?: boolean; children: ReactNode }) {
  return <span className={`kit-tag${mono ? ' kit-tag--mono' : ''}`}>{children}</span>;
}
