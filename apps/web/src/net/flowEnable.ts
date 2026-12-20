// t-6005 S5b (ADR-0169 decision 5): the owner's statement that enables a flow for a project, as the window builds and signs it. The bytes
// are the writer's and every node's own (`agora_protocol::flow`, vectors in schema/fixtures/signing/flow-enable-v1.json): the domain
// `agora-flow-enable-v1`, a NUL byte, then each field as F(x) (its UTF-8 byte length in decimal, `:`, x). The bindings are one field of
// their own, each binding framed in it; the flow's text is signed through its SHA-256. Pure but for the hash, the signature and the nonce.
import type { agora } from '../gen/agora.js';
import type { Device } from './approval';
import { freshNonce } from './quotaShare';
import { WIRE_ROLE, type TeamRoleName } from './team';
import { uint64 } from './teamActions';

const enc = new TextEncoder();
const DOMAIN = [...enc.encode('agora-flow-enable-v1'), 0];
const DOMAIN_V2 = [...enc.encode('agora-flow-enable-v2'), 0];
const frame = (b: readonly number[] | Uint8Array): number[] => [...enc.encode(`${b.length}:`), ...b];
const field = (x: string): number[] => frame(enc.encode(x));

/** The capabilities: the board's writer runs flows; a machine gives its agents a flow's work, and runs its checks (each under its policy). */
export const FLOW_CAPABILITY = 'flow.v1';
export const FLOW_SPECIALISTS_CAPABILITY = 'flow.specialists.v1';
export const FLOW_GIVE_CAPABILITY = 'flow.give.v1';
export const FLOW_CHECK_CAPABILITY = 'flow.check.v1';
/** ADR-0169 Amendment D: a writer that keeps several flows per project and reads `agora-flow-enable-v2`. */
export const FLOW_MANY_CAPABILITY = 'flow.many.v1';
/** ADR-0169 Amendment D: the most flows a project keeps in force at once (`agora_core::team::MAX_FLOWS`). */
export const MAX_FLOWS = 8;
/** The budget's defaults (a zero signs as its default) and caps (docs/specs/protocol.md "Flows"). */
export const FLOW_BUDGET_DEFAULT = { tasks: 10, stepsPerTask: 50, checksPerHour: 20 } as const;
export const FLOW_BUDGET_MAX = { tasks: 100, stepsPerTask: 500, checksPerHour: 120 } as const;
/** A flow runs at most this long. */
export const MAX_FLOW_HOURS = 24;
const HOUR_MS = 3_600_000;

/** One of a flow's slots, bound to a team role or to one agent of the team by its identity with its first run (32 lowercase hex). */
export type FlowBindingFields = { slot: string } & ({ role: TeamRoleName } | { agent: { node: string; agent: string; firstRun: string } });

export interface FlowBudgetFields { tasks: number; stepsPerTask: number; checksPerHour: number }

export interface FlowEnableFields {
  projectId: string;
  name: string;
  /** The flow's SHA-256, 64 lowercase hex characters. */
  flowSha256: string;
  /** Sorted by slot, without repeats. */
  bindings: readonly FlowBindingFields[];
  budget: FlowBudgetFields;
  includeSkipPermissions: boolean;
  teamVersion: bigint | number | string;
  issuedAtMs: number;
  expiresAtMs: number;
  nonce: string;
  signerDeviceId: string;
}

const u64 = (v: bigint | number | string): string => {
  const n = BigInt(v);
  if (n < 0n || n > 0xffff_ffff_ffff_ffffn) throw new RangeError('u64');
  return n.toString();
};
const lowerHex = (hex: string, chars: number): string => {
  if (!new RegExp(`^[0-9a-f]{${chars}}$`).test(hex)) throw new RangeError('hex');
  return hex;
};
/** A budget limit as signed: zero is its default. */
const limit = (v: number, fallback: number): string => String(v === 0 ? fallback : v);

/** The signed bytes of a flow's enable statement (`agora_protocol::flow`). */
export function flowEnableMessage(f: FlowEnableFields): Uint8Array {
  return Uint8Array.from([...DOMAIN, ...enableFields(f)]);
}

/** ADR-0169 Amendment D (t-11088): the bytes under `agora-flow-enable-v2` (`agora_protocol::flow::message_v2_of`, vectors in
 * schema/fixtures/signing/flow-enable-v2.json): v1's fields after the v2 domain, then F(hex of the flow it replaces), F("") to add the
 * flow beside the ones in force. Signed only for a writer that agreed `flow.many.v1`. */
export function flowEnableMessageV2(f: FlowEnableFields, replacesFlowSha256: string): Uint8Array {
  const replaces = replacesFlowSha256 === '' ? '' : lowerHex(replacesFlowSha256, 64);
  return Uint8Array.from([...DOMAIN_V2, ...enableFields(f), ...field(replaces)]);
}

