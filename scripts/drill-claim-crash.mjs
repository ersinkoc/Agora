// t-19468, by hand: a machine's node is killed (kill -9) while the hub's answer to its claim is on the way. Its next start must give the
// claim back, and the agent, which lives on in the keeper, must never hear of the task by it.
// A relay between the machine and the hub holds every byte for a while, each way, so the moment is certain: another machine sees the card
// claimed, and the answer is still in the relay. Real processes, scratch homes, loopback, agora-fake-agent; signals go to one pid only, the
// node this script's own supervisor started.
//   AGORA_TEST_BINARY=<agora, its agora-fake-agent beside it> AGORA_TEST_WEB=<dist> PW_DIR=… CHROME=… node scripts/drill-claim-crash.mjs
// DRILL_EXPECT=stays: the control, with a program from before t-19468: the same must leave the card claimed, or this proves nothing.
// DRILL_RUNS: how often (3).
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { connect, createServer } from 'node:net';
import { join } from 'node:path';
import { isMainThread, parentPort, Worker, workerData } from 'node:worker_threads';
import { flowStage, sleep, until } from './flow-stage.mjs';

const WAY_MS = 1500;
const stays = process.env.DRILL_EXPECT === 'stays';
const runs = Number(process.env.DRILL_RUNS ?? 3);

/**
 * A relay to `port`: each byte arrives `WAY_MS` late, in order; `cut` forgets what is on the way and ends the lines. In a thread of its own:
 * the script's calls of `agora` stand still until they answer, and some of them go through here.
 */
if (!isMainThread) {
  const lines = new Set();
  const server = createServer((a) => {
    const b = connect(workerData.port, '127.0.0.1');
    const line = { down: 0, cut: false };
    lines.add(line);
    line.end = () => { line.cut = true; lines.delete(line); a.destroy(); b.destroy(); };
    const later = (work) => setTimeout(() => { if (!line.cut) work(); }, WAY_MS);
    a.on('data', (d) => later(() => b.write(d)));
    b.on('data', (d) => { line.down += d.length; later(() => { line.down -= d.length; a.write(d); }); });
    for (const s of [a, b]) { s.on('error', () => {}); s.on('close', () => later(() => line.end())); }
  });
  server.listen(0, '127.0.0.1', () => parentPort.postMessage(server.address().port));
  parentPort.on('message', () => { let down = 0; for (const l of [...lines]) { down += l.down; l.end(); } parentPort.postMessage(down); });
}
async function slowRelay(port) {
  const worker = new Worker(new URL(import.meta.url), { workerData: { port } });
  const said = () => new Promise((done, no) => { worker.once('message', done); worker.once('error', no); });
  return {
    port: await said(),
    /** Cuts every line; how many bytes of the hub's were still on the way to the machine. */
    cut: () => { const down = said(); worker.postMessage('cut'); return down; },
    close: () => worker.terminate(),
  };
}

if (isMainThread) await drill();

