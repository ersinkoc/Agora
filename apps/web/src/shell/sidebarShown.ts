// t-4267 (UI round 3, R3-6; the t-4232 gap audit, item 1): the right sidebar's Needs you tab never repeats what the main area already
// shows. At 1440 px one request was drawn three times (Home's card, the sidebar, the status bar). Pure: the window passes what it has.
import type { AgentTileModel } from '../model';
import { attentionList, type AttentionItem } from '../net/fleet';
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
 * What the window shows of what needs you outside the right sidebar:
 * - Home: all of it (t-11053, ADR-0024 Amendment C: its list is the queue, and the sidebar stays folded there);
 * - any other place: nothing.
 */
export function mainNeeds(place: PlaceId, approvals: readonly ApprovalModel[], fleet: readonly AgentTileModel[], pairs: readonly PairCard[] = []): MainNeeds | undefined {
  if (place !== 'home') return undefined;
  return attentionList(approvals, fleet, pairs).length > 0 ? { ...of([]), all: true } : undefined;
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
