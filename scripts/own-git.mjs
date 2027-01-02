// Imported first by every script here that makes a git repository of its own (t-18770). `GIT_DIR` and its like win over `git -C <dir>`
// and `git init <dir>`: with them set in the caller's environment the scratch repository's commands work on the caller's repository,
// and `git init` writes `core.worktree` into its settings. Taken out of this process, they are out of everything it starts.
// The list is also in the `unset` line of the shell scripts that do the same; scripts/test-own-git.mjs holds both to it.
import './own-node.mjs';
export const ROUTING = ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_COMMON_DIR', 'GIT_OBJECT_DIRECTORY',
  'GIT_ALTERNATE_OBJECT_DIRECTORIES', 'GIT_NAMESPACE'];
for (const key of ROUTING) delete process.env[key];
