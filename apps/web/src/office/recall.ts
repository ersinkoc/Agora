import { ConeGeometry, DynamicDrawUsage, InstancedMesh, MeshBasicMaterial, Object3D, Vector3 } from 'three';
import { placeOnBoardWalk, placeOnRecall, remainingRecall, type GardenPosition, type GardenRoutes } from './garden';
import type { Palette } from './scenery';

export interface RecallCue {
  id: string;
  phase: 'returning' | 'to-board' | 'board';
  task?: string;
}

export const RECALL_LIMIT = 3;
const MARKS = 13;
const SPACING = 0.74;

/** Short trails share one draw call. They sample the same paths the figures walk. */
export class RecallTrail {
  readonly mesh = new InstancedMesh(new ConeGeometry(0.13, 0.32, 4), new MeshBasicMaterial(), RECALL_LIMIT * MARKS);
  private mark = new Object3D();
  private end = new Vector3();
  private heading = new Vector3();
  private up = new Vector3(0, 1, 0);

  constructor() {
    this.mesh.instanceMatrix.setUsage(DynamicDrawUsage);
    this.mesh.frustumCulled = false;
    this.mesh.visible = false;
  }

  begin(palette: Palette) {
    this.mesh.count = 0;
    this.mesh.material.color.copy(palette.accent).lerp(palette.porcelain, palette.daylight ? 0.15 : 0.56);
  }

  add(routes: GardenRoutes, trip: GardenPosition, boardDistance?: number) {
    const remaining = boardDistance === undefined ? remainingRecall(routes, trip) : routes.board.length - boardDistance;
    for (let i = 0; i < MARKS; i++) {
      const from = 0.48 + i * SPACING;
      const to = from + 0.24;
      if (to > remaining) break;
      if (boardDistance === undefined) {
        placeOnRecall(routes, trip, from, this.mark.position);
        placeOnRecall(routes, trip, to, this.end);
      } else {
        placeOnBoardWalk(routes, boardDistance + from, this.mark.position);
        placeOnBoardWalk(routes, boardDistance + to, this.end);
      }
      this.heading.subVectors(this.end, this.mark.position).normalize();
      this.mark.position.y += 0.09;
      this.mark.quaternion.setFromUnitVectors(this.up, this.heading);
      this.mark.updateMatrix();
      this.mesh.setMatrixAt(this.mesh.count++, this.mark.matrix);
    }
  }

  endFrame() {
    this.mesh.visible = this.mesh.count > 0;
    if (this.mesh.visible) this.mesh.instanceMatrix.needsUpdate = true;
  }

  dispose() {
    this.mesh.dispose();
    this.mesh.geometry.dispose();
    this.mesh.material.dispose();
  }
}
