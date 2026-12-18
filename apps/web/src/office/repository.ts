import { agora } from '../gen/agora.js';
import { sameProject } from '../terminal/typingGrant';

export type RepositoryResult = agora.v1.ProjectGitHubResult.$Properties;
type Item = agora.v1.GitHubItem.$Properties;
export type RepositoryDelivery = { kind: 'pull' | 'issue'; number: number; title: string; updated: boolean };

export function repositoryDeliveries(previous: RepositoryResult | undefined, current: RepositoryResult): RepositoryDelivery[] {
  const before = previous?.summary;
  const after = current.summary;
  if (!before || !after || !current.online || current.conflictingBindings || previous.nodeId !== current.nodeId) return [];
  const repository = after.repositoryId?.toString();
  const priorTime = Number(before.checkedAtMs?.toString());
  const newTime = Number(after.checkedAtMs?.toString());
  const sameProj = before.projectId && after.projectId
    ? sameProject(before.projectId, after.projectId)
    : before.projectId === after.projectId;
  if (!repository || repository === '0' || before.repositoryId?.toString() !== repository || !sameProj ||
    after.state !== agora.v1.GitHubPollState.GIT_HUB_POLL_STATE_CURRENT || !(priorTime > 0) || !(newTime > priorTime)) return [];

  function diff(kind: RepositoryDelivery['kind'], old: Item[], next: Item[], previousPartial: boolean) {
    const known = new Map(old.map((item) => [item.number, item]));
    return next.flatMap((item) => {
      const number = item.number ?? 0;
      if (!Number.isInteger(number) || number < 1) return [];
      const prior = known.get(number);
      const changed = prior ? item.title !== prior.title || item.draft !== prior.draft || item.checks !== prior.checks : !previousPartial;
      return changed ? [{ kind, number, title: item.title ?? '', updated: !!prior }] : [];
    });
  }
  return [
    ...diff('pull', before.pullRequests ?? [], after.pullRequests ?? [], !!before.pullsPartial),
    ...diff('issue', before.issues ?? [], after.issues ?? [], !!before.issuesPartial),
  ];
}
