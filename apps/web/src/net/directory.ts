import { signedPairs, toHex, type Device } from './approval';
import { ROLE_REFUSAL } from './startRefusal';
import type { ProjectChoice } from './view';

export interface DirectoryInfo { path: string; projectId: string; gitRoot: string; branch: string; portable: boolean; previousProjectId?: string }
export function directoryMessage(node: string, operation: string, path: string, kind: string, project: string, option: boolean, identityChange: boolean, nonce: string, expires: number): Uint8Array {
  return new TextEncoder().encode(['directory-action-v1', node, operation, path, kind, project, option ? '1' : '0', identityChange ? '1' : '0', nonce, String(expires)].join('\0'));
}
/** ADR-0059: a list as signed: its count, then `:<byte length>:<item>` per item (UTF-8 bytes), so no two lists sign alike. */
export function signedList(items: readonly string[]): string {
  return String(items.length) + items.map((i) => `:${new TextEncoder().encode(i).length}:${i}`).join('');
}
/** ADR-0059: a launch that chose launch options signs the ids and, separately, the ids the user confirmed (`directory-action-v3`;
 * vectors shared with the node and the terminal client in schema/fixtures/signing/directory-action-v3.json). */
export function launchMessage(node: string, path: string, kind: string, project: string, separate: boolean, identityChange: boolean, launchOptions: readonly string[], confirmed: readonly string[], nonce: string, expires: number): Uint8Array {
  return new TextEncoder().encode(['directory-action-v3', node, 'launch', path, kind, project, separate ? '1' : '0', identityChange ? '1' : '0', signedList(launchOptions), signedList(confirmed), nonce, String(expires)].join('\0'));
}
/** ADR-0066: a launch that chose launch settings (model, effort) signs them too, in the order they are sent (`directory-action-v4`; vectors in
 * schema/fixtures/signing/directory-action-v4.json, shared with the node and the terminal client). */
export function launchMessageV4(node: string, path: string, kind: string, project: string, separate: boolean, identityChange: boolean, launchOptions: readonly string[], confirmed: readonly string[], settings: readonly (readonly [string, string])[], nonce: string, expires: number): Uint8Array {
  return new TextEncoder().encode(['directory-action-v4', node, 'launch', path, kind, project, separate ? '1' : '0', identityChange ? '1' : '0', signedList(launchOptions), signedList(confirmed), signedPairs(settings), nonce, String(expires)].join('\0'));
}
/** ADR-0134 decision 4 (M3.10): a launch that chose an account (an id or `none`) signs it after the `directory-action-v4` fields
 * (`directory-action-v5`; vectors in schema/fixtures/signing/directory-action-v5.json, shared with the node and the terminal client). */
export function launchMessageV5(node: string, path: string, kind: string, project: string, separate: boolean, identityChange: boolean, launchOptions: readonly string[], confirmed: readonly string[], settings: readonly (readonly [string, string])[], account: string, nonce: string, expires: number): Uint8Array {
  return new TextEncoder().encode(['directory-action-v5', node, 'launch', path, kind, project, separate ? '1' : '0', identityChange ? '1' : '0', signedList(launchOptions), signedList(confirmed), signedPairs(settings), account, nonce, String(expires)].join('\0'));
}
/** ADR-0154: a launch that picked an earlier session signs its id after the `directory-action-v5` fields, the account as given (empty when
 * none was chosen) (`directory-action-v6`; vectors in schema/fixtures/signing/directory-action-v6.json, shared with the node and the
 * terminal client). */
export function launchMessageV6(node: string, path: string, kind: string, project: string, separate: boolean, identityChange: boolean, launchOptions: readonly string[], confirmed: readonly string[], settings: readonly (readonly [string, string])[], account: string, session: string, nonce: string, expires: number): Uint8Array {
  return new TextEncoder().encode(['directory-action-v6', node, 'launch', path, kind, project, separate ? '1' : '0', identityChange ? '1' : '0', signedList(launchOptions), signedList(confirmed), signedPairs(settings), account, session, nonce, String(expires)].join('\0'));
}
/** `operation` `accounts` (ADR-0134 decision 4): the list of a node's accounts for `kind`, with an empty path and project. `sessions`
 * (ADR-0154): the kind's earlier sessions in the folder `path`, with an empty project. */
