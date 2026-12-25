- `agora agent pause --all` prepares a machine for a restart: its agents are told to save their work and start nothing new, and once
  they are ready they are stopped. After the restart `agora agent resume --paused` brings them back with their conversations, or they
  go on by themselves when you chose `--after-restart go-on`. `--project ID` pauses the agents of one project, `--cancel` ends a pause.
