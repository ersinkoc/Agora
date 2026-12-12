/** t-6313 step 10: the keys that zoom the Office's camera while its canvas has focus, beside OrbitControls' arrows. */
const ZOOM_KEYS: Readonly<Record<string, 1 | -1>> = { '+': 1, '=': 1, PageUp: 1, '-': -1, _: -1, PageDown: -1 };

/** How far one press moves the camera: a quarter nearer, or as much farther. */
export const KEY_ZOOM_STEP = 0.8;

/** 1 to zoom in, -1 to zoom out, undefined for any other key (or one with Ctrl, ⌘ or Alt, which belong to the window). */
export function keyZoom(event: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'altKey'>) {
  if (event.ctrlKey || event.metaKey || event.altKey) return undefined;
  return ZOOM_KEYS[event.key];
}

/** The camera's distance to what it looks at after one press, kept within the controls' limits. */
export function zoomedDistance(distance: number, direction: 1 | -1, min: number, max: number) {
  const next = direction > 0 ? distance * KEY_ZOOM_STEP : distance / KEY_ZOOM_STEP;
  return Math.min(max, Math.max(min, next));
}
