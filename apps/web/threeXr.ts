// three's renderer brings its headset part (VR and AR, `WebXRManager`) whether a scene uses it or not. The Office is drawn in the window
// only, so the build puts an empty one in its place: what the renderer asks of it, answered as the real one answers while no headset is
// in use (t-18936). `threeXr.test.ts` holds the two to the same answers.

const CLASS = /^class WebXRManager extends EventDispatcher \{\n[\s\S]*?^\}\n/gm;

const STAND_IN = `class WebXRManager extends EventDispatcher {
	constructor() {
		super();
		this.enabled = false;
		this.isPresenting = false;
		this.cameraAutoUpdate = true;
	}
	getEnvironmentBlendMode() {}
	hasDepthSensing() { return false; }
	getDepthSensingMesh() { return null; }
	updateCamera() {}
	getCamera() {}
	setAnimationLoop() {}
	dispose() {}
}
`;

/** What the renderer may ask of it: the stand-in's own, and the event methods every `EventDispatcher` has. */
export const ANSWERED = ['addEventListener', 'cameraAutoUpdate', 'dispose', 'enabled', 'getCamera', 'getDepthSensingMesh', 'getEnvironmentBlendMode',
  'hasDepthSensing', 'isPresenting', 'removeEventListener', 'setAnimationLoop', 'updateCamera'];

/** What the code outside the class asks of it. */
export const asked = (code: string): string[] => [...new Set([...code.matchAll(/\bxr\.(\w+)/g)].map((m) => m[1] as string))].sort();

/** three's renderer file with the empty one. Throws when three no longer writes its own as this reads it, or asks for something new. */
export function withoutXr(source: string): string {
  const code = source.replace(/\r\n/g, '\n');
  const found = code.match(CLASS) ?? [];
  const rest = code.replace(CLASS, '');
  const unknown = asked(rest).filter((name) => !ANSWERED.includes(name));
  if (found.length !== 1 || !/\bthis\.setAnimationLoop = /.test(found[0]!) || rest.split('new WebXRManager(').length !== 2 || unknown.length) {
    throw new Error(`three-xr: found ${found.length} headset part(s)${unknown.length ? `, and the renderer asks for ${unknown.join(', ')}` : ''}; look at the new three`);
  }
  return code.replace(CLASS, () => STAND_IN);
}
