// A test's calls on an agent's mesh socket (ADR-0158: only an agent's own processes speak there; the fake adapter's `--relay-session`
// carries the test's connections from inside its tree, on `<home>/r/<agent>.sock`; the agent's own is `<home>/m/<agent>.sock`).
// The relay is an AF_UNIX socket. Node cannot open one by path on Windows (`net.connect(path)` is a named pipe there: ENOTSOCK), so the
// lines go through `agora mesh stdio --socket <path>` as a child process, the same on every system (t-6803).
// Used by e2e-flow, e2e-flow-shared, e2e-team, e2e-machine-board-edit, e2e-review-accept-several and screenshots-office-states.
import { spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * Opens `agent`'s relay socket under `home` with the agora binary `bin`, and does the MCP handshake as `name`.
 * Returns `{ call, tools, tool, close }`: `call(method, params)` gives the raw JSON-RPC reply (`{ error: { message: 'timeout' } }`
 * after 15 s); `tool(name, args)` gives the tool's answer parsed, `{ rpcError }` for a protocol error, `{ error }` for a tool error.
 */
export async function meshRelay(bin, home, agent, name) {
  const relay = join(home, 'r', `${agent}.sock`);
  for (let i = 0; i < 150 && !existsSync(relay); i++) await sleep(100);
  const child = spawn(bin, ['mesh', 'stdio', '--socket', relay], { env: { ...process.env, AGORA_HOME: home }, stdio: ['pipe', 'pipe', 'ignore'], windowsHide: true });
  child.stdin.on('error', () => {});
  const pending = new Map();
  let next = 0;
  createInterface({ input: child.stdout }).on('line', (line) => {
    let reply;
    try { reply = JSON.parse(line); } catch { return; }
    const done = pending.get(reply.id);
    if (done) { pending.delete(reply.id); done(reply); }
  });
  const call = (method, params) => new Promise((resolve) => {
    const id = ++next;
    pending.set(id, resolve);
    child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n');
    setTimeout(() => { if (pending.delete(id)) resolve({ error: { message: 'timeout' } }); }, 15000);
  });
  await call('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name, version: '1' } });
  child.stdin.write(JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }) + '\n');
  return {
    call,
    tools: async () => (await call('tools/list', {})).result?.tools ?? [],
    tool: async (toolName, args = {}) => {
      const r = await call('tools/call', { name: toolName, arguments: args });
      if (r.error) return { rpcError: r.error };
      const text = r.result.content.find((i) => i.type === 'text')?.text;
      let v; try { v = JSON.parse(text); } catch { v = text; }
      return r.result.isError ? { error: v } : v;
    },
    close: () => child.kill(),
  };
}
