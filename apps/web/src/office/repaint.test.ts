import { AdditiveBlending, Color, Group, InstancedMesh, Matrix4, Vector3, type MeshBasicMaterial } from 'three';
import { describe, expect, it, vi } from 'vitest';
import { Blocks, desk, floorSignal, officeFloor, type officePalette } from './scenery';
import { avatar } from './avatar';
import type { OfficeAgent } from './model';
import { FLOOR_PULSE_MS, FloorPulse } from './floorPulse';

// t-635 (white's measurement): a change of an agent's state rebuilt the whole campus, 10–13 ms of drawing at p95 and up to 105 ms.
// Now the desk and the mark that show a state are painted again in place: one instance colour each, no geometry made again.

const tone = (hex: string) => new Color(hex);
const palette = {
  stone: tone('#404040'), litGlass: tone('#ddeeff'), slab: tone('#202020'), shadow: tone('#000000'), wood: tone('#806040'), porcelain: tone('#eeeeee'), lane: tone('#303040'),
  muted: tone('#777777'), line: tone('#444444'), back: tone('#101010'), ink: tone('#ffffff'), houses: [tone('#123456')],
  lamp: tone('#ffb454'), suit: [tone('#3366cc')],
  states: { working: tone('#0000ff'), 'needs-you': tone('#ff8800'), idle: tone('#888888'), finished: tone('#00aa00'), unknown: tone('#555555') },
} as unknown as ReturnType<typeof officePalette>;
const agent = (state: OfficeAgent['state']): OfficeAgent => ({ id: 'a1', name: 'a1', state });

const colorAt = (mesh: InstancedMesh, i: number) => { const c = new Color(); mesh.getColorAt(i, c); return c.getHexString(); };
const batches = (g: Group) => g.children.filter((c): c is InstancedMesh => c instanceof InstancedMesh);

it('lights online desks in one batch that fades with the windows and switches off by day', () => {
  const b = new Blocks();
  const group = new Group();
  for (const online of [true, false]) desk(b, palette, new Vector3(), agent('working'), online, true);
  b.flush(group);
  const pools = batches(group).filter((mesh) => (mesh.material as MeshBasicMaterial).blending === AdditiveBlending);
  expect(pools).toHaveLength(1);
  const batch = pools[0]!;
  expect(batch.count).toBe(3); // Display, reflected screen light and desk lamp.
  const material = batch.material as MeshBasicMaterial;
  b.setLighting(0.72);
  expect(material.visible).toBe(true);
  const evening = material.opacity;
  expect(evening).toBeGreaterThan(0);
  b.setLighting(1);
  expect(material.opacity).toBeGreaterThan(evening);
  b.setLighting(0);
  expect(material.visible).toBe(false);
  b.dispose();
});

describe('a finished desk shows a tick on its screen (t-6313 step 11)', () => {
  const hidden = (g: Group) => {
    const matrix = new Matrix4();
    let count = 0;
    for (const batch of batches(g)) {
      for (let i = 0; i < batch.count; i++) {
        batch.getMatrixAt(i, matrix);
        if (new Vector3().setFromMatrixScale(matrix).lengthSq() === 0) count++;
      }
    }
    return count;
  };

  it.each([
    { kind: 'codex', terminal: true },
    { kind: 'wrongstack-acp', terminal: false },
    { kind: 'shell', terminal: true },
  ])('shows the tick only while the agent is finished, for $kind', ({ kind, terminal }) => {
    const b = new Blocks();
    const g = new Group();
    const paint = desk(b, palette, new Vector3(), { ...agent('working'), kind, terminal }, true, true);
    b.flush(g);
    // Six pixels on the screen and six on the monitor's back.
    expect(hidden(g)).toBe(12);
    paint('finished');
    expect(hidden(g)).toBe(0);
    paint('needs-you');
    expect(hidden(g)).toBe(12);
    b.dispose();
  });

  it('is shown from the start for an agent that finished, and never on the campus', () => {
    const b = new Blocks();
    const g = new Group();
    desk(b, palette, new Vector3(), agent('finished'), true, true);
    desk(b, palette, new Vector3(3, 0, 0), agent('working'), true, false);
    b.flush(g);
    expect(hidden(g)).toBe(0);
    b.dispose();
  });
});

