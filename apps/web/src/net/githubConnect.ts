// ADR-0172 build step 3 (t-6009): the owner connects a project's GitHub tab through a machine's own `gh` login, read only. The window
// asks each of the project's machines that offers `github.gh_read.v1` for an unsigned plan (which repository its folder's `origin`
// names, read through its `gh`), shows what each answered, and signs exactly the one the person picks (`project-github-connect-v1`;
// vectors in schema/fixtures/signing/, shared with the node). The machine checks the signature, its policy and its own `origin` again,
// then writes the binding. Pure but for the signing.
import { toHex, type Device } from './approval';
import type { MachineModel } from './view';

export const GH_READ_CAPABILITY = 'github.gh_read.v1';

const utf8 = new TextEncoder();
/** `F(x)`: the decimal UTF-8 byte length, `:`, then `x`. */
const field = (x: string) => `${utf8.encode(x).length}:${x}`;

/** `project-github-connect-v1`, one NUL byte, then F(node) F(project) F(repository) F(nonce) F(expiry). */
export function projectGitHubConnectMessage(node: string, project: string, repository: string, nonce: string, expires: number): Uint8Array {
  return utf8.encode('project-github-connect-v1\0' + [node, project, repository, nonce, String(expires)].map(field).join(''));
}

/** The connect's authorization: signed now, valid two minutes (the node takes at most five). */
export async function signGitHubConnect(device: Device, node: string, project: string, repository: string) {
  const nonce = toHex(crypto.getRandomValues(new Uint8Array(16)));
  const expiresAtMs = Date.now() + 120_000;
  const message = projectGitHubConnectMessage(node, project, repository, nonce, expiresAtMs);
  const signature = new Uint8Array(await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message as BufferSource));
  return { deviceId: device.id, nonce, expiresAtMs, signature };
}

/** The machines the window asks for a plan: those the project's folders are on, online, offering the capability; once each, by name. */
export function connectMachines(folderNodes: readonly string[], machines: readonly MachineModel[]): MachineModel[] {
  const on = new Set(folderNodes);
  return machines
    .filter((m) => on.has(m.id) && m.online && !!m.capabilities?.includes(GH_READ_CAPABILITY))
    .sort((a, b) => a.name.localeCompare(b.name));
}

/** What one machine answered: the repository its folder reads, or a stable error code with its parameters. */
export type PlanAnswer =
  | { node: string; state: 'asking' }
  | { node: string; state: 'ready'; repository: string; private: boolean }
  | { node: string; state: 'refused'; code: string; params: Record<string, string> };

/** A refusal the person cannot act on from here and that says nothing about this machine's GitHub login: its folder of the project
 *  has no `origin` at all. Such a machine is left out of the list rather than shown with a reason. */
export const quietRefusal = (a: PlanAnswer): boolean =>
  a.state === 'refused' && a.code === 'github.remote_not_github' && a.params.reason === 'none';
