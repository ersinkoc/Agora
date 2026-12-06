- On Windows, `agora confinement prepare-folder <folder>` fits a folder on a data drive (such as `D:`) for sandboxed agents, which were
  refused there: it limits the folder to you, SYSTEM and Administrators and prints what changed, and `--undo` puts the old permissions
  back. Agora never changes a folder's permissions by itself. The refusal and `agora doctor` now say why and name the command (t-2858).