function enableFields(f: FlowEnableFields): number[] {
  const bindings = f.bindings.flatMap((b) => frame([
    ...field(b.slot),
    ...('role' in b
      ? [...field('role'), ...field(b.role)]
      : [...field('agent'), ...field(b.agent.node), ...field(b.agent.agent), ...field(lowerHex(b.agent.firstRun, 32))]),
  ]));
  return [
    ...field(f.projectId), ...field(f.name), ...field(lowerHex(f.flowSha256, 64)), ...frame(bindings),
    ...field(limit(f.budget.tasks, FLOW_BUDGET_DEFAULT.tasks)), ...field(limit(f.budget.stepsPerTask, FLOW_BUDGET_DEFAULT.stepsPerTask)),
    ...field(limit(f.budget.checksPerHour, FLOW_BUDGET_DEFAULT.checksPerHour)), ...field(f.includeSkipPermissions ? '1' : '0'),
    ...field(u64(f.teamVersion)), ...field(u64(f.issuedAtMs)), ...field(u64(f.expiresAtMs)), ...field(f.nonce), ...field(f.signerDeviceId),
  ];
}

const hexOf = (b: Uint8Array): string => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');
const bytesOf = (hex: string): Uint8Array => Uint8Array.from(hex.match(/../g) ?? [], (b) => parseInt(b, 16));
const encOrder = (a: string, b: string): number => {
  const x = enc.encode(a), y = enc.encode(b);
  for (let i = 0; i < Math.min(x.length, y.length); i++) if (x[i] !== y[i]) return x[i]! - y[i]!;
  return x.length - y.length;
};

export interface FlowEnableRequestFields {
  /** The folded project id the writer keeps (the team's own `projectId`). */
  projectId: string;
  name: string;
  /** The flow's TOML, exactly as the window drew its steps from. */
  flow: Uint8Array;
  bindings: readonly FlowBindingFields[];
  budget: FlowBudgetFields;
  hours: number;
  /** Optional frozen issue timestamp so signed `expires_at_ms` matches the confirmation display. */
  issuedAtMs?: number;
  includeSkipPermissions: boolean;
  /** The team version held now: the statement makes the next one. */
  heldVersion: bigint | number | string;
  /** ADR-0169 Amendment D (t-11088 c3): signed under `agora-flow-enable-v2` with it: `''` adds the flow beside the flows in force, a hash
   *  (lowercase hex) replaces that one. Absent: today's `agora-flow-enable-v1`, which replaces every flow in force. */
  replaces?: string;
}

export interface SpecialistPin {
  slot: string;
  id: string;
  revision: string;
  /** The current run, distinct from the first run in the agent binding. */
  run: string;
}

export interface SpecialistEnableRequest extends FlowEnableRequestFields {
  pins: readonly SpecialistPin[];
}

/** ADR-0185, agora_protocol::flow::specialist_message. The run is raw bytes, unlike the hex first run. */
export function specialistFlowMessage(fields: FlowEnableFields, pins: readonly SpecialistPin[]): Uint8Array {
  return Uint8Array.from([
    ...enc.encode('agora-flow-specialists-v1'), 0, ...frame(flowEnableMessage(fields)),
    ...pins.flatMap(p => [...field(p.slot), ...field(p.id), ...field(p.revision), ...frame(bytesOf(p.run))]),
  ]);
}

const positiveDecimal = (x: string) => /^[1-9][0-9]{0,19}$/.test(x);
const validName = (s: string) => /^[a-z0-9][a-z0-9._-]{0,63}$/.test(s);
const validId = (s: string) => !!s && enc.encode(s).length <= 512 && !/\p{Cc}/u.test(s);

export async function signSpecialistFlowEnable(device: Device, r: SpecialistEnableRequest, nowMs = Date.now(), nonce = freshNonce(),
  subtle: SubtleCrypto = crypto.subtle): Promise<agora.v1.SpecialistFlowEnable.$Properties | undefined> {
  if (!r.pins.length || r.pins.length > r.bindings.length || r.bindings.length > 32
    || !validId(r.projectId) || !validName(r.name) || !/^[0-9a-f]{32}$/.test(nonce)
    || !Number.isSafeInteger(nowMs) || nowMs < 0 || !Number.isSafeInteger(nowMs + r.hours * HOUR_MS)
    || !device.id || device.id.includes('\0') || enc.encode(device.id).length > 4096
    || (typeof r.heldVersion === 'number' && !Number.isSafeInteger(r.heldVersion))
    || !positiveDecimal(String(r.heldVersion))) return undefined;
  const held = BigInt(r.heldVersion);
  if (r.bindings.some(b => !validName(b.slot) || ('agent' in b && (!validId(b.agent.node) || !validId(b.agent.agent))))) return undefined;
  const pins = r.pins.map(p => ({ ...p })).sort((a, b) => encOrder(a.slot, b.slot));
  if (pins.some((p, i) => p.slot === pins[i - 1]?.slot || !positiveDecimal(p.id) || !positiveDecimal(p.revision)
    || BigInt(p.id) > BigInt(p.revision) || BigInt(p.revision) > held || !/^[0-9a-f]{32}$/.test(p.run)
    || !r.bindings.some(b => b.slot === p.slot && 'agent' in b))) return undefined;
  // Freeze the confirmed inputs before WebCrypto yields to a team change.
  const snapshot = { ...r, flow: new Uint8Array(r.flow), budget: { ...r.budget },
    bindings: r.bindings.map(b => 'agent' in b ? { slot: b.slot, agent: { ...b.agent } } : { ...b }) };
  const enabled = await signStatement(device, snapshot, nowMs, nonce, subtle, pins);
  if (!enabled) return undefined;
  return { ...enabled, pins: pins.map(p => ({
    slot: p.slot, role: { id: uint64(p.id), revision: uint64(p.revision) }, runId: bytesOf(p.run),
  })) };
}

