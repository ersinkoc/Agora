import { Color, Group, InstancedMesh, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Blocks, desk, type officePalette } from './scenery';
import { avatar } from './avatar';
import type { OfficeAgent } from './model';

// t-635 (white's measurement): a change of an agent's state rebuilt the whole campus, 10–13 ms of drawing at p95 and up to 105 ms.
// Now the desk and the mark that show a state are painted again in place: one instance colour each, no geometry made again.

const tone = (hex: string) => new Color(hex);
const palette = {
  stone: tone('#404040'), litGlass: tone('#ddeeff'), slab: tone('#202020'), shadow: tone('#000000'), wood: tone('#806040'), porcelain: tone('#eeeeee'), lane: tone('#303040'),
  muted: tone('#777777'), line: tone('#444444'), back: tone('#101010'), ink: tone('#ffffff'), houses: [tone('#123456')],
  suit: [tone('#3366cc')],
  states: { working: tone('#0000ff'), 'needs-you': tone('#ff8800'), idle: tone('#888888'), finished: tone('#00aa00'), unknown: tone('#555555') },
} as unknown as ReturnType<typeof officePalette>;
const agent = (state: OfficeAgent['state']): OfficeAgent => ({ id: 'a1', name: 'a1', state });

const colorAt = (mesh: InstancedMesh, i: number) => { const c = new Color(); mesh.getColorAt(i, c); return c.getHexString(); };
const batches = (g: Group) => g.children.filter((c): c is InstancedMesh => c instanceof InstancedMesh);

describe('a change of state is painted in place', () => {
  it('repaints the desk tint and its two state lines, and nothing else', () => {
    const b = new Blocks();
    const g = new Group();
    const paint = desk(b, palette, new Vector3(), agent('working'), true, false);
    b.flush(g);
    const all = batches(g);
    const before = all.map((m) => Array.from({ length: m.count }, (_, i) => colorAt(m, i)));
    paint('needs-you');
    const after = all.map((m) => Array.from({ length: m.count }, (_, i) => colorAt(m, i)));
    const changed = after.flatMap((cols, m) => cols.filter((c, i) => c !== before[m]![i]));
    // The tint (mixed with the slab) and the two glowing lines; the other parts keep their colours.
    expect(changed).toHaveLength(3);
    expect(changed.filter((c) => c === 'ff8800')).toHaveLength(2);
    // Negative control: painting the same state again changes nothing more.
    paint('needs-you');
    expect(all.map((m) => Array.from({ length: m.count }, (_, i) => colorAt(m, i)))).toEqual(after);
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

  it('an offline desk keeps the idle colours whatever the state', () => {
    const b = new Blocks();
    const g = new Group();
    const paint = desk(b, palette, new Vector3(), agent('working'), false, false);
    b.flush(g);
    const snap = () => batches(g).map((m) => Array.from({ length: m.count }, (_, i) => colorAt(m, i)));
    const before = snap();
    paint('needs-you');
    expect(snap()).toEqual(before);
  });
});
