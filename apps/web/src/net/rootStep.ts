// ADR-0151 Amendment A (t-6046): the one step left as administrator on a machine whose login services run the root-owned copy of the
// program, as `NodeOnline.root_step_build`/`root_step_command` and the owner's snapshot say it. The person pastes the command into a
// root shell, so the window checks it a third time (after the node and the hub, agent-224's review) and shows nothing unless it is
// exactly the one install of a program named `agora` over the root copy's pinned location. Mirrors `agora_protocol::root_step_kept`.

/** `agora_protocol::ROOT_STEP_PROGRAM`: the one place a root step installs to (rootStep.test.ts checks that the two agree). */
export const ROOT_STEP_PROGRAM = '/usr/libexec/agora-step/agora';
/** `agora_protocol::ROOT_STEP_INSTALL`: the only command before the two paths. */
export const ROOT_STEP_INSTALL = 'sudo install -o root -g root -m 0755 ';
const FROM_NAME = 'agora';
const MAX_BYTES = 4096;
const MAX_BUILD_BYTES = 64;

export interface RootStep { build: string; command: string }

const bytes = (s: string) => new TextEncoder().encode(s).length;
const PART = /^[A-Za-z0-9._-]+$/;
const absolute = (p: string) => p.startsWith('/') && p.length > 1 && p.slice(1).split('/').every((part) => PART.test(part) && part !== '.' && part !== '..');

/** The step as the window keeps it: both parts, the build a version, the command the one install; `undefined` for anything else. */
export function rootStepOf(build: string | null | undefined, command: string | null | undefined): RootStep | undefined {
  const b = build ?? '', c = command ?? '';
  if (!/^[A-Za-z0-9.+-]+$/.test(b) || bytes(b) > MAX_BUILD_BYTES || bytes(b) + bytes(c) > MAX_BYTES) return undefined;
  if (!c.startsWith(ROOT_STEP_INSTALL)) return undefined;
  const rest = c.slice(ROOT_STEP_INSTALL.length);
  const space = rest.indexOf(' ');
  if (space < 0) return undefined;
  const from = rest.slice(0, space), to = rest.slice(space + 1);
  if (!absolute(from) || from.split('/').pop() !== FROM_NAME || to !== ROOT_STEP_PROGRAM) return undefined;
  return { build: b, command: c };
}