async function drill() {
  let relay;
  const stage = await flowStage({
    name: 'drill-claim-crash', machines: ['alpha', 'beta'], policy: () => '',
    through: async (id, port) => { if (id === 'alpha') relay = await slowRelay(port); return relay && id === 'alpha' ? relay.port : port; },
  });
  const { page, nodes, check, start, tool, prompts, openBoard, finish } = stage;
  try {
    const alpha = nodes.get('alpha');
    const given = start('alpha'), looker = start('beta');
    const agent = given.split('/')[1];
    const rows = () => { try { return JSON.parse(readFileSync(join(alpha.home, 'data/untyped-gives.json'), 'utf8')).gives ?? []; } catch { return []; } };
    const asked = () => rows().filter((r) => r.digest);
    /** The node of alpha's home as `run/node.version` names it, and only while it is a child of that home's own supervisor. */
    const nodePid = () => {
      const named = (file, at) => Number(readFileSync(join(alpha.home, 'run', file), 'utf8').trim().split(/\s+/)[at]);
      const pid = named('node.version', 1), supervisor = named('node.lock', 0);
      const [, parent, args] = /^\s*(\d+)\s+(.*)$/s.exec(execFileSync('ps', ['-o', 'ppid=,args=', '-p', String(pid)]).toString()) ?? [];
      if (!(pid > 1) || Number(parent) !== supervisor || !args.includes(' node ')) throw new Error(`not the node: ${pid}, child of ${parent}, ${args}`);
      return pid;
    };
    const card = async (id) => (await tool(looker, 'task_list', { task_id: id }))?.[0];
    const lives = () => alpha.cli(['agent', 'list']).split('\n').find((l) => l.includes(agent)) ?? '';
    const give = async (title) => {
      await openBoard();
      await page.getByRole('button', { name: `Give to an agent: “${title}”` }).first().click({ timeout: 30000 });
      const dialog = page.locator('[data-give-dialog]');
      await dialog.locator(`[data-agent-id="${given}"] button`).first().click({ timeout: 30000 });
      await dialog.getByRole('button', { name: 'Give the task', exact: true }).click();
    };

    // A run that missed the moment proves nothing either way: it is counted with its reason, and another is made in its place.
    const out = [];
    for (let n = 1; n <= runs + out.length; n++) {
      const title = `Crash ${n}`;
      // The board must be the hub's, or there is no claim to lose. A card made before the hub called the project shared moves there with a
      // new number, so it is looked up by its title, and by the agent of the other machine: only the hub's board shows it there.
      let made;
      await until(async () => (await tool(looker, 'task_create', { title }))?.task_id, 30000);
      check(await until(async () => {
        const found = await tool(given, 'task_list', {}).catch(() => []);
        made = Array.isArray(found) ? found.find((t) => t.title === title && t.status === 'open')?.task_id : undefined;
        return made;
      }, 60000), `run ${n}: the card is on the shared board`);
      await give(title);
      const claimed = await until(async () => { for (let i = 0; i < 20; i++) { if ((await card(made))?.status === 'claimed') return true; await sleep(50); } return false; }, 30000);
      const shown = claimed ? '' : (await page.locator('[data-give-dialog]').innerText({ timeout: 500 }).catch(() => 'nothing')).replace(/\s+/g, ' ');
      const before = asked().length;
      const pid = nodePid();
      process.kill(pid, 'SIGKILL');
      const lost = await relay.cut();
      if (!claimed || lost === 0) {
        out.push(`run ${n}: ${claimed ? 'the answer had arrived' : `the hub stored no claim; the window said: ${shown}`}`);
        console.log(`out  ${out.at(-1)}`);
        if (out.length > 3) throw new Error('too many runs missed the moment');
        await until(() => { try { return nodePid() !== pid && lives() !== ''; } catch { return false; } }, 60000);
        continue;
      }
      check(true, `run ${n}: the hub stored the claim, and its answer was still on the way (${lost} bytes)`);
      check(before === (stays ? 0 : 1), `run ${n}: ${before} row(s) on the disk named the claim at the kill`);
      check(await until(() => { try { return nodePid() !== pid; } catch { return false; } }, 60000), `run ${n}: its supervisor started the node again`);
      check(await until(() => { try { return lives() !== ''; } catch { return false; } }, 60000), `run ${n}: the node answers, with the agent: ${lives().replace(/\s+/g, ' ').trim()}`);
      if (stays) {
        await sleep(120000);
        const now = await card(made);
        check(now?.status === 'claimed', `run ${n}: two minutes later the card still stands with the agent (${now?.status})`);
      } else {
        const began = Date.now();
        check(await until(async () => (await card(made))?.status === 'open', 120000), `run ${n}: the card is open again after ${((Date.now() - began) / 1000).toFixed(1)} s`);
        check(await until(() => asked().length === 0, 20000), `run ${n}: no row names the claim any more`);
      }
      check(prompts(given, title) === 0, `run ${n}: the agent heard nothing of it`);
      if (!stays) {
        await give(title);
        check(await until(() => prompts(given, title) === 1, 60000), `run ${n}: given once more, it hears of it once (${prompts(given, title)})`);
        await sleep(3000);
        check(prompts(given, title) === 1 && (await card(made))?.status === 'claimed', `run ${n}: and the card is its own`);
        check(asked().length === 0, `run ${n}: nothing of that give stays on the disk`);
      }
    }
    console.log(`${runs} run(s) counted, ${out.length} fell out${out.length ? `: ${out.join('; ')}` : ''}`);
    relay.close();
    await finish();
  } catch (e) {
    relay?.close();
    await finish(e);
  }
}
