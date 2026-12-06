// ADR-0155 slice 2 (t-2128): the owner's grant to the project's leader, as the window builds and signs it. The bytes are the writer's and
// the receiving node's own (`agora_protocol::team_grant`, vectors in schema/fixtures/signing/team-grant-v1.json): the domain
// `agora-team-grant-v1`, a NUL byte, then each field as F(x) (its UTF-8 byte length in decimal, `:`, x). The machine that keeps the
// team checks the signature against its own owner devices before it keeps the grant; a grant gives only the actions it names, to one
// bound run of the leader, until it expires or a later team statement ends it. Pure but for the signature and the nonce.
import type { agora } from '../gen/agora.js';
import type { Device } from './approval';
import { freshNonce } from './quotaShare';
import type { TeamGrantV, TeamMemberV } from './team';
import { uint64 } from './teamActions';

const enc = new TextEncoder();
const DOMAIN = [...enc.encode('agora-team-grant-v1'), 0];
const field = (x: string) => {
  const b = enc.encode(x);
  return [...enc.encode(`${b.length}:`), ...b];
};

/** The actions a grant can give (ADR-0155 decision 3, ADR-0156 decision 10), in the byte order the grant carries them. */
export const GRANT_ACTIONS = ['create', 'give', 'move_on_quota', 'take_back_stale'] as const;
export type GrantAction = (typeof GRANT_ACTIONS)[number];
/** What the window offers by default: create and give, never `move_on_quota`. */
export const DEFAULT_GRANT_ACTIONS: readonly GrantAction[] = ['create', 'give'];
/** The default length of a grant, and the longest the writer keeps. */
export const DEFAULT_GRANT_HOURS = 4;
export const MAX_GRANT_HOURS = 24;
const HOUR_MS = 3_600_000;
/** The capability of a board's writer that keeps the leader's grant and lets the leader give (ADR-0155 slice 2). */
export const LEADER_GIVE_CAPABILITY = 'team.leader_give.v1';

/**
 * Whether the window offers the owner the leader's permission for a board: its writer must keep grants, which is the node's capability for
 * a local board (`writer`) and the hub's for the shared one.
 */
export function grantOffered(board: { writer?: { id: string } }, hubCapabilities: readonly string[],
  nodes: readonly { id: string; capabilities?: readonly string[] }[]): boolean {
  return writerOffers(LEADER_GIVE_CAPABILITY, board, hubCapabilities, nodes);
}

/** ADR-0156 decision 10 (t-2156): the capability of a board's writer that lets a leader whose permission holds `move_on_quota` hand a
 *  held task on at its checkpoint. */
export const MOVE_ON_QUOTA_CAPABILITY = 'team.move_on_quota.v1';

/**
 * Whether the leader's permission may carry `move_on_quota` for a board: its writer keeps the permission and acts on that action, so no
 * owner signs a permission that no machine honours. Never offered by default (`DEFAULT_GRANT_ACTIONS`).
 */
export function moveOnQuotaOffered(board: { writer?: { id: string } }, hubCapabilities: readonly string[],
  nodes: readonly { id: string; capabilities?: readonly string[] }[]): boolean {
  return grantOffered(board, hubCapabilities, nodes) && writerOffers(MOVE_ON_QUOTA_CAPABILITY, board, hubCapabilities, nodes);
}

/** Whether a board's writer lists `capability`: the node's own for a machine's board (`writer`), the hub's for the shared one. */
function writerOffers(capability: string, board: { writer?: { id: string } }, hubCapabilities: readonly string[],
  nodes: readonly { id: string; capabilities?: readonly string[] }[]): boolean {
  if (!board.writer) return hubCapabilities.includes(capability);
  const id = board.writer.id;
  return !!nodes.find((n) => n.id === id)?.capabilities?.includes(capability);
}

/** The actions as the grant carries them: known ones only, sorted by their bytes, without repeats, at least one; `undefined` otherwise. */
export function actionsOf(actions: readonly string[]): GrantAction[] | undefined {
  const known = new Set<string>(GRANT_ACTIONS);
  if (actions.length === 0 || !actions.every((a) => known.has(a))) return undefined;
  // The known actions are ASCII, so their string order is their byte order.
  return GRANT_ACTIONS.filter((a) => actions.includes(a));
}

/** A u64 as the writer reads it back (canonical decimal). */
const u64 = (v: bigint | number | string): string => {
  const n = BigInt(v);
  if (n < 0n || n > 0xffff_ffff_ffff_ffffn) throw new RangeError('u64');
  return n.toString();
};
const lowerHex32 = (hex: string): string => {
  if (!/^[0-9a-f]{32}$/.test(hex)) throw new RangeError('run');
  return hex;
};

