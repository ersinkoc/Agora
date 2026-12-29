// t-13513 in a real browser: the ring round an agent's logo. A stand-in ACP agent (this file, run with `--acp-stand-in`) begins a tool call
// and gives no other sign, as an agent does whose tool only waits:
//   1. Idle, the ring is still. While the turn runs it turns, in the Agents list and on the agent's tab, and nothing says "quiet".
//   2. After two minutes without a sign the ring stands still and the list says what it waits for and for how long; so does a second window.
//   3. A new sign (the next call) turns it again. The end of the turn stops it.
//   4. With reduced motion nothing turns, and the ring and its word stay.
// Takes about three minutes: the two minutes are the rule's own (net/agentLife.ts). E2E_SHOTS=<dir> writes ring-*.png.
// See browser-harness.mjs for prerequisites.
import { existsSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';

if (process.argv.includes('--acp-stand-in')) await standIn(process.argv.at(-1));
else await main();

async function standIn(sign) {
  const send = (o) => process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', ...o })}\n`);
  let turn, n = 0;
  const call = () => send({ method: 'session/update', params: { sessionId: 's1', update: { sessionUpdate: 'tool_call', toolCallId: `c${++n}`, title: 'Wait', kind: 'execute', status: 'in_progress' } } });
  // What a waiting program's own screen costs: a few redraws a second.
  setInterval(() => { if (turn !== undefined && n === 1 && existsSync(sign)) { send({ method: 'session/update', params: { sessionId: 's1', update: { sessionUpdate: 'tool_call_update', toolCallId: 'c1', status: 'completed' } } }); send({ method: 'session/update', params: { sessionId: 's1', update: { sessionUpdate: 'tool_call', toolCallId: `c${++n}`, title: 'Read', kind: 'read', status: 'in_progress' } } }); } }, 80);
  for await (const line of createInterface({ input: process.stdin })) {
    let m; try { m = JSON.parse(line); } catch { continue; }
    if (m.method === 'initialize') send({ id: m.id, result: { protocolVersion: 1, agentCapabilities: {}, authMethods: [] } });
    else if (m.method === 'session/new') send({ id: m.id, result: { sessionId: 's1' } });
    else if (m.method === 'session/prompt') { turn = m.id; call(); }
    else if (m.method === 'session/cancel') { if (turn !== undefined) send({ id: turn, result: { stopReason: 'cancelled' } }); turn = undefined; }
    else if (m.id !== undefined && m.method) send({ id: m.id, error: { code: -32601, message: 'not here' } });
  }
}

async function main() {
  const { startStack } = await import('./browser-harness.mjs');
  let failed = false, stack;
  const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
  const shots = process.env.E2E_SHOTS;
  try {
    stack = await startStack();
    const { page, run, home, proj, origin, errors } = stack;
    page.setDefaultTimeout(20000);
    const sign = join(home, 'next-call');
    const argv = [process.execPath, fileURLToPath(import.meta.url), '--acp-stand-in', sign];
    writeFileSync(join(home, 'manifests/waits.toml'), `kind = "waits"\ndisplay_name = "waits"\nversion = "1"\nmin_engine = 1\n[structured]\nacp = { argv = ${JSON.stringify(argv)} }\n`);
    const agent = run(['agent', 'start', 'waits', '--cwd', proj]).match(/agent-\d+/)?.[0];
    const row = `[data-agent-row$="/${agent}"]`;
    const list = await page.context().newPage();
    await list.goto(`${origin}/#/`);
    await list.locator(row).first().waitFor({ timeout: 30000 });
    // The ring as it is drawn: its shape, its word and whether an animation of its line runs now.
    const ring = (p, sel = row) => p.evaluate((s) => {
      const r = document.querySelector(`${s} .state-ring`);
      return r && { shape: r.dataset.ring, title: r.title, turns: [...r.querySelectorAll('.state-ring__line')].some((l) => l.getAnimations().some((a) => a.playState === 'running')), note: document.querySelector(`${s} [data-quiet]`)?.textContent ?? '' };
    }, sel);
    const until = async (p, want, ms, sel) => { const end = Date.now() + ms; let r; do { r = await ring(p, sel); if (r && want(r)) return r; await p.waitForTimeout(250); } while (Date.now() < end); return r; };
    const shot = async (p, name) => { if (shots) await p.locator(row).first().screenshot({ path: join(shots, `ring-${name}.png`) }); };
    let r = await until(list, (x) => x.shape === 'idle', 20000);
    check(r?.shape === 'idle' && !r.turns, `an idle agent's ring is still (${JSON.stringify(r)})`);

    // Its pane opens beside the list; a click in the window's first moment is not kept, so it is tried again.
    for (let i = 0; i < 10 && !(await list.locator('[data-pane-head]').count()); i++) { await list.locator(row).first().click(); await list.waitForTimeout(1000); }
    const second = await page.context().newPage();
    await second.goto(`${origin}/#/`);
    await second.locator(row).first().waitFor({ timeout: 30000 });
    await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${agent}`)}`);
    await page.waitForSelector('form textarea', { timeout: 30000 });
    await page.fill('form textarea', 'wait');
    await page.click('button:has-text("Send")');
    r = await until(list, (x) => x.shape === 'working' && x.turns, 20000);
    const began = Date.now();
    check(r?.shape === 'working' && r.turns && r.title === 'Working', `while it works the ring turns in the list (${JSON.stringify(r)})`);
    await shot(list, 'working');
    r = await until(list, (x) => x.shape === 'working', 10000, '[data-pane-head]');
    check(r?.shape === 'working' && r.turns, `and in its pane's head (${JSON.stringify(r)})`);

    await list.waitForTimeout(Math.max(0, 100_000 - (Date.now() - began)));
    r = await ring(list);
    check(r?.shape === 'working' && r.turns && r.note === '', `it still turns after ${Math.round((Date.now() - began) / 1000)} s without a sign (${JSON.stringify(r)})`);
    r = await until(list, (x) => x.shape === 'quiet', 60_000);
    const after = Math.round((Date.now() - began) / 1000);
    check(r?.shape === 'quiet' && !r.turns, `the ring stood still after ${after} s (${JSON.stringify(r)})`);
    check(after >= 118 && after <= 150, 'which is two minutes and at most one tick and one word of the machine more');
    check(/^Running a command, 2 min$/.test(r?.note ?? '') && /2 min$/.test(r?.title ?? ''), 'and the row says what it waits for and for how long');
    await shot(list, 'quiet');
    r = await until(list, (x) => x.shape === 'quiet', 15_000, '[data-pane-head]');
    check(r?.shape === 'quiet' && !r.turns, 'its pane\'s head stands still too');
    r = await until(second, (x) => x.shape === 'quiet', 15_000);
    check(r?.shape === 'quiet' && !r.turns, 'and so does a second window');

    writeFileSync(sign, '');
    r = await until(list, (x) => x.shape === 'working', 15_000);
    check(r?.shape === 'working' && r.turns && r.note === '', `a new sign turns it again (${JSON.stringify(r)})`);
    // WebKit can keep an established WebSocket alive while offline. Stop only the hub this test started.
    if (stack.hubPid) await stack.stopHub();
    else await list.context().setOffline(true);
    r = await until(list, (x) => x.shape === 'away', 60_000);
    check(r?.shape === 'away' && !r.turns && r.title === 'Working', `while the window has no connection the ring claims nothing (${JSON.stringify(r)})`);
    if (stack.hubPid) stack.startHub();
    else await list.context().setOffline(false);
    r = await until(list, (x) => x.shape === 'working' && x.turns, 60_000);
    check(r?.shape === 'working' && r.turns, `and it turns again once it is back (${JSON.stringify(r)})`);
    await list.emulateMedia({ reducedMotion: 'reduce' });
    r = await ring(list);
    check(r?.shape === 'working' && !r.turns && r.title === 'Working', `with reduced motion it is drawn and still (${JSON.stringify(r)})`);
    await list.emulateMedia({ reducedMotion: 'no-preference' });
    await page.click('button[title^="Ends this turn"]');
    r = await until(list, (x) => x.shape !== 'working', 15_000);
    check(r?.shape !== 'working' && !r?.turns, `the end of the turn stops it (${JSON.stringify(r)})`);
    check(errors.length === 0, `no page errors${errors.length ? `: ${errors[0]}` : ''}`);
  } catch (e) {
    console.log('FAIL', e.stack ?? e.message);
    failed = true;
  } finally {
    await stack?.close();
  }
  process.exit(failed ? 1 : 0);
}
