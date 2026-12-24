// Keeping a person's project list (ADR-0157, `projectList.ts`) the same on all their devices: the hub keeps it under the key `projects`,
// the third `UserSettings` key, opaque to it. Read, merge and write as for the agent names (ADR-0140, `settingsSync.ts`): by project the
// later `at` wins, the hub's on a tie; a newer format is left alone; another person's value replaces this browser's; an older hub, which
// refuses the key, leaves the list in this browser and says nothing (ADR-0157 decision 6).
import { SAFE } from '../plugins/safe';
import { type ProjectEntry, type ProjectList, applyProjectList, mergeProjectLists, projectListSnapshot, projectsTab, projectListValue, readProjectList, subscribeProjectList } from './projectList';
import { type KeyedCodec, type SyncEnv, createKeyedSync } from './settingsSync';

export const SETTINGS_KEY = 'projects';
/** The tag of the person whose list this browser last synced with (`UserSettingsValue.tag`). */
export const TAG_KEY = 'agora.projects.sync.tag.v1';

const same = (a: ProjectList, b: ProjectList) => JSON.stringify(projectListValue(a)) === JSON.stringify(projectListValue(b));

export const PROJECTS: KeyedCodec<ProjectEntry> = {
  key: SETTINGS_KEY,
  tagKey: TAG_KEY,
  read: (text) => {
    const r = readProjectList(text);
    return r.ok ? { ok: true, remote: { items: r.list.projects, ...(r.list.extra ? { extra: r.list.extra } : {}) } } : r;
  },
  value: projectListValue,
  merge: (local, remote, limit) => mergeProjectLists(local, remote.items, limit),
  same,
};

export function createProjectsSync(env: SyncEnv<ProjectEntry>) {
  return createKeyedSync(PROJECTS, env);
}
export type ProjectsSync = ReturnType<typeof createProjectsSync>;

type KV = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
function storage(): KV | undefined {
  try { return typeof window !== 'undefined' ? window.localStorage : undefined; } catch { return undefined; }
}
// Safe mode (ADR-0114) never syncs.
export const projectsSync: ProjectsSync = createProjectsSync({
  store: { snapshot: () => projectListSnapshot(), apply: (items) => applyProjectList(items), subscribe: subscribeProjectList },
  kv: SAFE ? undefined : storage(),
  safe: SAFE,
});

/** Another tab of this browser signing in as someone else stops this window's syncing at once. */
export function initProjectsSync() {
  projectsTab.watch(projectsSync, projectListSnapshot);
  window.addEventListener('storage', (e) => { if (e.key === null || e.key === TAG_KEY) projectsSync.tagChanged(); });
}
