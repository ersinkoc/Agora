// ADR-0156 slice 1 (t-2286): the owner's quota groups and a project's quota settings, as the window builds and signs them. The bytes are
// the hub's and the node's own (`agora_protocol::quota_share`, vectors in schema/fixtures/signing/quota-share-v1.json): the domain
// `agora-quota-share-v1`, a NUL byte, then the action and its fields, each as F(x) (its UTF-8 byte length in decimal, `:`, x). A machine
// checks a group's signature against its own owner devices before it maps anything; the hub checks a project's. Pure but for the
// signature and the nonce.
import { toHex, type Device } from './approval';

const enc = new TextEncoder();
const DOMAIN = [...enc.encode('agora-quota-share-v1'), 0];
const field = (x: string) => {
  const b = enc.encode(x);
  return [...enc.encode(`${b.length}:`), ...b];
};
const signed = (parts: readonly string[]) => Uint8Array.from([...DOMAIN, ...parts.flatMap(field)]);
/** A signing time as the hub reads it back (a u64 in canonical decimal): a whole, non-negative, safe number. */
const time = (ms: number): string => {
  if (!Number.isSafeInteger(ms) || ms < 0) throw new RangeError('signedAtMs');
  return String(ms);
};

/** The signed bytes of a `QuotaGroupSet` sent to `nodeId` (`group_set_message`). `account` is empty for the machine's default login. */
export const groupSetMessage = (nodeId: string, kind: string, account: string, group: string, signedAtMs: number, nonce: string): Uint8Array =>
  signed(['group-set', nodeId, kind, account, group, time(signedAtMs), nonce]);

/** The signed bytes of a `QuotaGroupClear` sent to `nodeId` (`group_clear_message`). */
export const groupClearMessage = (nodeId: string, kind: string, account: string, signedAtMs: number, nonce: string): Uint8Array =>
  signed(['group-clear', nodeId, kind, account, time(signedAtMs), nonce]);

/** The signed bytes of a `ProjectQuotaSettingsSet` (`project_message`): the routes in the order the message carries them. */
export const projectMessage = (projectId: string, share: boolean, routes: readonly string[], signedAtMs: number, nonce: string): Uint8Array =>
  signed(['project', projectId, share ? 'true' : 'false', String(routes.length), ...routes, time(signedAtMs), nonce]);

/** A group name (and a route that names a group): 1 to 64 of `[a-z0-9-]`, so an email or a display name cannot be one (`is_group_name`). */
export const isGroupName = (name: string): boolean => /^[a-z0-9-]{1,64}$/.test(name);

/** A route a project may use (the hub's rule, `agora_protocol::quota_share` `route_ok`): a group name, or a machine's own entry
 *  `<node_id>/<kind>` with exactly one `/`: the node id 1 to 64 of `[A-Za-z0-9._-]` and not `hub`, the kind 1 to 64 of `[a-z0-9-]`
 *  beginning with a letter or a digit. */
export const isRoute = (route: string): boolean => {
  const at = route.indexOf('/');
  if (at < 0) return isGroupName(route);
  const node = route.slice(0, at), kind = route.slice(at + 1);
  return /^[A-Za-z0-9._-]{1,64}$/.test(node) && node !== 'hub' && /^[a-z0-9][a-z0-9-]{0,63}$/.test(kind);
};

/** The most routes a project lists. */
export const MAX_ROUTES = 64;

/** The routes as the message carries them: checked, sorted by their UTF-8 bytes (as the hub compares them), without repeats, at most
 *  `MAX_ROUTES`. `undefined` when one is not a route or there are too many. */
export function routesOf(routes: readonly string[]): string[] | undefined {
  if (!routes.every(isRoute) || new Set(routes).size > MAX_ROUTES) return undefined;
  const bytes = (s: string) => enc.encode(s);
  const cmp = (a: string, b: string) => {
    const x = bytes(a), y = bytes(b);
    for (let i = 0; i < Math.min(x.length, y.length); i++) if (x[i] !== y[i]) return (x[i] ?? 0) - (y[i] ?? 0);
    return x.length - y.length;
  };
  return [...new Set(routes)].sort(cmp);
}

/** A fresh nonce: 32 lowercase hex characters. */
export const freshNonce = (): string => toHex(crypto.getRandomValues(new Uint8Array(16)));

async function sign(device: Device, message: Uint8Array, subtle: SubtleCrypto): Promise<Uint8Array> {
  return new Uint8Array(await subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message as BufferSource));
}

export interface GroupTarget { nodeId: string; kind: string; account: string }

/** A `QuotaGroupSet` for `target`, signed by this device; sent to `target.nodeId`. `undefined` for a group name that is not one. */
export async function signGroupSet(device: Device, target: GroupTarget, group: string, signedAtMs: number, nonce = freshNonce(),
  subtle: SubtleCrypto = crypto.subtle): Promise<Record<string, unknown> | undefined> {
  if (!isGroupName(group)) return undefined;
  const signature = await sign(device, groupSetMessage(target.nodeId, target.kind, target.account, group, signedAtMs, nonce), subtle);
  return { kind: target.kind, account: target.account, group, signedAtMs, nonce, signerDeviceId: device.id, signature };
}

/** A `QuotaGroupClear` for `target`, signed by this device; sent to `target.nodeId`. */
export async function signGroupClear(device: Device, target: GroupTarget, signedAtMs: number, nonce = freshNonce(),
  subtle: SubtleCrypto = crypto.subtle): Promise<Record<string, unknown>> {
  const signature = await sign(device, groupClearMessage(target.nodeId, target.kind, target.account, signedAtMs, nonce), subtle);
  return { kind: target.kind, account: target.account, signedAtMs, nonce, signerDeviceId: device.id, signature };
}

/** A `ProjectQuotaSettingsSet`, signed by this device; sent to the hub. `undefined` when a route is not one. */
export async function signProjectSettings(device: Device, projectId: string, share: boolean, routes: readonly string[], signedAtMs: number,
  nonce = freshNonce(), subtle: SubtleCrypto = crypto.subtle): Promise<Record<string, unknown> | undefined> {
  const sorted = routesOf(routes);
  if (!sorted) return undefined;
  const signature = await sign(device, projectMessage(projectId, share, sorted, signedAtMs, nonce), subtle);
  return { projectId, share, routes: sorted, signedAtMs, nonce, signerDeviceId: device.id, signature };
}
