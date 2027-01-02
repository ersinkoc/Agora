import { t } from '../i18n';
import { endedWithError, type UiState } from '../model';
import { ago } from '../net/time';

// Shape per state (visual-language.md): filled dot, ring with notch, check, hollow dot, dashed ring.
export function Mark({ state, failed }: { state: UiState; failed?: boolean }) {
  const common = { className: 'state__mark', viewBox: '0 0 12 12', 'aria-hidden': true } as const;
  // Ended with an error: a cross in a ring, in the neutral text colour (shape and words say it, no state colour is borrowed).
  if (failed) return <svg {...common}><circle cx="6" cy="6" r="5" fill="none" stroke="currentColor" strokeWidth="1.2" /><path d="M4 4l4 4M8 4l-4 4" stroke="currentColor" strokeWidth="1.4" /></svg>;
  switch (state) {
    case 'working':
      return <svg {...common}><circle cx="6" cy="6" r="5" fill="currentColor" /></svg>;
    case 'needs-you':
      return (
        <svg {...common}>
          <circle cx="6" cy="6" r="4.2" fill="none" stroke="currentColor" strokeWidth="1.8" strokeDasharray="22 4" />
          <path d="M6 0.5v3" stroke="currentColor" strokeWidth="1.8" />
        </svg>
      );
    case 'finished':
      return <svg {...common}><path d="M2 6.5l2.5 2.5L10 3" fill="none" stroke="currentColor" strokeWidth="1.8" /></svg>;
    case 'idle':
      return <svg {...common}><circle cx="6" cy="6" r="4.2" fill="none" stroke="currentColor" strokeWidth="1.6" /></svg>;
    default:
      return <svg {...common}><circle cx="6" cy="6" r="4.2" fill="none" stroke="currentColor" strokeWidth="1.6" strokeDasharray="2.5 2" /></svg>;
  }
}

/** How an agent's state is drawn: an agent stopped with its machine did not finish, so it is the neutral idle shape with its own words
 *  ("Stopped with its machine"; `short`, "Stopped", for a pill on a narrow tile), never the Finished check (real-machine run 2026-12-03,
 *  RM-20). One whose process outlived its machine's Agora is "Still running", in the unknown shape: nobody sees what it does. `word` and `short` are undefined otherwise. */
export function shownState(a: { state: UiState; closed?: boolean; interrupted?: { stillRunning?: boolean }; paused?: boolean; exitCode?: number; away?: boolean; background?: true }, machine?: AwayMachine, now = Date.now()): { state: UiState; word?: string; short?: string; background?: true } {
  // ADR-0210: an agent a pause stopped waits for the restart; it did not finish either.
  if (a.closed && a.paused) return { state: 'idle', word: t('pause-row-paused') };
  if (a.closed && a.interrupted?.stillRunning && !endedWithError(a)) { const word = t('interrupted-running'); return { state: 'unknown', word, short: word }; }
  if (a.closed && a.interrupted && !endedWithError(a)) return { state: 'idle', word: t('interrupted-state'), short: t('interrupted-section-short') };
  // t-10753: the agent view of a running agent whose machine is not connected says so ("Machine away", and when it last reported in the
  // longer word), the unknown shape, never its last known state as if it were now ("Idle"). Callers pass `machine` only while the window
  // itself is connected (an offline window dims everything as last known instead).
  // F518535: an agent of a list knows it by itself (`away`), so a row, a card and a tile say it too; there without when.
  if (!a.closed && (machine ? !machine.online : a.away)) {
    const away = t('agent-machine-away');
    return { state: 'unknown', word: machine?.lastSeenMs ? t('agent-machine-away-seen', { when: ago(machine.lastSeenMs, now) }) : away, short: away };
  }
  // t-19505: its turn is over, what it started is not. The mark and the colour stay Idle's.
  if (a.background && a.state === 'idle') return { state: 'idle', word: t('state-idle-background'), short: t('state-idle-background-short'), background: true };
  return { state: a.state };
}

/** What `shownState` reads of an agent's machine. */
export interface AwayMachine { online: boolean; lastSeenMs?: number }

const stateClass = (state: UiState, failed?: boolean) => `state state--${failed ? 'failed' : state}`;
const stateWord = (state: UiState, failed?: boolean) => t(failed ? 'state-failed' : `state-${state}`);

// `word`: a shorter name for the state where the full one does not fit (the counts of the fleet console say "Failed").
export function StateBadge({ state, failed, word }: { state: UiState; failed?: boolean; word?: string }) {
  return (
    <span className={stateClass(state, failed)}>
      <Mark state={state} failed={failed} />
      {word ?? stateWord(state, failed)}
    </span>
  );
}

// The shape alone, for dense rows and tabs; the state's name stays available to screen readers.
export function StateMark({ state, failed }: { state: UiState; failed?: boolean }) {
  return (
    <span className={stateClass(state, failed)} title={stateWord(state, failed)}>
      <Mark state={state} failed={failed} />
      <span className="sr-only">{stateWord(state, failed)}</span>
    </span>
  );
}