describe('a change of state is painted in place', () => {
  it.each([
    { kind: 'codex', terminal: true, detail: false },
    { kind: 'codex', terminal: true, detail: true },
    { kind: 'wrongstack-acp', terminal: false, detail: true },
    { kind: 'shell', terminal: true, detail: true },
  ])('repaints only the tint and screen indicators for $kind (detail $detail)', ({ kind, terminal, detail }) => {
    const b = new Blocks();
    const g = new Group();
    const paint = desk(b, palette, new Vector3(), { ...agent('working'), kind, terminal }, true, detail);
    b.flush(g);
    const all = batches(g);
    const before = all.map((m) => Array.from({ length: m.count }, (_, i) => colorAt(m, i)));
    paint('needs-you');
    const after = all.map((m) => Array.from({ length: m.count }, (_, i) => colorAt(m, i)));
    const changed = after.flatMap((cols, m) => cols.filter((c, i) => c !== before[m]![i]));
    // The tint (mixed with the slab), the desk front status strip, and the two screen indicators; the other parts keep their colours.
    expect(changed).toHaveLength(4);
    expect(changed.filter((c) => c === 'ff8800')).toHaveLength(3);
    // Negative control: painting the same state again changes nothing more.
    paint('needs-you');
    expect(all.map((m) => Array.from({ length: m.count }, (_, i) => colorAt(m, i)))).toEqual(after);
  });

  it('uses a tall chat display, a wide terminal and a smaller Shell monitor', () => {
    const dimensions = (kind: string, terminal: boolean | undefined, detail: boolean) => {
      const b = new Blocks();
      const group = new Group();
      desk(b, palette, new Vector3(), { ...agent('working'), kind, terminal }, true, detail);
      b.flush(group);
      const matrix = new Matrix4();
      for (const batch of batches(group)) {
        for (let i = 0; i < batch.count; i++) {
          batch.getMatrixAt(i, matrix);
          if (Math.abs(matrix.elements[14]! + 1.051) < 0.001) {
            const size = new Vector3().setFromMatrixScale(matrix);
            b.dispose();
            return size;
          }
        }
      }
      throw new Error('workstation monitor is missing');
    };
    const terminal = dimensions('codex', undefined, true);
    const chat = dimensions('codex', false, true);
    const shell = dimensions('shell', true, true);
    expect(chat.y).toBeGreaterThan(chat.x);
    expect(terminal.x).toBeGreaterThan(shell.x);
    expect(shell.x).toBeGreaterThan(chat.x);
    expect(dimensions('codex', false, false)).toEqual(dimensions('shell', true, false));
  });

  it('switches the mark between the plain block and "needs you", in the state colour', () => {
    const b = new Blocks();
    const { marker, paint } = avatar(b, palette, agent('working'), 0, true);
    const [alert, plain] = marker.children as InstancedMesh[];
    expect([alert!.visible, plain!.visible]).toEqual([false, true]);
    expect(colorAt(plain!, 0)).toBe('0000ff');
    paint('needs-you');
    expect([alert!.visible, plain!.visible]).toEqual([true, false]);
    expect(colorAt(alert!, 0)).toBe('ff8800');
    expect(colorAt(alert!, 1)).toBe('ff8800');
    paint('idle');
    expect([alert!.visible, plain!.visible]).toEqual([false, true]);
    expect(colorAt(plain!, 0)).toBe('888888');
  });

  it('lights a halo above an agent that needs you, and only a live one', () => {
    const b = new Blocks();
    const { halo, paint } = avatar(b, palette, agent('working'), 0, true);
    expect(halo.visible).toBe(false);
    paint('needs-you');
    expect(halo.visible).toBe(true);
    expect((halo.material as MeshBasicMaterial).color.getHexString()).toBe('ff8800');
    paint('idle');
    expect(halo.visible).toBe(false);
    const offline = avatar(b, palette, agent('needs-you'), 0, false);
    expect(offline.halo.visible).toBe(false);
  });

  it('an offline desk keeps the idle colours whatever the state', () => {
    const b = new Blocks();
    const g = new Group();
    const paint = desk(b, palette, new Vector3(), agent('working'), false, false);
    b.flush(g);
    const snap = () => batches(g).map((m) => Array.from({ length: m.count }, (_, i) => colorAt(m, i)));
    const before = snap();
    paint('needs-you');
    expect(snap()).toEqual(before);
    const matrix = new Matrix4();
    const screen = batches(g).flatMap((mesh) =>
      Array.from({ length: mesh.count }, (_, i) => {
        mesh.getMatrixAt(i, matrix);
        return Math.abs(matrix.elements[14]! + 0.978) < 0.001 ? [mesh.material, colorAt(mesh, i)] : undefined;
      })).find(Boolean);
    expect(screen).toEqual([expect.objectContaining({ type: 'MeshStandardMaterial' }), '101010']);
  });
});

