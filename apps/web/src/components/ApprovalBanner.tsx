import { onRequestRemoval } from './conversationFocus';
import { useLayoutEffect, useEffect, useRef, type RefObject } from 'react';
import { pinnedOnScreen } from '../net/pinnedOnScreen';
import type { ApprovalModel } from '../net/view';
import { PlainRequest, useOwnGuard, type RequestAgent } from './ApprovalCard';
import { ReviewableRequest } from './ReviewRequest';
import type { StartChoice } from './StartApproval';
import type { AnswerGuard, AnswerResult } from './useAnswerGuard';

/** At least this share of a pinned request must be in view for it to count as on screen… */
const SEEN = 0.5;
/** …or this much of its height (px): enough for its title and Deny/Allow, for a request taller than its pane (Full request unfolded). */
const SEEN_PX = 120;

/**
 * t-11727 (F14): while a pinned request is in view (not in a hidden tab, not scrolled out of its column or off the page) it is on the
 * list of `pinnedOnScreen`, so the floating "Needs you" card does not open over the chat for it. Where the browser cannot tell
 * (no IntersectionObserver) a drawn request counts as seen.
 */
function usePinnedOnScreen(box: RefObject<HTMLElement | null>, key: string, on: boolean) {
  useEffect(() => {
    const el = box.current;
    if (!on || !el) return;
    let release: (() => void) | undefined;
    const seen = (yes: boolean) => {
      if (yes && !release) release = pinnedOnScreen.show(key);
      else if (!yes && release) { release(); release = undefined; }
    };
    if (typeof IntersectionObserver === 'undefined') { seen(true); return () => seen(false); }
    const watch = new IntersectionObserver((entries) => {
      const last = entries[entries.length - 1];
      if (last) seen(last.isIntersecting && (last.intersectionRatio >= SEEN || last.intersectionRect.height >= SEEN_PX));
    }, { threshold: [0, 0.1, 0.2, 0.3, 0.4, SEEN, 1] });
    watch.observe(el);
    return () => { watch.disconnect(); seen(false); };
  }, [box, key, on]);
}

// What one agent waits on, in its pane: above the terminal, or (`pinned`) above a chat's composer. The same request card as the side
// panel's (redesign PR 4), which a pane narrower than 360 px draws in the row density with the buttons under the text. `guard` is the
// surface's (one dwell for every card it draws, T44); a banner drawn alone has its own. Every answer but a switch's goes through it.
export function ApprovalBanner({ approval: x, agent, guard, onResolve, pinned }: {
  approval: ApprovalModel;
  agent?: RequestAgent;
  guard?: AnswerGuard;
  onResolve?: (approval: ApprovalModel, approved: boolean, choice?: StartChoice, always?: boolean) => AnswerResult;
  pinned?: boolean;
}) {
  const own = useOwnGuard(x, agent);
  const box = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const request = box.current;
    if (request) return () => onRequestRemoval(request);
  }, [pinned]);
  usePinnedOnScreen(box, x.id, !!pinned);
  const g = guard ?? own;
  const send = (go: () => AnswerResult) => g.answer(x.id, go);
  // ADR-0057 and ADR-0090 Amendment A (redesign PR 5): a start, or a switch to act without asking, is a short card with Review, which
  // shows the whole request (read-only where it cannot be answered). A switch keeps its own guards (its Allow dwell and one-click lock,
  // and Deny always available: main-window.md), not the surface's.
  const card = x.start || x.skip || x.skipUnknown
    ? <ReviewableRequest approval={x} agent={agent} guard={g} alert narrowable onResolve={onResolve ? (ok, choice) => onResolve(x, ok, choice) : undefined} />
    : <PlainRequest approval={x} density="card" surface="banner" agent={agent} alert narrowable guard={g}
    onAnswer={onResolve ? (ok, always) => send(() => (always ? onResolve(x, true, undefined, true) : onResolve(x, ok))) : undefined} />;
  // Above a terminal it sits in the pane with a margin of its own; above a composer the composer's column holds it.
  return pinned ? <div ref={box} tabIndex={-1} data-pinned-request={x.id}>{card}</div> : <div className="px-2 pt-2 empty:hidden">{card}</div>;
}

// Every banner one surface draws (a pane, the full-size screen), under that surface's guard.
export function ApprovalBanners({ approvals, agent, guard, onResolve, pinned }: {
  approvals: readonly ApprovalModel[];
  agent?: RequestAgent;
  guard: AnswerGuard;
  onResolve?: (approval: ApprovalModel, approved: boolean, choice?: StartChoice, always?: boolean) => AnswerResult;
  pinned?: boolean;
}) {
  return <>{approvals.map((x) => <ApprovalBanner key={x.id} approval={x} agent={agent} guard={guard} onResolve={onResolve} pinned={pinned} />)}</>;
}
