import { diskLevel, type MachineModel } from './view';

// t-1796985761731023: the icon bar's machine health ring. Every online machine's figures (ADR-0136) come down to one level, the fill
// of the ring and the reasons in words. It is read from what the window already holds: no request, no timer. Offline machines are left
// out: their figures are their last ones, and Machines shows them with when they were measured.

export type HealthLevel = 'none' | 'ok' | 'warn' | 'critical';
/** `machineId` groups a machine's reasons; `machine` is its name, for words. */
export type HealthReason = { machineId: string; machine: string } & (
  | { kind: 'disk-low' | 'disk-critical'; mount: string; free: number }
  | { kind: 'ram-high' | 'ram-critical'; percent: number }
  | { kind: 'cpu-high'; percent: number });
export interface MachineHealth {
  level: HealthLevel;
  /** The highest memory or CPU use of an online machine, 0..100: the ring's fill. */
  percent: number;
  /** Worst first. */
  reasons: HealthReason[];
}

/** Memory use from which a machine is a warning, and from which it is critical (percent of its memory in use). */
export const RAM_WARN = 80;
export const RAM_CRITICAL = 92;
/** CPU use (permille) that counts as busy; a machine warns only when two readings in a row were (`cpuStreak`), so one build does not. */
export const CPU_BUSY = 900;

/** The last CPU reading of each machine and whether the one before it was busy too: one entry per machine, replaced on each reading. */
export type CpuStreak = ReadonlyMap<string, { atMs: number; busy: boolean; sustained: boolean }>;

/** The streak after `machines`' figures: a reading newer than the last one moves it on; the same reading keeps it as it was. */
export function nextCpuStreak(previous: CpuStreak, machines: readonly MachineModel[]): CpuStreak {
  let changed = false;
  const next = new Map<string, { atMs: number; busy: boolean; sustained: boolean }>();
  for (const m of machines) {
    const f = m.machine;
    if (!f || f.cpuCount === 0) continue;
    const before = previous.get(m.id);
    if (before && before.atMs === f.atMs) { next.set(m.id, before); continue; }
    const busy = f.cpuBusy >= CPU_BUSY;
    next.set(m.id, { atMs: f.atMs, busy, sustained: busy && !!before?.busy });
    changed = true;
  }
  return changed || next.size !== previous.size ? next : previous;
}

const RANK: Record<HealthReason['kind'], number> = { 'disk-critical': 0, 'ram-critical': 1, 'disk-low': 2, 'ram-high': 3, 'cpu-high': 4 };
export const CRITICAL = new Set<HealthReason['kind']>(['disk-critical', 'ram-critical']);

export function machineHealth(machines: readonly MachineModel[], cpu: CpuStreak): MachineHealth {
  const reasons: HealthReason[] = [];
  let percent = 0;
  let measured = false;
  for (const m of machines) {
    const f = m.machine;
    if (!m.online || !f) continue;
    measured = true;
    for (const d of f.disks) {
      const level = diskLevel(d);
      if (level !== 'ok') reasons.push({ machineId: m.id, machine: m.name, kind: level === 'critical' ? 'disk-critical' : 'disk-low', mount: d.mount, free: d.free });
    }
    if (f.memTotal > 0) {
      const ram = Math.round(((f.memTotal - f.memAvailable) / f.memTotal) * 100);
      percent = Math.max(percent, ram);
      if (ram >= RAM_CRITICAL) reasons.push({ machineId: m.id, machine: m.name, kind: 'ram-critical', percent: ram });
      else if (ram >= RAM_WARN) reasons.push({ machineId: m.id, machine: m.name, kind: 'ram-high', percent: ram });
    }
    if (f.cpuCount > 0) {
      const busy = Math.round(f.cpuBusy / 10);
      percent = Math.max(percent, busy);
      if (cpu.get(m.id)?.sustained) reasons.push({ machineId: m.id, machine: m.name, kind: 'cpu-high', percent: busy });
    }
  }
  reasons.sort((a, b) => RANK[a.kind] - RANK[b.kind]);
  const level: HealthLevel = !measured ? 'none' : reasons.some((r) => CRITICAL.has(r.kind)) ? 'critical' : reasons.length > 0 ? 'warn' : 'ok';
  return { level, percent: Math.min(100, Math.max(0, percent)), reasons };
}
