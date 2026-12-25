import { BoxGeometry, Color, InstancedMesh, Matrix4, MeshBasicMaterial, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Blocks } from './scenery';
import { CAMPUS_DETAIL_LIMIT, CrowdDots, DOT_PARTS, DOT_STATE_PART, fullFigures } from './crowdDots';

const colours = (n: number) => Array.from({ length: n }, (_, i) => ({
  body: new Color(0.1 * i, 0, 0), head: new Color(0, 0.1 * i, 0), state: new Color(0, 0, 0.1 * i),
}));

function crowd(n: number) {
  const parts = CrowdDots.parts(colours(n));
  const mesh = new InstancedMesh(new BoxGeometry(), new MeshBasicMaterial(), parts.length);
  parts.forEach(([, , , , , , color], i) => mesh.setColorAt(i, color));
  return new CrowdDots(mesh);
}

const at = (mesh: InstancedMesh, i: number) => {
  const m = new Matrix4();
  mesh.getMatrixAt(i, m);
  return new Vector3().setFromMatrixPosition(m);
};

describe('the campus crowd in one batch (t-6313 step 8)', () => {
  it('draws figures in full up to the limit, or with a building chosen', () => {
    expect(fullFigures(1, false)).toBe(true);
    expect(fullFigures(CAMPUS_DETAIL_LIMIT, false)).toBe(true);
    expect(fullFigures(CAMPUS_DETAIL_LIMIT + 1, false)).toBe(false);
    expect(fullFigures(12, true)).toBe(true);
  });

  it('has each agent as body, head and state mark, in its colours', () => {
    const parts = CrowdDots.parts(colours(2));
    expect(parts).toHaveLength(2 * DOT_PARTS.length);
    expect(parts[DOT_PARTS.length + DOT_STATE_PART]![6].getHex()).toBe(colours(2)[1]!.state.getHex());
  });

  it('follows a figure: its blocks stand where it stands, turned with it', () => {
    const dots = crowd(2);
    dots.place(1, new Vector3(3, 0.5, -2), 0);
    const body = at(dots.mesh, DOT_PARTS.length);
    expect(body.x).toBeCloseTo(3);
    expect(body.y).toBeCloseTo(0.5 + DOT_PARTS[0].at[1]);
    expect(body.z).toBeCloseTo(-2);
    // The first agent's blocks did not move.
    expect(at(dots.mesh, 0).length()).toBeCloseTo(0);
    // A quarter turn swings the body's width from x to −z, over the same feet.
    dots.place(1, new Vector3(3, 0.5, -2), Math.PI / 2);
    const m = new Matrix4();
    dots.mesh.getMatrixAt(DOT_PARTS.length, m);
    expect(m.elements[0]).toBeCloseTo(0);
    expect(m.elements[2]).toBeCloseTo(-DOT_PARTS[0].size[0]);
    expect(at(dots.mesh, DOT_PARTS.length).x).toBeCloseTo(3);
  });

  it('asks for one upload a frame, and none when nothing moved', () => {
    const dots = crowd(1);
    const before = dots.mesh.instanceMatrix.version;
    dots.flush();
    expect(dots.mesh.instanceMatrix.version).toBe(before);
    dots.place(0, new Vector3(1, 0, 1), 0);
    dots.place(0, new Vector3(2, 0, 1), 0);
    dots.flush();
    expect(dots.mesh.instanceMatrix.version).toBe(before + 1);
  });

  it('paints only the state mark when the state changes', () => {
    const dots = crowd(1);
    const red = new Color(1, 0, 0);
    dots.paint(0, red);
    const got = new Color();
    dots.mesh.getColorAt(DOT_STATE_PART, got);
    expect(got.getHex()).toBe(red.getHex());
    dots.mesh.getColorAt(0, got);
    expect(got.getHex()).toBe(colours(1)[0]!.body.getHex());
  });

  it('is one of the scene blocks\' batches: it shares the figures\' geometry and material and goes with them on a rebuild', () => {
    const b = new Blocks();
    const figure = b.figure([[0, 0, 0, 1, 1, 1, new Color()]]);
    const dots = new CrowdDots(b.figure(CrowdDots.parts(colours(3))));
    expect(dots.mesh.geometry).toBe(figure.geometry);
    expect(dots.mesh.material).toBe(figure.material);
    let batchGone = 0;
    let geometryGone = 0;
    dots.mesh.addEventListener('dispose', () => batchGone++);
    dots.mesh.geometry.addEventListener('dispose', () => geometryGone++);
    b.dispose();
    expect(batchGone).toBe(1);
    expect(geometryGone).toBe(1);
  });
});

it('keeps the working bar in the crowd batch, with the original mark on idle neighbours', () => {
  const dots = crowd(2);
  const position = new Vector3();
  dots.place(0, position, 0, 1, true);
  dots.place(1, position, 0);
  const matrix = new Matrix4();
  const width = (index: number) => {
    dots.mesh.getMatrixAt(index * DOT_PARTS.length + DOT_STATE_PART, matrix);
    return matrix.elements[0]!;
  };
  expect(width(0)).toBeGreaterThanOrEqual(1);
  expect(width(1)).toBeCloseTo(DOT_PARTS[DOT_STATE_PART].size[0]);
  dots.place(0, position, 0);
  expect(width(0)).toBe(width(1));
  expect(dots.mesh.count).toBe(2 * DOT_PARTS.length);
});