export interface GrantFields {
  projectId: string;
  leader: { node: string; agent: string; firstRun: string };
  boundRun: string;
  teamVersion: bigint | number | string;
  actions: readonly GrantAction[];
  includeSkipPermissions: boolean;
  issuedAtMs: number;
  expiresAtMs: number;
  nonce: string;
  signerDeviceId: string;
}

/** The signed bytes of a grant (`agora_protocol::team_grant`). Runs are 32 lowercase hex characters. */
export function grantMessage(g: GrantFields): Uint8Array {
  const parts = [
    g.projectId, g.leader.node, g.leader.agent, lowerHex32(g.leader.firstRun), lowerHex32(g.boundRun), u64(g.teamVersion),
    g.actions.join(','), g.includeSkipPermissions ? '1' : '0', u64(g.issuedAtMs), u64(g.expiresAtMs), g.nonce, g.signerDeviceId,
  ];
  return Uint8Array.from([...DOMAIN, ...parts.flatMap(field)]);
}

const runBytes = (hex: string): Uint8Array => Uint8Array.from(hex.match(/../g) ?? [], (b) => parseInt(b, 16));

export interface GrantRequest {
  /** The folded project id the writer keeps (the team's own `projectId`). */
  projectId: string;
  /** The leader as the writer knows it: its machine, its local agent id (never `node/agent`) and first run. */
  leader: { node: string; agent: string; firstRun: string };
  boundRun: string;
  /** The team version held now: the grant's own statement makes the next one. */
  heldVersion: bigint | number | string;
  actions: readonly string[];
  hours: number;
  includeSkipPermissions: boolean;
}

/**
 * A `TeamGrantSet` that issues or renews the leader's grant, signed by this device, for the board's writer. `undefined` when the actions
 * are not a grant's, the hours are not 1 to 24, the leader's runs are not known, or the held version has no next one.
 */
export async function signGrant(device: Device, r: GrantRequest, nowMs = Date.now(), nonce = freshNonce(),
  subtle: SubtleCrypto = crypto.subtle): Promise<agora.v1.TeamGrantSet.$Properties | undefined> {
  const actions = actionsOf(r.actions);
  if (!actions || !Number.isInteger(r.hours) || r.hours < 1 || r.hours > MAX_GRANT_HOURS) return undefined;
  if (!/^[0-9a-f]{32}$/.test(r.leader.firstRun) || !/^[0-9a-f]{32}$/.test(r.boundRun)) return undefined;
  let held: bigint;
  try { held = BigInt(r.heldVersion); } catch { return undefined; }
  if (held < 0n || held >= 0xffff_ffff_ffff_ffffn) return undefined;
  const fields: GrantFields = {
    projectId: r.projectId, leader: r.leader, boundRun: r.boundRun, teamVersion: held + 1n, actions,
    includeSkipPermissions: r.includeSkipPermissions, issuedAtMs: nowMs, expiresAtMs: nowMs + r.hours * HOUR_MS, nonce,
    signerDeviceId: device.id,
  };
  const signature = new Uint8Array(await subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey,
    grantMessage(fields) as BufferSource));
  return {
    projectId: r.projectId,
    expectedTeamVersion: uint64(held.toString()),
    grant: {
      projectId: r.projectId,
      leader: { nodeId: r.leader.node, agentId: r.leader.agent, firstRunId: runBytes(r.leader.firstRun) },
      boundRunId: runBytes(r.boundRun),
      teamVersion: uint64((held + 1n).toString()),
      actions: [...actions],
      includeSkipPermissions: r.includeSkipPermissions,
      issuedAtMs: uint64(String(nowMs)),
      expiresAtMs: uint64(String(fields.expiresAtMs)),
      nonce,
      signerDeviceId: device.id,
      signature,
    },
  };
}

/** A `TeamGrantSet` that ends the grant in force (not signed: an end only narrows). */
export const endGrant = (projectId: string, heldVersion: bigint | number | string): agora.v1.TeamGrantSet.$Properties =>
  ({ projectId, expectedTeamVersion: uint64(BigInt(heldVersion).toString()), end: true });


/**
 * How the leader's permission stands for the owner: `none`; `other-run` it names a run the leader's role is no longer tied to; `expired`
 * its time has passed (the writer ends it when it sees that); `in-force` otherwise.
 */
export type PermissionState = 'none' | 'in-force' | 'expired' | 'other-run';

export function permissionState(grant: TeamGrantV | undefined, leader: TeamMemberV | undefined, nowMs: number): PermissionState {
  if (!grant || !leader) return 'none';
  if (grant.boundRun !== leader.boundRun) return 'other-run';
  return grant.expiresAtMs <= nowMs ? 'expired' : 'in-force';
}
