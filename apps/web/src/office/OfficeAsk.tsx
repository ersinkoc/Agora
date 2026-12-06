import { ApprovalCard, type RequestAgent } from '../components/ApprovalCard';
import type { StartChoice } from '../components/StartApproval';
import type { AnswerGuard, AnswerResult } from '../components/useAnswerGuard';
import { t } from '../i18n';
import { agoShort } from '../net/time';
import type { ApprovalModel } from '../net/view';
import type { OfficeSelection } from './model';

/** How the window answers a request: the panels' own `resolve` (it signs and sends; nothing in the Office does). */
export type OfficeResolve = (a: ApprovalModel, approved: boolean, choice?: StartChoice, always?: boolean) => AnswerResult;

// t-2950 (Office round 2, gap 6): a request is answered in the Office with the window's own card, the one the side panel shows: the
// ask whole, the agent's full text one click away, the dwell before Allow, Review for a start or a switch, "Allow always" only where
// offered. The answer goes through the same `resolve` as the side panel's, so the same bytes are signed (ADR-0020, ADR-0028 A). Without
// `onResolve` (a viewer's window, ADR-0106) the card is read-only, as it is in the side panel. `guard` is the Office's (T44: one dwell for
// every card it draws, restarted when one moves or the link comes back, nothing answered while it is down); a card alone has its own.
export function OfficeAsk({ approval, agent, guard, onResolve, onOpen }: {
  approval: ApprovalModel;
  agent?: RequestAgent;
  guard?: AnswerGuard;
  onResolve?: OfficeResolve;
  onOpen?: () => void;
}) {
  return <div className="office-ask" data-office-ask={approval.id}>
    <ApprovalCard approval={approval} agent={agent} guard={guard} onOpen={onOpen}
      onResolve={onResolve ? (approved, choice, always) => onResolve(approval, approved, choice, always) : undefined} />
  </div>;
}

/** Every request the Office shows, by the agent that asks, in the order the window holds them (t-3012: an agent with two pending requests
 *  shows both). An unknown-shape switch card dismissed here (`isDismissedUnknown`) draws nothing, so it is not counted: no empty Answer. */
export function requestsByAgent(approvals: readonly ApprovalModel[], dismissed: (id: string) => boolean): Map<string, ApprovalModel[]> {
  const out = new Map<string, ApprovalModel[]>();
  for (const approval of approvals) {
    if (approval.skipUnknown && dismissed(approval.id)) continue;
    const list = out.get(approval.agentId);
    if (list) list.push(approval); else out.set(approval.agentId, [approval]);
  }
  return out;
}

/** T44: what moves or changes the Office's request cards, as its answer guard's layout key: the Office covering the window, the rail's
 *  tab, the close-up's requests, the request open on Campus and the rows of "Needs you", the notice under a card, the rows drawn above
 *  Campus's list (agents walking back, with their phase and task, which can add a line; shown while no route is and the scene is drawn), and every request as its card draws it with its
 *  status. Any change starts the dwell again. */
export function officeAskLayout(x: {
  whole: boolean; pane: string; closeUp?: string; answering?: string; rows: readonly string[]; notice?: string;
  recalls: readonly unknown[]; route: boolean; unavailable: boolean; requests: readonly unknown[];
}): string {
  return JSON.stringify([x.whole, x.pane, x.closeUp ?? '', x.answering ?? '', x.rows, x.notice ?? '', x.recalls, x.route, x.unavailable, x.requests]);
}

/** How long an agent's requests have waited, said under its close-up card (audit round 3 Gap 12): "Asked just now" for the first minute,
 *  then "Waiting 3 min". `since` is when its needs-you state began (the first request); none when the window does not know it. */
export function askWaited(since: number | undefined, now: number): string | undefined {
  if (!since) return undefined;
  const at = Math.min(since, now);
  return now - at < 60_000 ? t('office-asked-now') : t('office-waiting-for', { time: agoShort(at, now) });
}

/** Audit round 4 Gap 16: a desk tag's and a Places row's line ends in what the work changed, the files with changes in the agent's
 *  workspace (`3 files`); a line with nothing else is that alone, and none is none. */
export function withChanges(line: string | undefined, files = 0): string | undefined {
  if (files <= 0) return line;
  const changed = t('office-files-short', { count: files });
  return line ? `${line} · ${changed}` : changed;
}

/** Office round 5: Campus's "Needs you" rows in the window's own order (`attentionList`'s agent ids): the request that runs out first, then
 *  the agent that has needed you longest. A row whose agent the order does not hold keeps its place after those it does. */
export function inAttentionOrder<T extends { location: OfficeSelection }>(rows: readonly T[], order: readonly string[]): T[] {
  const rank = new Map<string, number>();
  order.forEach((id, index) => { if (!rank.has(id)) rank.set(id, index); });
  const at = (row: T) => rank.get(row.location.agent ?? '') ?? order.length;
  return rows.map((row, index) => ({ row, index })).sort((x, y) => at(x.row) - at(y.row) || x.index - y.index).map(({ row }) => row);
}

/** When the first of an agent's requests was asked, by the requests' own times; none when the window knows none of them. */
export function firstAskedAt(requests: readonly Pick<ApprovalModel, 'requestedAtMs'>[]): number | undefined {
  return requests.reduce<number | undefined>((first, ask) => (ask.requestedAtMs && (!first || ask.requestedAtMs < first) ? ask.requestedAtMs : first), undefined);
}

/** Office round 5: how long a "Needs you" row's agent has waited, from a minute on (`3 min`); none before, or when the time is unknown. The
 *  row draws it after what the agent asks, on one line whose words shorten first, so the minutes never move the cards under it (T44). */
export function needsWaited(since: number | undefined, now: number): string | undefined {
  if (!since || now - since < 60_000) return undefined;
  return agoShort(Math.min(since, now), now);
}
