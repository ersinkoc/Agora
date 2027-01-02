import { PMREMGenerator, type WebGLRenderer } from 'three';
import { RoomEnvironment } from 'three/addons/environments/RoomEnvironment.js';

/** t-19515: how many pixels a side of the room's light has. three makes 256 and nothing smaller, and that was half of the first picture's time
 *  without a graphics card. At 64 no pixel of the Office differs by more than 8 of 255; at 16 the light breaks. */
export const ROOM_LIGHT = 64;

/** three's generator at our size. `_setSize` is its own inner method, there is no open way: `roomLight.test.ts` says when it is gone. */
export class RoomLightGenerator extends PMREMGenerator {
  _setSize() { (this as unknown as { _cubeSize: number })._cubeSize = ROOM_LIGHT; }
}

/** What the Office's surfaces reflect: a plain lit room. */
export function roomLight(renderer: WebGLRenderer) {
  const generator = new RoomLightGenerator(renderer);
  const room = new RoomEnvironment();
  const light = generator.fromScene(room, 0.04);
  room.dispose();
  generator.dispose();
  return light;
}
