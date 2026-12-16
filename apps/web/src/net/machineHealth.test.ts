// #1280: the icon bar's machine health comes down to one level from every online machine's figures (ADR-0136).
import { describe, expect, it } from 'vitest';
import { CPU_BUSY, RAM_CRITICAL, RAM_WARN, levelOf, machineHealth, nextCpuStreak, type CpuStreak } from './machineHealth';
import { machineFiguresOf, type MachineFigures, type MachineModel } from './view';

const GB = 1024 ** 3;
const figures = (over: Partial<MachineFigures> = {}): MachineFigures => ({
  cpuCount: 8, cpuBusy: 200, memTotal: 16 * GB, memAvailable: 12 * GB, workspaces: 0, atMs: 1,
  disks: [{ mount: '/', total: 500 * GB, free: 300 * GB, data: true, workspaces: true }], ...over,
});
const machine = (id: string, over: Partial<MachineModel> = {}, f: Partial<MachineFigures> = {}): MachineModel =>
  ({ id, name: id, os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0, machine: figures(f), ...over });
const none: CpuStreak = new Map();

describe('machine health', () => {
  it('is fine when every online machine is, and fills with the highest memory or CPU use', () => {
    const h = machineHealth([machine('a'), machine('b', {}, { cpuBusy: 640 })], none);
    expect(h).toEqual({ level: 'ok', percent: 64, reasons: [] });
  });

  it('says nothing is measured when no online machine reports figures', () => {
    expect(machineHealth([], none).level).toBe('none');
    expect(machineHealth([machine('a', { machine: undefined })], none).level).toBe('none');
    const empty = machine('empty', { machine: machineFiguresOf({ cpuCount: 0, memoryTotalBytes: 0, disks: [] }, 1) });
    expect(machineHealth([empty], none).level).toBe('none');
    // An offline machine's figures are its last ones: they never raise the level.
    const away = machine('a', { online: false }, { memAvailable: 0 });
    expect(machineHealth([away], none).level).toBe('none');
  });

  it('keeps the measured fill and any warning when another machine has no figures', () => {
    const missing = machine('missing', { machine: undefined });
    expect(machineHealth([machine('a'), missing], none)).toEqual({ level: 'partial', percent: 25, reasons: [] });
    expect(machineHealth([missing, machine('b', {}, { memAvailable: 0 })], none).level).toBe('critical');
    expect(machineHealth([machine('a'), { ...missing, online: false }], none).level).toBe('ok');
  });

  it('warns on a low disk or high memory, and is critical when either is almost full', () => {
    const low = machine('low', {}, { disks: [{ mount: '/', total: 500 * GB, free: 4 * GB, data: true, workspaces: false }] });
    expect(machineHealth([low], none)).toMatchObject({ level: 'warn', reasons: [{ machineId: 'low', kind: 'disk-low', mount: '/', free: 4 * GB }] });
    const full = machine('full', {}, { disks: [{ mount: '/data', total: 500 * GB, free: 2 * GB, data: true, workspaces: false }] });
    expect(machineHealth([full], none).level).toBe('critical');
    const used = (percent: number) => machine('m', {}, { memAvailable: 16 * GB * (1 - percent / 100) });
    expect(machineHealth([used(RAM_WARN - 1)], none).level).toBe('ok');
    expect(machineHealth([used(RAM_WARN)], none).reasons[0]).toMatchObject({ kind: 'ram-high', percent: RAM_WARN });
    expect(machineHealth([used(RAM_CRITICAL)], none)).toMatchObject({ level: 'critical', reasons: [{ kind: 'ram-critical' }] });
  });

  it('keeps a low disk apart from high memory and a busy CPU, which are not amber', () => {
    expect(levelOf([])).toBe('ok');
    expect(machineHealth([machine('a', {}, { memAvailable: 16 * GB * 0.15 })], none).level).toBe('busy');
    const both = machine('b', {}, { memAvailable: 16 * GB * 0.15, disks: [{ mount: '/', total: 500 * GB, free: 4 * GB, data: true, workspaces: false }] });
    expect(machineHealth([both], none).level).toBe('warn');
  });

  it('meets a memory limit by the use itself, not by its rounded words', () => {
    const of = (memAvailable: number) => machineHealth([machine('a', {}, { memTotal: 1000, memAvailable })], none);
    expect(of(84).reasons).toMatchObject([{ kind: 'ram-high', percent: 92 }]);
    expect(of(80).reasons).toMatchObject([{ kind: 'ram-critical', percent: 92 }]);
    expect(of(204).reasons).toEqual([]);
    expect(of(200).reasons).toMatchObject([{ kind: 'ram-high', percent: 80 }]);
  });

  it('lists the worst first, across machines', () => {
    const h = machineHealth([
      machine('a', {}, { memAvailable: 16 * GB * 0.15 }),
      machine('b', {}, { disks: [{ mount: '/', total: 100 * GB, free: 1 * GB, data: true, workspaces: false }] }),
    ], none);
    expect(h.reasons.map((r) => `${r.machineId}:${r.kind}`)).toEqual(['b:disk-critical', 'a:ram-high']);
  });

  it('warns on CPU only after two busy readings in a row, so one build does not', () => {
    const busy = (atMs: number, cpuBusy = CPU_BUSY) => [machine('a', {}, { atMs, cpuBusy })];
    let streak = nextCpuStreak(none, busy(1));
    expect(machineHealth(busy(1), streak).reasons).toEqual([]);
    // The same reading again (a later render) moves nothing, and keeps the very same streak.
    expect(nextCpuStreak(streak, busy(1))).toBe(streak);
    streak = nextCpuStreak(streak, busy(2));
    expect(machineHealth(busy(2), streak)).toMatchObject({ level: 'busy', reasons: [{ kind: 'cpu-high', percent: 90 }] });
    // A quiet reading ends it; a busy one after starts over.
    streak = nextCpuStreak(streak, busy(3, 100));
    streak = nextCpuStreak(streak, busy(4));
    expect(machineHealth(busy(4), streak).reasons).toEqual([]);
    // CPU alone is never critical.
    expect(machineHealth(busy(5, 1000), nextCpuStreak(streak, busy(5, 1000))).level).toBe('busy');
  });

  it('forgets a machine that went away', () => {
    const streak = nextCpuStreak(none, [machine('a')]);
    expect(nextCpuStreak(streak, []).size).toBe(0);
  });
});