export async function signDirectory(device: Device, node: string, operation: 'prompt_review' | 'prompt_upgrade' | 'prompt_launch' | 'restart_plan' | 'restart' | 'inspect' | 'launch' | 'list' | 'resume' | 'workspaces' | 'accounts' | 'sessions' | 'default_login' | 'default_login_kinds', path: string, kind = '', project = '', option = false, identityChange = false, launchOptions: readonly string[] = [], confirmed: readonly string[] = [], settings: readonly (readonly [string, string])[] = [], account = '', session = '') {
  const nonce = toHex(crypto.getRandomValues(new Uint8Array(16)));
  const expiresAtMs = Date.now() + 120_000;
  const message = operation === 'launch' && session !== ''
    ? launchMessageV6(node, path, kind, project, option, identityChange, launchOptions, confirmed, settings, account, session, nonce, expiresAtMs)
    : operation === 'launch' && account !== ''
    ? launchMessageV5(node, path, kind, project, option, identityChange, launchOptions, confirmed, settings, account, nonce, expiresAtMs)
    : operation === 'launch' && settings.length > 0
    ? launchMessageV4(node, path, kind, project, option, identityChange, launchOptions, confirmed, settings, nonce, expiresAtMs)
    : operation === 'launch' && (launchOptions.length > 0 || confirmed.length > 0)
    ? launchMessage(node, path, kind, project, option, identityChange, launchOptions, confirmed, nonce, expiresAtMs)
    : directoryMessage(node, operation, path, kind, project, option, identityChange, nonce, expiresAtMs);
  const signature = new Uint8Array(await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message as BufferSource));
  return { deviceId: device.id, nonce, expiresAtMs, signature };
}

/** ADR-0064 decision 3: a clean-up of a machine's workspaces signs the exact paths, in the order sent, and both flags
 * (`workspaces-clean-v1`; vectors in schema/fixtures/signing/workspaces-clean-v1.json, shared with the node). */
export function workspacesCleanMessage(node: string, paths: readonly string[], buildOutputOnly: boolean, dryRun: boolean, nonce: string, expires: number): Uint8Array {
  return new TextEncoder().encode(['workspaces-clean-v1', node, signedList(paths), buildOutputOnly ? '1' : '0', dryRun ? '1' : '0', nonce, String(expires)].join('\0'));
}
export async function signWorkspacesClean(device: Device, node: string, paths: readonly string[], buildOutputOnly: boolean, dryRun: boolean) {
  const nonce = toHex(crypto.getRandomValues(new Uint8Array(16)));
  const expiresAtMs = Date.now() + 120_000;
  const message = workspacesCleanMessage(node, paths, buildOutputOnly, dryRun, nonce, expiresAtMs);
  const signature = new Uint8Array(await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message as BufferSource));
  return { deviceId: device.id, nonce, expiresAtMs, signature };
}

/** One answer of `directory.list` (ADR-0053): the canonical folder, its parent (empty at a root) and the sub-folders in it. */
export interface DirectoryListing { path: string; parent: string; entries: { name: string; isGit: boolean }[]; truncated: boolean }
/** The folder inside `base`, spelled with the separator `base` uses (the machine may be Windows). */
export function childPath(base: string, name: string): string {
  const sep = base.includes('\\') && !base.includes('/') ? '\\' : '/';
  return base.endsWith(sep) ? base + name : base + sep + name;
}

/** The parts of an absolute path, from its root, each with the path it leads to: `/home/a` is `/`, `home`, `a`; a Windows drive and a
 *  network share are roots too. */
export function pathCrumbs(path: string): { name: string; path: string }[] {
  const root = /^(?:[\\/]{2}[^\\/]+[\\/][^\\/]+|[A-Za-z]:[\\/]?|\/)/.exec(path)?.[0];
  if (!root) return path ? [{ name: path, path }] : [];
  const crumbs = [{ name: root, path: root }];
  const split = root.startsWith('/') && !root.startsWith('//') ? /\/+/ : /[\\/]+/;
  let at = root;
  for (const name of path.slice(root.length).split(split).filter(Boolean)) {
    at = /[\\/]$/.test(at) ? at + name : at + (root.includes('\\') ? '\\' : '/') + name;
    crumbs.push({ name, path: at });
  }
  return crumbs;
}

/** Known folders on the selected machine, keeping the first spelling of each. Windows aliases fold case and separators;
 *  other machines can have distinct folders differing only by case or a literal backslash. */
export function knownFolders(choices: readonly ProjectChoice[], node: string, os: string | undefined): (ProjectChoice & { path: string })[] {
  const seen = new Set<string>();
  const folders: (ProjectChoice & { path: string })[] = [];
  for (const choice of choices) {
    const { path } = choice;
    if (choice.node !== node || !path) continue;
    const spelling = os === 'windows' ? path.replace(/^\\\\\?\\/, '').replace(/\\/g, '/').toLowerCase() : path;
    const key = spelling.replace(/\/+$/, '');
    if (seen.has(key)) continue;
    seen.add(key);
    folders.push({ ...choice, path });
  }
  return folders;
}

/** t-6195 (#1269): the machine could not open the folder at all (`protocol.invalid_message` for `directory.path`): it is gone from there,
 * or is no folder the machine can open. Any other refusal (a signature, a role, a protected folder) says nothing about the folder. */
