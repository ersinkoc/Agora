// What the start window says when a start was refused for a reason without its own handling in App's `launchAgent`: the locale key for
// the refusal's stable code, and the general "did not start" sentence for any other code.

import type { Outcome } from './errorText';

const KEYS: Record<string, string> = {
  'agent.mode_unsupported': 'start-directory-agent-unsupported',
  'approval.signature_invalid': 'approval-not-trusted',
  // t-2937: a trusted device whose folder signature fell outside the machine's time window (one of the two clocks is off).
  'approval.expired': 'approval-clock-off',
  'protocol.capability_missing': 'start-directory-unsupported',
  'agent.kind_unknown': 'start-kind-unknown',
  // #903: the machine cannot find the kind's program (the same check that marks it "not installed").
  'agent.program_missing': 'start-program-missing',
  // t-4575 (Linux): an update replaced the node's program under it; its confined starts need the node restarted. A window built before
  // this code shows it as a start that failed.
  'agent.node_restart_needed': 'start-node-restart-needed',
  'node.resource_limit': 'start-limit',
  // t-13332: `node.resource_limit` with a resource that is the machine's disk (see `refusalCode`).
  'node.resource_limit.disk': 'start-disk-full',
  'node.resource_limit.windows_path': 'start-windows-path',
  // t-591/t-606: an ACP agent nobody signed in, on a machine that cannot sign it in from the window (one that can opens its card).
  'agent.sign_in_required': 'start-needs-sign-in',
  // T16 (F2460): one that signs in only through a browser, which it cannot open there while confined: no card comes. A window built
  // before this code shows it as a start that failed.
  'agent.sign_in_confined': 'start-sign-in-confined',
  // A machine that limits this device to other projects (ADR-0049 T1c); the hub's refusal for the person's role is `ROLE_REFUSAL`.
  'auth.forbidden': 'start-directory-forbidden',
  role: 'start-role',
};

/** The resources of a `node.resource_limit` that are the machine's disk: no room at all, or less free than its policy keeps. */
const DISK = new Set(['disk', 'free_disk_gb']);

/** The window's own reason (never a protocol code: those all hold a dot) for a command the hub refused because of the person's role or
 * projects (ADR-0049): a viewer, or a member outside their projects. Places that keep only a code word it for the person, not a device. */
export const ROLE_REFUSAL = 'role';

/**
 * A refusal's code as the window keeps it, for `command` (its schema name, `AgentLaunch`). The hub refuses a person's command with
 * `auth.forbidden` naming that schema name in `action`; a machine that limits this device to other projects names its own action
 * (`directory`, `grant.create`, `approval.resolve`). So `auth.forbidden` naming `command` becomes `ROLE_REFUSAL`, and anything else
 * keeps its code (#1044).
 */
export function refusalCode(e: unknown, command: string): string | undefined {
  if (typeof e !== 'object' || e === null) return undefined;
  const { code, params } = e as { code?: string; params?: Record<string, string> };
  if ((command === 'AgentLaunch' || command === 'AgentResume') && code === 'node.resource_limit') {
    if (params?.resource === 'windows_path') return 'node.resource_limit.windows_path';
    if (DISK.has(params?.resource ?? '')) return 'node.resource_limit.disk';
  }
  return code === 'auth.forbidden' && params?.action === command ? ROLE_REFUSAL : code;
}

/** The locale key for a refused start's code. */
export const startRefusalKey = (code: string | undefined): string =>
  code !== undefined && Object.prototype.hasOwnProperty.call(KEYS, code) ? KEYS[code] as string : 'start-failed';

/** t-13602: a start's outcome when its refusal has no words of its own here. A start that may have happened says to look before starting
 *  another (a second start would be a second agent). */
export const START_OUTCOME: Outcome = { general: 'start-failed', notDone: 'start-not-started', uncertain: 'start-uncertain', sharedSaysIt: true };
/** t-13602: a refused start with no words of its own here, kept whole so the start window can say what happened. */
export interface StartRefused { readonly refusal: { readonly code: string; readonly params?: Readonly<Record<string, string>>; readonly unanswered?: boolean } }
