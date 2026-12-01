import { Color, Group, InstancedMesh, Matrix4, Vector3 } from 'three';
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
    // The tint (mixed with the slab) and the two screen indicators; the other parts keep their colours.
    expect(changed).toHaveLength(3);
    expect(changed.filter((c) => c === 'ff8800')).toHaveLength(2);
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
