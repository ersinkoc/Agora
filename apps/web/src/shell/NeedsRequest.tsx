// t-4271 (the t-4232 gap audit, item 5; notes-199.md "Needs you"): Needs you's main area draws the chosen request whole, as the request
// frame's full density draws it in Review and the attention dialog, here in place: the ask and its full text (open, never cut), how long it
// waited and how long is left (t-4362 (a): its machine and project beside the title, an edit drawn as its lines), then Deny, "Allow always" where the request offers it (ADR-0101) and Allow. A start or a switch is drawn as
// Review draws it (all it asks for before Allow). Display only: the answers are the same device-signed ones, through the same guards (T44):
// - a plain request and a start answer through `useAnswerGuard` in the window's holds: one answer anywhere (the right sidebar, Home, a
//   pane) holds it here and the other way round, and the 600 ms dwell starts again whenever what is shown changes (another request
//   chosen or opened first: the caller keys this by the request's id), the link comes back or the person returns;
// - a switch keeps the switch's own guards (`useSkipAnswer`, with Review's waiting Deny);
// - nothing takes the focus when a row is chosen, and a viewer's window (no `onResolve`) or a down link shows it with no live answers.
import { PlainRequest, type RequestAgent } from '../components/ApprovalCard';
import { ReviewStart } from '../components/ReviewRequest';
import { SkipApproval, SkipUnknown } from '../components/SkipApproval';
import { requestShown, useAnswerGuard, type AnswerResult } from '../components/useAnswerGuard';
import type { StartChoice } from '../components/StartApproval';
import type { ApprovalModel } from '../net/view';

export type NeedsResolve = (approved: boolean, choice?: StartChoice, always?: boolean) => AnswerResult;

export function NeedsRequest({ approval: x, agent, project, stale, onResolve, onOpen }: {
  approval: ApprovalModel;
  agent?: RequestAgent;
  // The asking agent's project, beside the title after its machine (t-4362 (a)).
  project?: string;
  stale: boolean;
  onResolve?: NeedsResolve;
  onOpen?: () => void;
}) {
  if (x.skipUnknown && !x.skip) return <SkipUnknown approval={x} density="full" />;
  if (x.skip) return <SkipApproval approval={x} density="full" denyWaits busy={stale} onResolve={onResolve ? (ok) => onResolve(ok) : undefined} />;
  if (x.start) return <ReviewStart approval={x} agent={agent} stale={stale} onResolve={onResolve ? (ok, choice) => onResolve(ok, choice) : undefined} />;
  return <PlainNeeds approval={x} agent={agent} project={project} stale={stale} onResolve={onResolve} onOpen={onOpen} />;
}

function PlainNeeds({ approval: x, agent, project, stale, onResolve, onOpen }: Parameters<typeof NeedsRequest>[0]) {
  const guard = useAnswerGuard([x.id], (status) => JSON.stringify([requestShown(x, agent), status(x.id)]), stale);
  return <PlainRequest approval={x} density="full" surface="main" agent={agent} project={project} guard={guard} onOpen={onOpen} openFull
    onAnswer={onResolve ? (ok, always) => guard.answer(x.id, () => (always ? onResolve(true, undefined, true) : onResolve(ok))) : undefined} />;
}
