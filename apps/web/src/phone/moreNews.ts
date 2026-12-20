// t-11886 (t-11453, agent-272's read): what the phone's More has that is new, for its ⋯ link wherever a phone screen draws it (Home,
// Agents, a place's header, a page's bar) and for More itself. The window's More ⋯ says the same (components/Console.tsx, TopMore): a
// preview suggestion the Preview pane has not shown, and an address an agent asked to open (ADR-0196 (C)) that More has not listed. The
// app publishes the offers and the preview's state here; seeing More lists the offers waiting then, so the dot goes out and the rows
// stay while they live. The phone counts what its own More listed: the window's More keeps its own list.
import { useMemo, useSyncExternalStore } from 'react';
import { waitingElsewhere, type OpenUrlOffer } from '../net/openUrl';

interface MoreNewsState { offers: readonly OpenUrlOffer[]; previewUnseen: boolean; listed: ReadonlySet<string> }

const NONE: ReadonlySet<string> = new Set();
let state: MoreNewsState = { offers: [], previewUnseen: false, listed: NONE };
const listeners = new Set<() => void>();
const emit = () => { for (const f of listeners) f(); };
const subscribe = (f: () => void) => { listeners.add(f); return () => { listeners.delete(f); }; };
const snapshot = () => state;

const offerKey = (o: Pick<OpenUrlOffer, 'agentId' | 'offerId'>) => `${o.agentId}\n${o.offerId}`;
// No agent is drawn where the phone shows its ⋯ or More: an agent's own screen has neither.
const NOT_DRAWN: ReadonlySet<string> = new Set();

/** The app's offers and whether the preview has an unseen suggestion; a call with the same values changes nothing. */
export function publishMoreNews(offers: readonly OpenUrlOffer[], previewUnseen: boolean): void {
  if (offers === state.offers && previewUnseen === state.previewUnseen) return;
  state = { ...state, offers, previewUnseen };
  emit();
}

/** More was seen: every offer waiting now is listed. */
export function markOffersListed(): void {
  const keys = waitingElsewhere(state.offers, NOT_DRAWN).map(offerKey);
  if (keys.every((k) => state.listed.has(k))) return;
  state = { ...state, listed: new Set(keys) };
  emit();
}

/** Tests: back to nothing published and nothing listed. */
export function resetMoreNews(): void {
  state = { offers: [], previewUnseen: false, listed: NONE };
  emit();
}

export interface MoreNews {
  /** The offers waiting, the newest of each agent first (More's rows). */
  waiting: OpenUrlOffer[];
  /** One of them is not listed yet (the dot). */
  newOffer: boolean;
  previewUnseen: boolean;
}

export function useMoreNews(): MoreNews {
  const s = useSyncExternalStore(subscribe, snapshot, snapshot);
  return useMemo(() => {
    const waiting = waitingElsewhere(s.offers, NOT_DRAWN);
    return { waiting, newOffer: waiting.some((o) => !s.listed.has(offerKey(o))), previewUnseen: s.previewUnseen };
  }, [s]);
}

export { offerKey as moreOfferKey };
