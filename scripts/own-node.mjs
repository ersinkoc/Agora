// Imported by everything here that starts a node or a hub, through own-git.mjs or scratch-home.mjs (the browser harness has both). In a
// terminal of a real Agora this process has what that node gave its agents and what its supervisor gave the node. A test's node that
// inherits them takes the real program for the one an update swaps and says that it takes updates, which no CI machine does; its agents
// hold the real agent's socket and token. Taken out of this process, they are out of everything it starts. A script that needs one for
// its node names it itself (`startStack({ nodeEnv })`, as e2e-phone does). scripts/check-scratch-home.mjs holds both.
export const OF_A_REAL_NODE = ['AGORA_SUPERVISOR', 'AGORA_SUPERVISOR_PID', 'AGORA_PROGRAM', 'AGORA_AGENT_SOCKET', 'AGORA_REPORT_TOKEN',
  'AGORA_OPEN_URL_SOCKET', 'AGORA_OPEN_URL_TOKEN', 'AGORA_HOOK_CALL', 'AGORA_HOOK_TOOL'];
for (const key of OF_A_REAL_NODE) delete process.env[key];
