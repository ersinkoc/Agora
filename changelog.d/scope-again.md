- Linux: on a busy machine, as right after login, or when another agent failed as it started, agents could run without a systemd scope of
  their own until Agora was restarted, and stopping one could leave programs it had started running. They now get their scope again.
