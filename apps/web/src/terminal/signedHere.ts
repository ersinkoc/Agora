// t-5452 (agora-ac's N1 on t-3818): what this device signed itself, as it signed it. Extend and the restore card sign a grant again with
// one press, from what the machine lists through the hub; a compromised hub could list a grant it made up under one of the person's
// device ids (a whole machine's reach, say), then "lose" it, and the card would offer to sign it. So each grant this device signs is
// written down here, and only a listed grant that is one of those, exactly, is offered again: the same machine, this device as its
// signer, the same scope, the same commands (as the machine lists them: `shownCommands`) and the same end. Never a wider or a different
// one, and never one another device signed (that device offers its own). Kept in this browser only, as the device's key is; a record goes
// when its grant ends or this window ends it.

import { shownCommands } from './typingGrant';

const KEY = 'agora.typing.signed.v1';
const MAX = 200;

/** One grant, as this device signed it or as a machine lists it. */
export interface SignedGrant { machine: string; signer: string; scope: string; commands: readonly string[]; expiresAtMs: number }

interface Row { m: string; d: string; i: string; s: string; c: string[]; e: number }
type Store = Pick<Storage, 'getItem' | 'setItem'>;

function storage(): Store | undefined {
  try { return window.localStorage; } catch { return undefined; }
}

function read(store: Pick<Storage, 'getItem'> | undefined): Row[] {
  try {
    const rows = JSON.parse(store?.getItem(KEY) ?? '[]') as unknown;
    if (!Array.isArray(rows)) return [];
    return rows.filter((r): r is Row => !!r && typeof r === 'object' && typeof r.m === 'string' && typeof r.d === 'string'
      && typeof r.i === 'string' && typeof r.s === 'string' && Array.isArray(r.c) && r.c.every((x: unknown) => typeof x === 'string')
      && typeof r.e === 'number');
  } catch {
    return [];
  }
}

function write(store: Store | undefined, rows: Row[]): void {
  try { store?.setItem(KEY, JSON.stringify(rows.slice(-MAX))); } catch { /* full or blocked: nothing is offered again, which is safe */ }
}

function sameSet(a: readonly string[], b: readonly string[]): boolean {
  if (a.length !== b.length) return false;
  const x = [...a].sort();
  const y = [...b].sort();
  return x.every((v, i) => v === y[i]);
}

/** Signs with `sign` and writes the grant down as signed on `machine`, before the caller sends it: what is recorded is what was signed
 *  (its end as `signGrant` set it, not the length asked for). */
export async function signRecorded<G extends { grantId: string; scope: string; commands: string[]; expiresAtMs: number; signerDeviceId: string }>(
  machine: string, sign: () => Promise<G>, now: number = Date.now(), store: Store | undefined = storage()): Promise<G> {
  const g = await sign();
  const rows = read(store).filter((r) => r.e > now);
  rows.push({ m: machine, d: g.signerDeviceId, i: g.grantId, s: g.scope, c: [...g.commands], e: g.expiresAtMs });
  write(store, rows);
  return g;
}

/** Forgets the grant `grantId` on `machine`, which this window has just ended. */
export function forgetSigned(machine: string, grantId: string, store: Store | undefined = storage()): void {
  const rows = read(store);
  const kept = rows.filter((r) => !(r.m === machine && r.i === grantId));
  if (kept.length !== rows.length) write(store, kept);
}

/** The commands this device signed `g` with, if it signed exactly this grant: the same machine, signer, scope and end, and the same
 *  commands as signed or as the machine lists them. Extend and the restore card sign these again, never the listed ones: the machine
 *  spells the typing class out (`agent.prompt` among it), and signed by name those reach further than typing (agent-205's F1). */
export function signedAs(g: SignedGrant, store: Pick<Storage, 'getItem'> | undefined = storage()): string[] | undefined {
  if (!g.signer) return undefined;
  const r = read(store).find((x) => x.m === g.machine && x.d === g.signer && x.s === g.scope && x.e === g.expiresAtMs
    && (sameSet(x.c, g.commands) || sameSet(shownCommands(x.c), g.commands)));
  return r ? [...r.c] : undefined;
}

/** Whether this device signed exactly this grant (`signedAs`). */
export function signedHere(g: SignedGrant, store: Pick<Storage, 'getItem'> | undefined = storage()): boolean {
  return signedAs(g, store) !== undefined;
}
