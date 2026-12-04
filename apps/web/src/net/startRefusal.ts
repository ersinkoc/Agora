// What the start window says when a start was refused for a reason without its own handling in App's `launchAgent`: the locale key for
// the refusal's stable code, and the general "did not start" sentence for any other code.

const KEYS: Record<string, string> = {
  'agent.mode_unsupported': 'start-directory-agent-unsupported',
  'approval.signature_invalid': 'approval-not-trusted',
  'protocol.capability_missing': 'start-directory-unsupported',
  'agent.kind_unknown': 'start-kind-unknown',
  // #903: the machine cannot find the kind's program (the same check that marks it "not installed").
  'agent.program_missing': 'start-program-missing',
  'node.resource_limit': 'start-limit',
  // t-591/t-606: an ACP agent nobody signed in, on a machine that cannot sign it in from the window (one that can opens its card).
  'agent.sign_in_required': 'start-needs-sign-in',
  // T16: one that signs in only through a browser, which it cannot open there while confined: no card comes (`SIGN_IN_CONFINED`).
  'sign-in-confined': 'start-sign-in-confined',
  // A machine that limits this device to other projects (ADR-0049 T1c); the hub's refusal for the person's role is `ROLE_REFUSAL`.
  'auth.forbidden': 'start-directory-forbidden',
  role: 'start-role',
};

/** The window's own reason (never a protocol code: those all hold a dot) for a command the hub refused because of the person's role or
 * projects (ADR-0049): a viewer, or a member outside their projects. Places that keep only a code word it for the person, not a device. */
export const ROLE_REFUSAL = 'role';

/** The window's own reason for `agent.sign_in_required` with `how = confined`: the machine keeps no sign-in for it (T16: every method
 * the agent offers opens a browser, which a confined agent cannot open there), so the start window says why instead of waiting for a
 * card that never comes. */
export const SIGN_IN_CONFINED = 'sign-in-confined';

/**
 * A refusal's code as the window keeps it, for `command` (its schema name, `AgentLaunch`). The hub refuses a person's command with
 * `auth.forbidden` naming that schema name in `action`; a machine that limits this device to other projects names its own action
 * (`directory`, `grant.create`, `approval.resolve`). So `auth.forbidden` naming `command` becomes `ROLE_REFUSAL`, a sign-in refused as
 * confined becomes `SIGN_IN_CONFINED`, and anything else keeps its code (#1044).
 */
export function refusalCode(e: unknown, command: string): string | undefined {
  if (typeof e !== 'object' || e === null) return undefined;
  const { code, params } = e as { code?: string; params?: Record<string, string> };
  if (code === 'agent.sign_in_required' && params?.how === 'confined') return SIGN_IN_CONFINED;
  return code === 'auth.forbidden' && params?.action === command ? ROLE_REFUSAL : code;
}

/** The locale key for a refused start's code. */
export const startRefusalKey = (code: string | undefined): string =>
  code !== undefined && Object.prototype.hasOwnProperty.call(KEYS, code) ? KEYS[code] as string : 'start-failed';
