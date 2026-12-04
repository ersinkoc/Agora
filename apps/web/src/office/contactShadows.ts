import { Matrix4, type InstancedMesh } from 'three';
import { DESK_MAT_TOP, FLOOR_D, FLOOR_W, type WalkObstacle } from './floorPlan';
import { GARDEN_Y, gardenLayout } from './garden';

interface Receiver {
  minX: number;
  maxX: number;
  minZ: number;
  maxZ: number;
  routeY: number;
  shadowY: number;
}

export interface ContactSurfaces { floor: Receiver; garden: Receiver }

export function overGardenDeck(x: number, routeY: number, z: number, { garden }: ContactSurfaces) {
  return Math.abs(routeY - garden.routeY) < 0.001 &&
    x >= garden.minX && x <= garden.maxX && z >= garden.minZ && z <= garden.maxZ;
}

function receiver(x: number, z: number, w: number, d: number, routeY: number, shadowY: number): Receiver {
  return { minX: x - w / 2, maxX: x + w / 2, minZ: z - d / 2, maxZ: z + d / 2, routeY, shadowY };
}

/** The exposed office floor and the raised garden deck receive shadows from their own path. */
export function contactSurfaces(
  floor: { x: number; y: number; z: number }, lot: { x: number; z: number }, deck: WalkObstacle = gardenLayout(0).deck,
): ContactSurfaces {
  return {
    floor: receiver(floor.x, floor.z, FLOOR_W - 0.19, FLOOR_D - 0.18, floor.y, floor.y + DESK_MAT_TOP + 0.004),
    garden: receiver(lot.x + deck.x, lot.z + deck.z, deck.width, deck.depth, GARDEN_Y, GARDEN_Y),
  };
}

export class ContactShadows {
  private matrix = new Matrix4();
  private dirty = false;

  constructor(readonly mesh: InstancedMesh) {}

  place(index: number, x: number, routeY: number, z: number, surface: ContactSurfaces) {
    // Use the unanimated path height. In the lift, there is no horizontal receiver at the robot's feet.
    const ground = Math.abs(routeY - surface.floor.routeY) < 0.001 ? surface.floor
      : Math.abs(routeY - surface.garden.routeY) < 0.001 ? surface.garden : undefined;
    if (ground) {
      // Keep the entire soft ellipse over the deck near an open edge.
      const centerX = x + 0.10;
      const centerZ = z - 0.08;
      const rx = Math.min(0.70, centerX - ground.minX, ground.maxX - centerX);
      const rz = Math.min(0.59, centerZ - ground.minZ, ground.maxZ - centerZ);
      if (rx > 0.04 && rz > 0.04) {
        this.write(index, centerX, ground.shadowY, centerZ, rx * 2, rz * 2);
        return;
      }
    }
    this.write(index, 0, 0, 0, 0, 0);
  }

  private write(index: number, x: number, y: number, z: number, w: number, d: number) {
    const data = this.mesh.instanceMatrix.array;
    const start = index * 16;
    if (data[start] === Math.fround(w) && data[start + 10] === Math.fround(d) &&
      data[start + 12] === Math.fround(x) && data[start + 13] === Math.fround(y) && data[start + 14] === Math.fround(z)) return;
    this.mesh.setMatrixAt(index, this.matrix.makeScale(w, 1, d).setPosition(x, y, z));
    this.dirty = true;
  }

  flush() {
    if (!this.dirty) return;
    this.mesh.instanceMatrix.needsUpdate = true;
    this.dirty = false;
  }
}
