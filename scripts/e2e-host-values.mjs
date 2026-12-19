// t-10960 (0.3.86/0.3.87's WrongStack host mode, ADR-0190 Amendment A) in a real browser: a terminal agent in host mode says the
// provider, model and effort it runs, and the window's line for it follows, also after it changes them in its own screen.
//   The agent is agora-fake-agent as a host (`--from-agora`, the manifest's `[host]`, as WrongStack's), its run scripted: it reports
//   Anthropic, opus, high; then, once this script writes its gate file, openrouter, sonnet, low.
//   1. The agent's row in the Agents list reads "opus · high" on its second line, and its title holds "Provider:
//      Anthropic · Model: opus · Reasoning effort: high".
//   2. After the change, without a reload: "sonnet · low", with the provider openrouter.
// Only agora-fake-agent is used (never a real WrongStack); see browser-harness.mjs for prerequisites. E2E_SHOTS=<dir> writes
// host-values-e2e-{first,changed}.png, and -failed.png on a failure.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { root, startStack } from './browser-harness.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const shots = process.env.E2E_SHOTS;
if (shots) mkdirSync(shots, { recursive: true });

// The fake agent beside the `agora` the harness runs (AGORA_TEST_BINARY, else AGORA_PERF_BIN), else the repository's debug build.
const bin = process.env.AGORA_TEST_BINARY ?? process.env.AGORA_PERF_BIN;
const fake = join(bin ? join(bin, '..') : join(root, 'target/debug'), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
const work = mkdtempSync(join(tmpdir(), 'hostv-'));
const gate = join(work, 'go');
const script = join(work, 'script.toml');
writeFileSync(script, [
  '[[step]]', 'report = "session_start"', 'provider = "anthropic"', 'model = "opus"', 'effort = "high"',
  '[[step]]', `wait_file = ${JSON.stringify(gate)}`,
  '[[step]]', 'report = "route_changed"', 'state = "working"', 'provider = "openrouter"', 'model = "sonnet"', 'effort = "low"',
  '[[step]]', 'wait_ms = 600000', '',
].join('\n'));
// As crates/agora-node/tests/host_values.rs: the fake host's own kind, started in host mode once the node's probe has answered.
const manifest = [
  'kind = "hosted"', 'display_name = "hosted"', 'version = "1"', 'min_engine = 42',
  '[process]', `launch = ${JSON.stringify([fake, '--host-script', script])}`,
  '[mcp]', 'method = "env"', '[mcp.env]', 'AGORA_MCP_SOCKET = "{socket}"',
  '[host]', 'args = ["--from-agora"]', 'probe = ["--version", "--json"]',
  'version_path = "hostProtocol.version"', 'versions_path = "hostProtocol.agoraVersions"', 'min = 1', '',
].join('\n');

let stack;
try {
  stack = await startStack();
  const { page, run, home, proj, origin, errors } = stack;
  page.setDefaultTimeout(15000);
  writeFileSync(join(home, 'manifests/hosted.toml'), manifest);
  // The node probes a program when a start asks for it; a start before the answer runs as a screen kind (host_values.rs's `start`).
  // Each start here is a new agent; the one whose values reach its row in the Agents list is the host-mode run. The row's line two
  // holds model and effort (`data-agent-model-line`); its title (the tooltip) holds the provider's, model's and effort's words.
  // The script's gate must come within 60 s of a run's start (`wait_file`'s limit), which the 30 s wait here leaves room for.
  let agent;
  await page.goto(`${origin}/#/agents`);
  const row = id => page.locator(`[data-agent-row="laptop/${id}"]`);
  const line = async id => ((await row(id).locator('[data-agent-model-line]').innerText().catch(() => '')).replace(/\s+/g, ' ').trim());
  for (let i = 0; i < 3 && !agent; i++) {
    const id = run(['agent', 'start', 'hosted', '--cwd', proj]).match(/agent-\d+/)?.[0];
    const shown = await page.waitForFunction(id => /\bopus\b/.test(document.querySelector(`[data-agent-row="laptop/${id}"] [data-agent-model-line]`)?.textContent ?? ''), id, { timeout: 30_000 })
      .then(() => true, () => false);
    if (shown) agent = id;
  }
  check(!!agent, `a host-mode agent's row shows what it runs (${agent})`);
  if (!agent) throw new Error('no host-mode run');
  const first = await line(agent);
  check(first === 'opus · high', `its line reads "opus · high" ("${first}")`);
  const named = (await row(agent).getAttribute('title')) ?? '';
  check(named.includes('Provider: Anthropic · Model: opus · Reasoning effort: high'), `and its title says the provider too ("${named}")`);
  if (shots) await page.screenshot({ path: join(shots, 'host-values-e2e-first.png') });

  writeFileSync(gate, '');
  const changed = await page.waitForFunction(id => /\bsonnet\b/.test(document.querySelector(`[data-agent-row="laptop/${id}"] [data-agent-model-line]`)?.textContent ?? ''), agent, { timeout: 30_000 })
    .then(() => true, () => false);
  const after = await line(agent);
  check(changed && after === 'sonnet · low', `after it changes them in its own screen the line follows without a reload ("${after}")`);
  const renamed = (await row(agent).getAttribute('title')) ?? '';
  check(renamed.includes('Provider: openrouter · Model: sonnet · Reasoning effort: low'), `and its title too ("${renamed}")`);
  if (shots) await page.screenshot({ path: join(shots, 'host-values-e2e-changed.png') });
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors[0]}` : ''}`);
} catch (e) {
  check(false, e.message.split('\n')[0]);
  if (shots) await stack?.page.screenshot({ path: join(shots, 'host-values-e2e-failed.png') }).catch(() => {});
} finally {
  await stack?.close();
  rmSync(work, { recursive: true, force: true });
}
process.exit(failed ? 1 : 0);