// The Office's legibility pass (2026-12-02): a floor's light strips say its most urgent state, seen from the campus. They are painted
// in place as the agents' states change, as the desks are (t-635): one instance colour per strip, nothing rebuilt.
describe("a floor's light strips follow its agents' states", () => {
  // officeFloor reads many palette entries; every one not named here is one neutral colour.
  const full = new Proxy({ ...palette, daylight: false } as Record<string | symbol, unknown>, {
    get: (target, key) => (key in target ? target[key] : tone('#101010')),
  }) as unknown as ReturnType<typeof officePalette>;
  const floor = (states: OfficeAgent['state'][]) => ({ id: 'f', name: 'f', agents: states.map((state, i) => ({ ...agent(state), id: `a${i}` })), tasks: [] });
  const count = (g: Group, hex: string) => batches(g).reduce((n, m) => n + Array.from({ length: m.count }, (_, i) => colorAt(m, i)).filter((c) => c === hex).length, 0);

  it('says needs you before working, and working before the rest', () => {
    expect(floorSignal(floor(['idle', 'working', 'needs-you']).agents)).toBe('needs-you');
    expect(floorSignal(floor(['idle', 'working', 'finished']).agents)).toBe('working');
    expect(floorSignal(floor(['idle', 'finished', 'unknown']).agents)).toBe('calm');
    expect(floorSignal([])).toBe('calm');
  });

  it('paints the front strip and the window strips again, and nothing else', () => {
    const b = new Blocks();
    const g = new Group();
    const paint = officeFloor(b, full, new Vector3(), floor(['working', 'needs-you']), 2, true, false, tone('#445566'));
    b.flush(g);
    const strips = count(g, 'ff8800');
    // One strip along the open front and one under each of the eleven window bays.
    expect(strips).toBe(12);
    // The project board's "in progress" column is drawn in the working colour too: counted apart from the strips.
    const board = count(g, '0000ff');
    const others = batches(g).map((m) => Array.from({ length: m.count }, (_, i) => colorAt(m, i)).filter((c) => c !== 'ff8800' && c !== '0000ff'));
    paint('working');
    expect([count(g, 'ff8800'), count(g, '0000ff')]).toEqual([0, board + 12]);
    paint('calm');
    expect([count(g, 'ff8800'), count(g, '0000ff')]).toEqual([0, board]);
    paint('needs-you');
    expect([count(g, 'ff8800'), count(g, '0000ff')]).toEqual([12, board]);
    expect(batches(g).map((m) => Array.from({ length: m.count }, (_, i) => colorAt(m, i)).filter((c) => c !== 'ff8800' && c !== '0000ff'))).toEqual(others);
  });

  it('draws the board wall card by card on the floor, and one block a column from farther away (t-2536)', () => {
    const tasks = [0, 1, 2].map((i) => ({ id: `t-${i}`, title: 't', status: 'done' as const, owner: '' }));
    const done = (selected: boolean) => {
      const b = new Blocks();
      const g = new Group();
      // The floor's room details read three house colours.
      const houses = [tone('#123456'), tone('#234567'), tone('#345678')];
      officeFloor(b, new Proxy(full, { get: (target, key) => key === 'houses' ? houses : target[key as keyof typeof full] }),
        new Vector3(), { ...floor([]), tasks }, 0, true, selected, tone('#445566'));
      b.flush(g);
      return count(g, '00aa00');
    };
    // The column's header bar, then its three cards on the floor, or one block standing for them at a distance.
    expect([done(true), done(false)]).toEqual([4, 2]);
  });

  it('repaints only the needs-you strips once per slow tick, with one timer and no geometry change', () => {
    vi.useFakeTimers();
    const redraw = vi.fn();
    const pulse = new FloorPulse(redraw);
    try {
      const blocks = new Blocks();
      const group = new Group();
      const attention = officeFloor(blocks, full, new Vector3(), floor(['needs-you']), 1, true, false, tone('#445566'));
      const working = officeFloor(blocks, full, new Vector3(15, 0, 0), floor(['working']), 1, true, false, tone('#445566'));
      blocks.flush(group);
      const meshes = batches(group);
      const matrices = meshes.map(mesh => mesh.instanceMatrix.version);
      const snapshot = () => meshes.flatMap(mesh => Array.from({ length: mesh.count }, (_, i) => colorAt(mesh, i)));
      const steady = snapshot();
      const dim = tone('#ff8800').multiplyScalar(0.78).getHexString();
      pulse.track(attention, true);
      pulse.track(working, false);
      expect(vi.getTimerCount()).toBe(0);
      pulse.setEnabled(true);
      expect(vi.getTimerCount()).toBe(1);
      vi.advanceTimersByTime(FLOOR_PULSE_MS - 1);
      expect(redraw).not.toHaveBeenCalled();
      vi.advanceTimersByTime(1);
      expect(redraw).toHaveBeenCalledTimes(1);
      const changed = snapshot().filter((color, i) => color !== steady[i]);
      expect(changed).toEqual(Array(12).fill(dim));
      expect(batches(group)).toEqual(meshes);
      expect(meshes.map(mesh => mesh.instanceMatrix.version)).toEqual(matrices);
      vi.advanceTimersByTime(FLOOR_PULSE_MS);
      expect(snapshot()).toEqual(steady);

      // Pausing, hiding or enabling reduced motion uses the same scene gate and restores steady amber.
      vi.advanceTimersByTime(FLOOR_PULSE_MS);
      pulse.setEnabled(false);
      expect(snapshot()).toEqual(steady);
      expect(vi.getTimerCount()).toBe(0);
      expect(redraw).toHaveBeenCalledTimes(4);
      vi.advanceTimersByTime(2 * FLOOR_PULSE_MS);
      expect(redraw).toHaveBeenCalledTimes(4);

      pulse.setEnabled(true);
      attention('working', pulse.track(attention, false));
      expect(vi.getTimerCount()).toBe(0);
      vi.advanceTimersByTime(FLOOR_PULSE_MS);
      expect(redraw).toHaveBeenCalledTimes(4);
      pulse.track(attention, true);
      expect(vi.getTimerCount()).toBe(1);
      pulse.clear();
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      pulse.clear();
      vi.useRealTimers();
    }
  });

  it('an offline floor keeps its grey strips whatever its agents do', () => {
    const b = new Blocks();
    const g = new Group();
    const paint = officeFloor(b, full, new Vector3(), floor(['needs-you']), 1, false, false, tone('#445566'));
    b.flush(g);
    const snap = () => batches(g).map((m) => Array.from({ length: m.count }, (_, i) => colorAt(m, i)));
    expect(count(g, 'ff8800')).toBe(0);
    const before = snap();
    paint('needs-you');
    expect(snap()).toEqual(before);
  });
});
