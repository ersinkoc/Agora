// t-19515: gives a closed Office's WebGL context back without holding the page. `loseContext` waits until everything handed to the graphics
// process is drawn. Without a graphics card that is the whole first picture, and the window stood still for it right after a press on
// another place. So the page asks for a fence and looks again until it has passed; then the context goes at once.
const LOOK_MS = 100;

type Fenced = Pick<WebGL2RenderingContext, 'fenceSync' | 'flush' | 'getSyncParameter' | 'deleteSync' | 'isContextLost'>
  & { readonly [K in 'SYNC_GPU_COMMANDS_COMPLETE' | 'SYNC_STATUS' | 'SIGNALED']: number };

export function releaseContext(gl: Fenced, lose: () => void): void {
  const fence = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
  gl.flush();
  const look = () => {
    if (gl.isContextLost()) return;
    if (fence && gl.getSyncParameter(fence, gl.SYNC_STATUS) !== gl.SIGNALED) { setTimeout(look, LOOK_MS); return; }
    gl.deleteSync(fence);
    lose();
  };
  // A fence is never passed in the task that set it.
  setTimeout(look, LOOK_MS);
}