/**
 * A `FlowEnable` for the board's writer, signed by this device. `undefined` when the request cannot be one: no text or a text over 64 KiB,
 * hours not 1 to 24, a budget past its caps, two bindings of one slot, an agent without its first run, or a held version with no next.
 */
export async function signFlowEnable(device: Device, r: FlowEnableRequestFields, nowMs = Date.now(), nonce = freshNonce(),
  subtle: SubtleCrypto = crypto.subtle): Promise<agora.v1.FlowEnable.$Properties | undefined> {
  return signStatement(device, r, nowMs, nonce, subtle);
}

async function signStatement(device: Device, r: FlowEnableRequestFields, nowMs: number, nonce: string, subtle: SubtleCrypto,
  pins?: readonly SpecialistPin[]): Promise<agora.v1.FlowEnable.$Properties | undefined> {
  if (r.flow.length === 0 || r.flow.length > 64 * 1024) return undefined;
  if (!Number.isInteger(r.hours) || r.hours < 1 || r.hours > MAX_FLOW_HOURS) return undefined;
  const b = r.budget;
  const within = (v: number, max: number) => Number.isInteger(v) && v >= 0 && v <= max;
  if (!within(b.tasks, FLOW_BUDGET_MAX.tasks) || !within(b.stepsPerTask, FLOW_BUDGET_MAX.stepsPerTask)
    || !within(b.checksPerHour, FLOW_BUDGET_MAX.checksPerHour)) return undefined;
  const bindings = [...r.bindings].sort((x, y) => encOrder(x.slot, y.slot));
  if (bindings.some((x, i) => i > 0 && x.slot === bindings[i - 1]!.slot)) return undefined;
  if (bindings.some((x) => 'agent' in x && !/^[0-9a-f]{32}$/.test(x.agent.firstRun))) return undefined;
  let held: bigint;
  try { held = BigInt(r.heldVersion); } catch { return undefined; }
  if (held < 0n || held >= 0xffff_ffff_ffff_ffffn) return undefined;
  // A replaced hash is 32 bytes of hex; a pinned enable keeps v1's meaning (it replaces every flow in its own domain).
  if (r.replaces !== undefined && (pins || (r.replaces !== '' && !/^[0-9a-f]{64}$/.test(r.replaces)))) return undefined;
  const sha = new Uint8Array(await subtle.digest('SHA-256', r.flow as BufferSource));
  const fields: FlowEnableFields = {
    projectId: r.projectId, name: r.name, flowSha256: hexOf(sha), bindings, budget: b, includeSkipPermissions: r.includeSkipPermissions,
    teamVersion: held + 1n, issuedAtMs: nowMs, expiresAtMs: nowMs + r.hours * HOUR_MS, nonce, signerDeviceId: device.id,
  };
  const signature = new Uint8Array(await subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey,
    (pins ? specialistFlowMessage(fields, pins) : r.replaces !== undefined ? flowEnableMessageV2(fields, r.replaces) : flowEnableMessage(fields)) as BufferSource));
  return {
    expectedTeamVersion: uint64(held.toString()),
    statement: {
      projectId: r.projectId,
      name: r.name,
      flow: r.flow,
      flowSha256: sha,
      bindings: bindings.map((x) => ('role' in x
        ? { slot: x.slot, role: WIRE_ROLE[x.role] }
        : { slot: x.slot, agent: { nodeId: x.agent.node, agentId: x.agent.agent, firstRunId: bytesOf(x.agent.firstRun) } })),
      budget: { tasks: b.tasks, stepsPerTask: b.stepsPerTask, checksPerHour: b.checksPerHour },
      includeSkipPermissions: r.includeSkipPermissions,
      teamVersion: uint64((held + 1n).toString()),
      issuedAtMs: uint64(String(nowMs)),
      expiresAtMs: uint64(String(fields.expiresAtMs)),
      nonce,
      signerDeviceId: device.id,
      signature,
      ...(r.replaces ? { replacesFlowSha256: bytesOf(r.replaces) } : {}),
    },
  };
}

/** A `FlowStop` of the flow in force, or with a task id of that task's run only (not signed: a stop only narrows). */
export const flowStop = (projectId: string, flowSha256Hex: string, taskId = ''): agora.v1.FlowStop.$Properties =>
  ({ projectId, flowSha256: bytesOf(lowerHex(flowSha256Hex, 64)), taskId });
