// ADR-0048 Amendment H: this is metadata from the desktop shell on the current hub page.
import { shellInvoke } from './desktopNotify';
import { channelOf, compareVersions, versionShape } from './nodeUpdate';

export interface DesktopRelease {
  version: string;
  releasePage: string;
}

export async function desktopRelease(w: unknown = typeof window !== 'undefined' ? window : undefined): Promise<DesktopRelease | undefined> {
  const invoke = shellInvoke(w);
  if (!invoke) return undefined;
  try {
    const value = await invoke('app_release', {});
    if (!value || typeof value !== 'object') return undefined;
    const { version, releasePage } = value as Partial<DesktopRelease>;
    if (typeof version !== 'string' || !versionShape(version) || typeof releasePage !== 'string') return undefined;
    const page = new URL(releasePage);
    if (page.protocol !== 'https:' || page.username || page.password || page.search || page.hash) return undefined;
    return { version, releasePage: page.href.replace(/\/$/, '') };
  } catch {
    // Older shells have no command. They keep the same About rows as the browser.
    return undefined;
  }
}

export function desktopUpdate(app: DesktopRelease, candidates: readonly (string | undefined)[]): { version: string; url: string } | undefined {
  const version = candidates.filter((candidate): candidate is string => !!candidate && versionShape(candidate)
    && compareVersions(candidate, app.version) > 0
    && (channelOf(candidate) === 'stable' || channelOf(app.version) === 'preview'))
    .sort((a, b) => compareVersions(b, a))[0];
  return version ? { version, url: `${app.releasePage}/tag/v${version}` } : undefined;
}
