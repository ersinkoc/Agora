import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { assignMachineColours, defaultMachineColour, knownMachineIds, MACHINE_COLOURS, parseMachineColours, type MachineColour } from './machineColour';

describe('a machine\'s frame colour (ADR-0113 amendment)', () => {
  it('is its own by default, the same as the terminal client\'s (shared vectors)', () => {
    const v = JSON.parse(readFileSync('../../schema/fixtures/machine-colour/vectors.json', 'utf8')) as { palette: string[]; cases: { machine: string; colour: string }[] };
    expect(v.palette).toEqual([...MACHINE_COLOURS]);
    for (const c of v.cases) expect(defaultMachineColour(c.machine), c.machine).toBe(c.colour);
  });
  it('is never amber or rose (needs you, danger)', () => {
    expect(MACHINE_COLOURS).not.toContain('amber');
    expect(MACHINE_COLOURS).not.toContain('rose');
  });
  it('reads only what it knows from this device\'s choices, and a choice wins over the default', () => {
    const chosen = parseMachineColours(JSON.stringify({ v: 1, machines: { mac: 'violet', win: 'amber', '': 'teal', blackview: 7 } }));
    expect(chosen.machines).toEqual({ mac: 'violet' });
    expect(assignMachineColours(['mac', 'blackview'], chosen).get('mac')).toBe('violet');
    expect(parseMachineColours('{"v":2,"machines":{"mac":"teal"}}').machines).toEqual({});
    expect(parseMachineColours('not json').machines).toEqual({});
    expect(parseMachineColours(null).machines).toEqual({});
  });
  it('gives the machines a window knows colours of their own, apart where the palette allows (shared vectors)', () => {
    const v = JSON.parse(readFileSync('../../schema/fixtures/machine-colour/vectors.json', 'utf8')) as { fleets: { name: string; machines: string[]; chosen: Record<string, MachineColour>; colours: Record<string, string> }[] };
    for (const f of v.fleets) {
      const got = assignMachineColours(f.machines, { v: 1, machines: f.chosen });
      expect(Object.fromEntries(got), f.name).toEqual(f.colours);
    }
  });
  it('colours the machines a window lists and those its agents run on, once each', () => {
    expect(knownMachineIds([{ id: 'a' }, { id: 'b' }], [{ machineId: 'b' }, { machineId: 'c' }, {}])).toEqual(['a', 'b', 'c']);
  });
});
