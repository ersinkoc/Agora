// ADR-0155 point 11 (t-2126): the Agora guide, what every agent should know about working in Agora, is the versioned skill shipped with
// the release (`docs/skills/agora-mesh/SKILL.md`, t-2102). The owner shares it with agents through the ordinary shared-items path
// (ADR-0122): signed by this device, checked by every machine, and given to an agent at its next start. Settings → Shared with agents and
// a project's Team tab offer it; nothing here shares it by itself. Pure.
import guideFile from '../../../../docs/skills/agora-mesh/SKILL.md?raw';
import type { AgentTileModel } from '../model';
import type { ShareItemDef, SharedItem } from './share';
import { sameProject } from '../terminal/typingGrant';

/** The guide's name as a shared skill, as its own header names it. */
export const GUIDE_NAME = 'agora-mesh';

const text = guideFile.replace(/\r\n?/g, '\n');

/** The description in the guide's header (the open skill format's `description`, quoted or plain); empty when it has none. */
export function headerDescription(file: string): string {
  const head = /^---\n((?:[^\n]*\n)*?)---\n/.exec(file.replace(/\r\n?/g, '\n'));
  const line = head?.[1]?.split('\n').find((l) => l.startsWith('description:'));
  const raw = line?.slice('description:'.length).trim() ?? '';
  if (raw.startsWith('"')) {
    try { const v: unknown = JSON.parse(raw); return typeof v === 'string' ? v : ''; } catch { return ''; }
  }
  return raw;
}

/** The guide as this release ships it, ready to publish. */
export function guideItem(file: string = text): ShareItemDef {
  return { name: GUIDE_NAME, kind: 'skill', skill: { description: headerDescription(file), files: [{ path: 'SKILL.md', content: file }] } };
}

/** `none`: not shared; `current`: shared as this release ships it; `other`: shared with other text (an older release's, or edited). */
export type GuideState = 'none' | 'current' | 'other';

/** How the guide is shared among `items`, and the shared item when it is. */
export function guideState(items: readonly SharedItem[], file: string = text): { state: GuideState; item?: SharedItem } {
  const item = items.find((x) => x.name === GUIDE_NAME && x.kind === 'skill');
  if (!item) return { state: 'none' };
  const files = item.skill?.files ?? [];
  const main = files.find((f) => f.path === 'SKILL.md');
  const same = files.length === 1 && main?.content.replace(/\r\n?/g, '\n') === file && item.skill?.description === headerDescription(file);
  return { state: same ? 'current' : 'other', item };
}

/** ADR-0155 point 11 (t-2983): the code a machine names the guide with, in an agent's started-with list, when the agent's kind connects to
 * the mesh but takes no shared skills (ADR-0122 decision 5): it never gets the guide, so the person adds the `agora manual` route to the
 * project's instruction file instead. */
export const TAKES_NO_SKILLS = 'kind_takes_no_skills';

/** The agents of `projectId` whose machine said, at their last start, that their kind does not take the guide. */
export function agentsWithoutGuide<A extends Pick<AgentTileModel, 'projectId' | 'notGivenItems'>>(agents: readonly A[], projectId: string): A[] {
  return agents.filter((a) => a.projectId !== undefined && sameProject(a.projectId, projectId) && (a.notGivenItems ?? []).some((i) => i.name === GUIDE_NAME && i.code === TAKES_NO_SKILLS));
}
