// ADR-0171 (t-5890 step 3): the development page's new folders and clones, with no hub: the demo machines offer both, a folder is
// "made" at once, and a clone sends a few progress lines before it ends. An address with `private` in it ends as the machine's
// refusal of its credentials; a folder named `exists` is one that is there already.
import { CommandError } from './net/live';
import { CloneBoard, FOLDER_CREATE_CAPABILITY, GIT_CLONE_CAPABILITY, type FolderActions } from './net/repoClone';
import { childPath } from './net/directory';
import type { MachineModel } from './net/view';

export const demoCloneBoard = new CloneBoard();

/** The demo machines, each offering new folders and clones. */
export const withFolderActions = (machines: readonly MachineModel[]): MachineModel[] =>
  machines.map((m) => ({ ...m, capabilities: [...(m.capabilities ?? []), FOLDER_CREATE_CAPABILITY, GIT_CLONE_CAPABILITY] }));

const STEPS = ['Cloning into \'{name}\'...', 'remote: Enumerating objects: 1240, done.', 'Receiving objects:  34% (422/1240), 1.10 MiB', 'Receiving objects:  78% (968/1240), 2.40 MiB', 'Resolving deltas: 100% (512/512), done.'];
const running = new Map<string, ReturnType<typeof setInterval>>();
let next = 0;

export const demoFolderActions: FolderActions = {
  board: demoCloneBoard,
  makeFolder: async (_node, parent, name) => {
    if (name === 'exists') throw new CommandError('files.folder_exists', { path: childPath(parent, name) });
    return childPath(parent, name);
  },
  clone: async (node, ask) => {
    const name = ask.name || ask.address.replace(/\.git$/, '').split(/[/:]/).pop() || 'repo';
    const cloneId = `cl-demo-${++next}`;
    const path = childPath(ask.parent, name);
    demoCloneBoard.started(node, cloneId, path);
    let step = 0;
    const timer = setInterval(() => {
      if (ask.address.includes('private') && step === 1) {
        clearInterval(timer);
        demoCloneBoard.finished({ cloneId, nodeId: node, address: 'https://github.com/o/private.git', path, errorCode: 'git.clone_auth', exitCode: 128 });
        return;
      }
      if (step < STEPS.length) {
        const line = (STEPS[step] ?? '').replace('{name}', name);
        demoCloneBoard.progress({ cloneId, nodeId: node, seq: step + 1, line, percent: Number(/(\d+)%/.exec(line)?.[1] ?? 0) });
        step++;
        return;
      }
      clearInterval(timer);
      running.delete(cloneId);
      demoCloneBoard.finished({ cloneId, nodeId: node, address: ask.address, path });
    }, 900);
    running.set(cloneId, timer);
    return { cloneId, path };
  },
  cancelClone: async (node, cloneId) => {
    clearInterval(running.get(cloneId));
    running.delete(cloneId);
    demoCloneBoard.finished({ cloneId, nodeId: node, errorCode: 'git.clone_failed', detail: 'cancelled' });
  },
};
