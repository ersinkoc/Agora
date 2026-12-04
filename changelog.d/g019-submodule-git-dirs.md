- Security: the node no longer shows changes, status or diffs for a workspace whose checked-out submodule keeps its Git data
  somewhere other than where Git puts it (a `.git` naming another folder, a `commondir`, or a linked ref). An agent could
  otherwise make the changes view print another repository's commit, or the text of a file it cannot read. Normal submodules
  show their commit changes as before (F2410).
