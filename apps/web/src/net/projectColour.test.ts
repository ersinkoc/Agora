// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { byCodePoint, defaultMachineColour, MACHINE_COLOURS, type MachineColour } from './machineColour';
import { assignProjectColours, chooseProjectColour, knownProjectIds, parseProjectColours, PROJECT_COLOURS_KEY } from './projectColour';

interface Vectors {
  palette: string[];
  cases: { project: string; colour: string }[];
  fleets: { name: string; projects: string[]; chosen: Record<string, MachineColour>; colours: Record<string, string> }[];
}
const vectors = JSON.parse(readFileSync('../../schema/fixtures/project-colour/vectors.json', 'utf8')) as Vectors;

describe('a project\'s colour (ADR-0113 amendment, t-571)', () => {
  it('is its own hash colour by default, the same as the terminal client\'s (shared vectors)', () => {
    expect(vectors.palette).toEqual([...MACHINE_COLOURS]);
    for (const c of vectors.cases) expect(defaultMachineColour(c.project), c.project).toBe(c.colour);
  });
  it('gives the projects a window knows colours apart where the palette allows, in code point order (shared vectors)', () => {
    for (const f of vectors.fleets) {
      expect(Object.fromEntries(assignProjectColours(f.projects, { v: 1, projects: f.chosen })), f.name).toEqual(f.colours);
    }
  });
  it('orders by code point, not by UTF-16 unit', () => {
    expect(['id:\u{1F600}', 'id:'].sort(byCodePoint)).toEqual(['id:', 'id:\u{1F600}']);
    expect(byCodePoint('a', 'ab')).toBeLessThan(0);
    expect(byCodePoint('b', 'b')).toBe(0);
  });
  it('reads only what it knows from this device\'s choices, and long project ids are kept', () => {
    const long = `github.com/${'o'.repeat(300)}#${'a'.repeat(40)}`;
    const chosen = parseProjectColours(JSON.stringify({ v: 1, projects: { [long]: 'sky', x: 'amber', '': 'teal', y: 3 } }));
    expect(chosen.projects).toEqual({ [long]: 'sky' });
    expect(parseProjectColours(JSON.stringify({ v: 1, machines: { x: 'sky' } })).projects).toEqual({});
    expect(parseProjectColours('[1]').projects).toEqual({});
  });
  it('keeps a choice of a project\'s own colour when another project had it first', () => {
    // Both hash to teal (the vectors' last fleet): the one sorted first shows teal, so the other shows violet until it is chosen.
    const [first, second] = ['id:', 'id:\u{1F600}3'] as const;
    expect(assignProjectColours([first, second], { v: 1, projects: {} }).get(second)).toBe('violet');
    chooseProjectColour(second, 'teal');
    expect(assignProjectColours([first, second]).get(second)).toBe('teal');
    expect(window.localStorage.getItem(PROJECT_COLOURS_KEY)).toContain('teal');
    window.localStorage.clear();
  });
  it('colours the projects a window\'s agents work in, once each', () => {
    expect(knownProjectIds([{ projectId: 'a' }, {}, { projectId: 'b' }, { projectId: 'a' }, { projectId: '' }])).toEqual(['a', 'b']);
    expect(knownProjectIds([
      { projectId: 'github.com/Acme/Repo#root' },
      { projectId: 'github.com/acme/repo#root' },
      { projectId: 'github.com/acme/other#root' },
    ])).toEqual(['github.com/acme/repo#root', 'github.com/acme/other#root']);
  });
  it('keeps a colour after a repository move and prefers an explicit colour at the new id', () => {
    const old = 'github.com/ersinkoc/Agora.git#root';
    const current = 'github.com/agorawing/agora#root';
    expect(assignProjectColours([current], { v: 1, projects: { [old]: 'violet' } }).get(current)).toBe('violet');
    expect(assignProjectColours([current], { v: 1, projects: { [current]: 'sky', [old]: 'violet' } }).get(current)).toBe('sky');
    chooseProjectColour(old, 'mint');
    const stored = JSON.parse(window.localStorage.getItem(PROJECT_COLOURS_KEY)!);
    expect(stored.projects[current]).toBe('mint');
    expect(stored.projects[old]).toBeUndefined();
    window.localStorage.clear();
  });

  it('applies chosen project colours across folded remote case (F517104)', () => {
    const ids = knownProjectIds([
      { projectId: 'github.com/acme/repo#root' },
      { projectId: 'github.com/acme/other#root' },
    ]);
    const assigned = assignProjectColours(ids, {
      v: 1,
      projects: { 'github.com/Acme/Repo#root': 'violet' },
    });
    expect(assigned.get('github.com/acme/repo#root')).toBe('violet');
  });
});
