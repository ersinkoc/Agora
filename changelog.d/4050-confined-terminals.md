- Linux: a confined agent allowed to make terminals of its own (`sandbox.write = /dev/pts`) can do so again where it has namespaces of
  its own: tmux, `script`, Python's `pty` and node-pty failed there on kernel 7.0. Its own terminal is now made in its own terminal
  space, and keeps its name (t-4050, ADR-0151).
