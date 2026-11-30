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
