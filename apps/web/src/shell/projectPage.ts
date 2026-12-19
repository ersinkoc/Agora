/** A project's tabs (ADR-0024 Amendment C, S4). Only Tasks has a different name in the address. */
export type ProjectSection = 'team' | 'flow' | 'workspaces' | 'github' | 'settings';
export type BoardPage = 'overview' | 'columns' | 'changes' | ProjectSection;

const PAGES: readonly BoardPage[] = ['overview', 'columns', 'changes', 'team', 'flow', 'workspaces', 'github', 'settings'];
export const boardPageOf = (section: string | undefined): BoardPage | undefined =>
  section === 'tasks' ? 'columns' : PAGES.find((page) => page === section);

export function projectPageSegment(section: string | undefined): string | undefined {
  const page = boardPageOf(section);
  return page === 'columns' ? 'tasks' : page === 'overview' ? undefined : page;
}
