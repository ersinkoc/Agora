// ADR-0151 (t-10724): whether a machine's confined agents get a user and mount namespace of their own, as
// `NodeOnline.agent_namespaces`/`agent_namespaces_fix` and the snapshot say it. The fix is a command the owner pastes into a root
// shell, so the window checks it a third time (after the node and the hub) and keeps it only as one of the two commands
// `agora_protocol::agent_namespaces_kept` keeps; anything else is shown as no fix. Mirrors that function.
import { ROOT_STEP_INSTALL, ROOT_STEP_PROGRAM, rootStepOf } from './rootStep';

/** `agora_protocol::ENABLE_NAMESPACES`. */
export const ENABLE_NAMESPACES = ' confinement enable-namespaces ';
const MAX_BYTES = 4096;

export interface AgentNamespaces { code: string; fix?: string }

const bytes = (s: string) => new TextEncoder().encode(s).length;

/** The word as the window keeps it: a code of 1 to 32 of `[a-z_]`, and the fix only beside another code than `on`, as
 *  `sudo <program> confinement enable-namespaces <program>` (one safe path ending in `/agora`, twice) or the root step's install;
 *  `undefined` when there is no code (not known). */
export function agentNamespacesOf(code: string | null | undefined, fix: string | null | undefined): AgentNamespaces | undefined {
  const c = code ?? '', f = fix ?? '';
  if (!/^[a-z_]{1,32}$/.test(c)) return undefined;
  if (c === 'on' || !f || bytes(f) > MAX_BYTES) return { code: c };
  const rest = f.startsWith('sudo ') ? f.slice('sudo '.length) : '';
  const at = rest.indexOf(ENABLE_NAMESPACES);
  const program = at < 0 ? '' : rest.slice(0, at);
  const enable = program !== '' && rest.slice(at + ENABLE_NAMESPACES.length) === program
    && rootStepOf('0', `${ROOT_STEP_INSTALL}${program} ${ROOT_STEP_PROGRAM}`) !== undefined;
  return enable || rootStepOf('0', f) ? { code: c, fix: f } : { code: c };
}
