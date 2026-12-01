- Confined agents on Linux can no longer change what your own git runs. Before, an agent confined to its worktree could write the shared
  `.git` folder of your checkout, its hooks and config included, and your next `git commit` or `git status` there ran what it planted,
  outside the confinement. It now writes only what a commit needs, as on macOS and Windows. So a confined agent on Linux can't delete a
  branch or tag, or change the shared Git config (`git push -u`, `git config`); run those from your own checkout. A hook or setting an
  agent wrote before this change stays: check `.git/hooks` and `.git/config` of checkouts agents worked in.