export function folderGone(e: unknown): boolean {
  if (typeof e !== 'object' || e === null) return false;
  const { code, params } = e as { code?: string; params?: Record<string, string> };
  return code === 'protocol.invalid_message' && params?.field === 'directory.path';
}

/** The folder `path` is in, spelled as the machine spells it: `/` and a drive (`C:\`) are their own tops, and a top's parent is empty (the
 * machine's home, for a listing). */
export function parentPath(path: string): string {
  const trimmed = path.replace(/(?<=.)[\\/]+$/, '');
  if (trimmed === '/' || /^[A-Za-z]:[\\/]?$/.test(trimmed)) return '';
  const cut = Math.max(trimmed.lastIndexOf('/'), trimmed.lastIndexOf('\\'));
  if (cut < 0) return '';
  const head = trimmed.slice(0, cut);
  if (head === '') return '/';
  return /^[A-Za-z]:$/.test(head) ? head + trimmed.charAt(cut) : head;
}

/** Why a folder could not be selected (`directory.inspect`) or looked into (`directory.list`), as one of the web's own texts.
 * `auth.forbidden`: the machine limits this device to other projects; `ROLE_REFUSAL`: the hub does not let this person's role choose
 * folders (#1044). Both are lasting refusals, not a bad path. `approval.expired` (t-2937): a trusted device whose signature fell outside
 * the machine's time window, so one of the two clocks is off. */
export function directoryReasonKey(code: string | undefined): string {
  switch (code) {
    case 'approval.signature_invalid': return 'approval-not-trusted';
    case 'approval.expired': return 'approval-clock-off';
    case 'protocol.capability_missing': return 'start-directory-unsupported';
    case 'auth.forbidden': return 'start-directory-forbidden';
    case ROLE_REFUSAL: return 'start-directory-role';
    // t-13471: the machine could not look (no more open files, or Git could not be started); the folder may be fine.
    case 'node.resource_limit': return 'start-directory-limit';
    default: return 'start-directory-failed';
  }
}
/** A window-side reason, never sent by a node: a resume refused as offline while this window had lost its own link (t-14000). */
export const HUB_UNREACHABLE = 'window.hub_unreachable';
/** A Stop answered `agent.still_running`: the process of an agent from before the restart was not ended (its program has another name now). */
export const STOP_LEFT_IT = 'agent.still_running.stop';

// ADR-0060: why a Resume or Start again did not happen, as one of the web's own texts.
export function resumeReasonKey(code: string): string {
  switch (code) {
    case 'agent.folder_changed': return 'resume-failed-folder';
    case 'agent.parent_not_running': return 'resume-failed-parent';
    case 'agent.session_missing': return 'resume-failed-session';
    case 'agent.not_interrupted': return 'resume-record-unavailable';
    case 'agent.still_running': return 'resume-failed-still-running';
    case STOP_LEFT_IT: return 'resume-failed-not-ended';
    case 'approval.signature_invalid': return 'approval-not-trusted';
    case 'approval.expired': return 'approval-clock-off';
    case 'protocol.capability_missing': return 'resume-failed-unsupported';
    case 'node.offline': return 'resume-failed-offline';
    // t-14000: refused as offline while this window's own link to its Agora was lost: the hub, not the machine, is away.
    case HUB_UNREACHABLE: return 'refused-hub-unreachable';
    case 'auth.forbidden': return 'resume-failed-forbidden';
    case ROLE_REFUSAL: return 'resume-failed-role';
    // t-13332: the machine's disk has no room (startRefusal.ts, `refusalCode`).
    case 'node.resource_limit.disk': return 'start-disk-full';
    case 'node.resource_limit.windows_path': return 'start-windows-path';
    default: return 'resume-failed';
  }
}

export interface ClosedPlan {
  agentId: string; runId: string; path: string; projectId: string; kind: string; accountId: string;
  settings: {id: string; value: string}[]; launchOptions: string[]; skipsPermissions: boolean; sessionId: string; promptRevision?: string;
}

/** ADR-0179, byte-for-byte with Grants::restart_action. */
export async function restartDigest(p: ClosedPlan, fresh: boolean, replacement?: string): Promise<string> {
  const data = signedList([p.agentId, p.runId, p.path, p.projectId, p.kind, p.accountId,
    signedList(p.settings.flatMap(s => [s.id, s.value])), signedList(p.launchOptions),
    p.skipsPermissions ? '1' : '0', p.sessionId, fresh ? '1' : '0', ...(p.promptRevision ? [p.promptRevision] : []), ...(replacement ? [replacement] : [])]);
  return toHex(new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(data))));
}

export interface PromptDetails {
  name: string;
  revision: string;
  text: string;
  replacementRevision: string;
  replacementText: string;
}
