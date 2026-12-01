- Confined agents on Linux and macOS can no longer reach your other terminals. Before, an agent confined to its folder could read what you typed in
  another terminal (another agent's, or your own shell) and write into it. Each confined agent now gets its own terminal and the usual
  device files only. A program that makes a terminal of its own (`tmux`, `script`, `expect`) now fails in a confined agent unless you add
  `sandbox.write = /dev/pts` to the node's policy, which gives every confined agent all your terminals again; `agora doctor` warns about
  that line.
