// ADR-0156 slice 1 (t-2286): a project's plan limit settings in the owner's window. The hub keeps them (`ProjectQuotaSettingsGet/Set`,
// docs/specs/protocol.md "Plan limits on routes"), offers them only to the owner of the whole hub (`quota.share.v1` in its `Welcome`),
// and checks this device's signature over the bytes `quotaShare.ts` builds. Pure but for the one access the window registers
// (`useRegisterProjectQuota`).

import { useEffect, useSyncExternalStore } from 'react';
import type { Device } from './approval';
import { refusalWords } from './errorText';
import type { CommandBody } from './live';
import { signProjectSettings } from './quotaShare';
import { num } from './view';
import type { agora } from '../gen/agora.js';

/** The hub offers the settings only to the windows of the owner of the whole hub. */
export const QUOTA_SHARE_CAPABILITY = 'quota.share.v1';

/** A project's settings as the hub keeps them; `signedBy` empty and `signedAt` 0 when nobody set them yet. `signedAt` (the signing time
 *  of the settings in force) tells whether they changed since they were read. */
export interface ProjectQuota { share: boolean; routes: readonly string[]; signedBy: string; signedAt: number }

export const quotaOf = (s: agora.v1.IProjectQuotaSettings | null | undefined): ProjectQuota =>
  ({ share: !!s?.share, routes: [...(s?.routes ?? [])], signedBy: s?.signerDeviceId ?? '', signedAt: num(s?.signedAtMs) });

/** The routes a person typed: separated by spaces or commas, without empty words. */
export const typedRoutes = (text: string): string[] => text.split(/[\s,]+/).filter(Boolean);

/** The locale key for a refused read or change (`CommandError`'s code and parameters). A signing time not newer than the setting in
 *  force is another window's newer change. */
export function projectQuotaFailureKey(error: unknown): string {
  const e = error as { code?: string; params?: Record<string, string> } | undefined;
  switch (e?.code) {
    case 'approval.signature_invalid': return 'project-quota-failed-untrusted';
    case 'protocol.invalid_message': return e.params?.field === 'signed_at_ms' ? 'project-quota-failed-changed' : 'project-quota-failed';
    case 'auth.forbidden': return 'project-quota-failed-forbidden';
    default: return 'project-quota-failed';
  }
}

/** A refused read or change as the dialog keeps it: its key, and what the hub answered (t-11979). */
export interface ProjectQuotaRefused { key: string; refusal?: unknown }
export const projectQuotaRefused = (error: unknown): ProjectQuotaRefused => ({ key: projectQuotaFailureKey(error), refusal: error });
/** Its words: the key's, or for a code with none of its own here the shared error words with its parameters (a machine that cannot read
 *  a trust file names itself and the file). */
export const projectQuotaRefusedWords = (r: ProjectQuotaRefused): string => refusalWords(r.key, 'project-quota-failed', r.refusal);

/** Read and change; each resolves to the settings now in force, or rejects with the refusal's code (`{ code }`). */
export interface ProjectQuotaAccess {
  get(projectId: string): Promise<ProjectQuota>;
  set(projectId: string, share: boolean, routes: readonly string[]): Promise<ProjectQuota>;
}

type Command = (node: string, body: CommandBody) => Promise<agora.v1.CommandOk.$Properties>;

/** Signs with `device` at the moment of the change and asks the hub, which answers what it now keeps. */
export function projectQuotaAccess(command: Command, device: Device, now: () => number = Date.now): ProjectQuotaAccess {
  const answer = (ok: agora.v1.CommandOk.$Properties) => {
    if (!ok.projectQuotaSettings) throw { code: 'protocol.invalid_message' };
    return quotaOf(ok.projectQuotaSettings);
  };
  return {
    async get(projectId) {
      return answer(await command('', { projectQuotaSettingsGet: { projectId } }));
    },
    async set(projectId, share, routes) {
      const signed = await signProjectSettings(device, projectId, share, routes, now());
      if (!signed) throw { code: 'quota.route_invalid' };
      return answer(await command('', { projectQuotaSettingsSet: signed }));
    },
  };
}

// The window's one access, registered by the app for the owner of the whole hub (with this device's key); absent otherwise.
let current: ProjectQuotaAccess | undefined;
const listeners = new Set<() => void>();
export function setProjectQuotaAccess(a: ProjectQuotaAccess | undefined): void {
  current = a;
  for (const l of [...listeners]) l();
}
const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };
export const useProjectQuotaAccess = (): ProjectQuotaAccess | undefined => useSyncExternalStore(subscribe, () => current, () => current);

/** The app's one line: registers the access while the hub offers the settings to this window and it has a device key. */
export function useRegisterProjectQuota(command: Command | undefined, device: Device | undefined, offered: boolean): void {
  useEffect(() => {
    if (!command || !device || !offered) return undefined;
    setProjectQuotaAccess(projectQuotaAccess(command, device));
    return () => setProjectQuotaAccess(undefined);
  }, [command, device, offered]);
}
