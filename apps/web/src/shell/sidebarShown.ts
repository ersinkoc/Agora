// t-4267 (UI round 3, R3-6; the t-4232 gap audit, item 1): the right sidebar's Needs you tab never repeats what the main area already
// shows. At 1440 px one request was drawn three times (Home's card, the sidebar, the status bar). Pure: the window passes what it has.
import type { AgentTileModel } from '../model';
import { attentionList, collapseAttention, type AttentionItem } from '../net/fleet';
import type { PairCard } from '../net/pairing';
import type { ApprovalModel } from '../net/view';
import type { PlaceId } from './place';

/** What the main area shows of what needs you: request ids, agents that wait in their terminals, machines asking to join, or all of it. */
export interface MainNeeds { approvals: ReadonlySet<string>; agents: ReadonlySet<string>; pairs: ReadonlySet<string>; all: boolean }

const of = (items: readonly AttentionItem[], all = false): MainNeeds => ({
  approvals: new Set(items.flatMap((it) => (it.kind === 'approval' ? [it.approval.id] : []))),
  agents: new Set(items.flatMap((it) => (it.kind === 'agent' ? [it.agent.id] : []))),
  pairs: new Set(items.flatMap((it) => (it.kind === 'pair' ? [it.card.id] : []))),
  all,
});

/**
 * What the main area shows for a place:
 * - Home: its first row of what needs you (one request, or many identical ones as one row), as FleetConsole draws it;
 * - Needs you: the request chosen in it, or with none chosen every request (its main area lists them all);
 * - any other place: nothing.
 */
export function mainNeeds(place: PlaceId, item: string | undefined, approvals: readonly ApprovalModel[], fleet: readonly AgentTileModel[], pairs: readonly PairCard[] = []): MainNeeds | undefined {
  if (place === 'home') {
    const first = collapseAttention(attentionList(approvals, fleet, pairs))[0];
    return first ? of(first.kind === 'one' ? [first.item] : first.items) : undefined;
  }
  if (place === 'needs') {
    const one = item !== undefined ? approvals.find((x) => x.id === item) : undefined;
    if (one) return of([{ kind: 'approval', key: one.id, approval: one }]);
    return approvals.length + pairs.length + fleet.filter((a) => a.state === 'needs-you' && !a.closed).length > 0 ? { ...of([]), all: true } : undefined;
  }
  return undefined;
}

/** The sidebar's Needs you lists without what the main area shows. */
/** ADR-0024 Amendment B (K5): whether the right sidebar's Needs you tab holds anything the main area does not show, so it would say
 *  more than "Nothing else waits". */
export function sidebarHasNews(side: { approvals: readonly unknown[]; attention: readonly unknown[]; pairing?: { cards: readonly unknown[] } }): boolean {
  return side.approvals.length + side.attention.length + (side.pairing?.cards.length ?? 0) > 0;
}

export function withoutMain<P extends { cards: readonly PairCard[] }>(shown: MainNeeds | undefined, lists: { approvals: readonly ApprovalModel[]; attention: readonly AgentTileModel[]; pairing?: P }):
  { approvals: readonly ApprovalModel[]; attention: readonly AgentTileModel[]; pairing?: P } {
  if (!shown) return lists;
  if (shown.all) return { approvals: [], attention: [], pairing: lists.pairing && { ...lists.pairing, cards: [] } };
  return {
    approvals: lists.approvals.filter((x) => !shown.approvals.has(x.id)),
    // An agent whose request the main area shows is listed by that request, so it goes with it.
    attention: lists.attention.filter((a) => !shown.agents.has(a.id) && !lists.approvals.some((x) => shown.approvals.has(x.id) && x.agentId === a.id)),
    pairing: lists.pairing && { ...lists.pairing, cards: lists.pairing.cards.filter((c) => !shown.pairs.has(c.id)) },
  };
}
