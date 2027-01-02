// t-19515: gives a closed Office's WebGL context back without holding the page. `loseContext` waits until everything handed to the graphics
// process is drawn. Without a graphics card that is the whole first picture, and the window stood still for it right after a press on
// another place. So the page asks for a fence and looks again until it has passed; then the context goes at once. Making a new context
// waits for the same drawing, so an Office opened again meanwhile starts its own only after that (`whenReleased`).
const LOOK_MS = 100;
/** The longest an Office opened again waits: if the last drawing never ends, it opens all the same. */
export const REOPEN_MS = 5_000;

type Fenced = Pick<WebGL2RenderingContext, 'fenceSync' | 'flush' | 'getSyncParameter' | 'deleteSync' | 'isContextLost'>
  & { readonly [K in 'SYNC_GPU_COMMANDS_COMPLETE' | 'SYNC_STATUS' | 'SIGNALED']: number };

let held = 0;
const waiting = new Set<() => void>();

export function releaseContext(gl: Fenced, lose: () => void): void {
  const fence = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
  gl.flush();
  held++;
  const look = () => {
    if (!gl.isContextLost()) {
      if (fence && gl.getSyncParameter(fence, gl.SYNC_STATUS) !== gl.SIGNALED) { setTimeout(look, LOOK_MS); return; }
      gl.deleteSync(fence);
      lose();
    }
    if (--held === 0) for (const run of [...waiting]) run();
  };
  // A fence is never passed in the task that set it.
  setTimeout(look, LOOK_MS);
}

/** Runs once no closed Office holds a context any more, or after `REOPEN_MS`: now, in the same task, when none does. Returns what takes it
 *  back. */
export function whenReleased(run: () => void): () => void {
  if (held === 0) { run(); return () => {}; }
  const stop = () => { waiting.delete(once); clearTimeout(latest); };
  const once = () => { stop(); run(); };
  const latest = setTimeout(once, REOPEN_MS);
  waiting.add(once);
  return stop;
}
