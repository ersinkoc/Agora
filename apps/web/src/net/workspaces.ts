import type { agora } from '../gen/agora';
import { num, type MachineModel } from './view';

// ADR-0064 decision 3: the window's clean-up of the worktrees a machine made for its agents (docs/specs/protocol.md, "Workspace
// clean-up"). The machine answers in stable words (`state`, `reason`, `action`); the window words them from the locale.

/** One workspace as the machine lists it. */
export interface Workspace {
  path: string;
  branch: string;
  /** `in-use`, `left-behind`, `waiting` or `cleanable`. */
  state: string;
  /** For `left-behind`: `changes`, `submodules`, `unmerged`, `links-moved`, `moved`, `git-failed` or `ignored`. */
  reason: string;
  freeSinceMs: number;
  untilMs: number;
  sizeBytes: number;
  sizeTruncated: boolean;
  buildOutputBytes: number;
  /** For `ignored`: files git ignores that would be lost. */
  needed: string[];
}
/** What a clean-up did (or, in a dry run, would do) with one workspace. */
export interface WorkspaceOutcome {
  path: string;
  /** `removed`, `would-remove`, `build-output-removed`, `forgotten` or `kept`. */
  action: string;
  state: string;
  reason: string;
  removed: string[];
  freedBytes: number;
}

/** The machine answers these commands (it offers `workspaces.v1` and the hub publishes it). */
export const canCleanWorkspaces = (m: Pick<MachineModel, 'online' | 'capabilities'>): boolean =>
  m.online && !!m.capabilities?.includes('workspaces.v1');

export function workspacesOf(r: agora.v1.IWorkspacesListResult | null | undefined): Workspace[] {
  return (r?.workspaces ?? []).map((w) => ({
    path: w.path ?? '',
    branch: w.branch ?? '',
    state: w.state ?? '',
    reason: w.reason ?? '',
    freeSinceMs: num(w.freeSinceMs),
    untilMs: num(w.untilMs),
    sizeBytes: num(w.sizeBytes),
    sizeTruncated: !!w.sizeTruncated,
    buildOutputBytes: num(w.buildOutputBytes),
    needed: [...(w.needed ?? [])],
  }));
}

export function outcomesOf(r: agora.v1.IWorkspacesCleanResult | null | undefined): WorkspaceOutcome[] {
  return (r?.outcomes ?? []).map((o) => ({
    path: o.path ?? '',
    action: o.action ?? '',
    state: o.state ?? '',
    reason: o.reason ?? '',
    removed: [...(o.removed ?? [])],
    freedBytes: num(o.freedBytes),
  }));
}

/** What identifies a closed agent's own workspace in its machine's listing: the folder and branch as the machine reported them. */
export interface AgentWorkspace { branch: string; folder: string }

/**
 * A closed agent's own workspace among a machine's listing: the one whose path is exactly its folder and whose branch is exactly its
 * branch, as the machine reported them (no display form, no folder-name guess: two repositories may each have a worktree with the same
 * branch and folder name, and the agent's own may be gone). Anything but exactly one match is none, so the dialog offers nothing rather
 * than another agent's workspace. The machine's listing alone says whether the path is one it may remove.
 */
export function agentWorkspace(list: readonly Workspace[], agent: AgentWorkspace): Workspace[] {
  if (!agent.branch || !agent.folder) return [];
  const exact = list.filter((w) => w.path === agent.folder && w.branch === agent.branch);
  return exact.length === 1 ? exact : [];
}

/** ADR-0064 Amendment B (t-10726): the machine also cleans the build output of a selected folder an agent of it works or worked in. */
export const canCleanSelected = (m: Pick<MachineModel, 'online' | 'capabilities'>): boolean =>
  canCleanWorkspaces(m) && !!m.capabilities?.includes('workspaces.selected.v1');

/** At most this many folders are asked about in one dialog (each is a signed dry run of its own). */
export const MAX_SELECTED_FOLDERS = 8;

/**
 * The selected folders (ADR-0052) of one machine the window knows agents work in: its workspaces that are not a worktree the machine
 * made, each by its Git top when it has one (the machine removes from there), each once, in order. Only a hint of what to ask: the
 * machine itself decides whether a folder is one an agent of it works or worked in.
 */
export function selectedFolders(workspaces: Iterable<{ nodeId: string; path: string; gitRoot: string; managed: boolean }>, node: string): string[] {
  const out = new Set<string>();
  for (const w of workspaces) {
    if (w.nodeId !== node || w.managed) continue;
    const folder = w.gitRoot || w.path;
    if (folder) out.add(folder);
  }
  return [...out].sort().slice(0, MAX_SELECTED_FOLDERS);
}

/** What a selected folder's dry run offers: build output that would go (its folders and size), or why nothing may go now. */
export interface FolderOffer { path: string; removed: string[]; bytes: number; keptKey?: string }

/** A selected folder's dry-run answer as an offer; none when the machine answered nothing for it or would remove nothing. */
export function folderOffer(path: string, outcomes: readonly WorkspaceOutcome[]): FolderOffer | undefined {
  const o = outcomes.find((x) => x.path === path) ?? (outcomes.length === 1 ? outcomes[0] : undefined);
  if (!o) return undefined;
  if (o.action === 'kept') return { path: o.path, removed: [], bytes: 0, keptKey: keptKey(o.state, o.reason) };
  if (o.action === 'would-remove' && o.removed.length > 0) return { path: o.path, removed: o.removed, bytes: o.freedBytes };
  return undefined;
}

/** Can go at the person's word: nothing would be lost (the grace period is the machine's own pass, not a person's). */
export const removable = (w: Workspace): boolean => w.state === 'cleanable' || w.state === 'waiting';
/** Holds build output that may go on its own, and is not in use. */
export const buildOutputOnly = (w: Workspace): boolean => w.state !== 'in-use' && w.buildOutputBytes > 0;

/** The locale key that says why a workspace stays (its reason, or that an agent works there). */
export function keptKey(state: string, reason: string): string {
  if (state === 'in-use') return 'workspaces-kept-in-use';
  switch (reason) {
    case 'changes': case 'submodules': case 'unmerged': case 'links-moved': case 'moved': case 'git-failed': case 'ignored':
      return `workspaces-kept-${reason}`;
    default: return 'workspaces-kept-other';
  }
}

/** The locale key for a refusal of the listing or the clean-up. */
export function workspacesErrorKey(code: string | undefined): string {
  switch (code) {
    case 'protocol.capability_missing': return 'workspaces-failed-unsupported';
    case 'auth.forbidden': return 'workspaces-failed-forbidden';
    case 'approval.signature_invalid': return 'workspaces-failed-device';
    case 'workspace.unknown': return 'workspaces-failed-unknown';
    case 'node.offline': case 'node.unreachable': case 'node.timeout': return 'workspaces-failed-offline';
    default: return 'workspaces-failed';
  }
}
