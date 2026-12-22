- **On macOS, ending an agent or a job no longer leaves some of its programs running.** A program that macOS runs with special rights, such as
  `top`, was not seen as the agent's and stayed behind; so could a program started in the very moment the agent ended.
  (F517800, F517801)
- **On macOS, an agent that runs as another user is still shown as running after Agora on that machine was killed and started again.**
  Before, Agora forgot it though it still ran. Agora may not end such an agent: **Stop** says at once that it did not work, and you end it
  yourself. (F517800)
