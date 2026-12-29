// The protocol's code written out against the table (t-16954, docs/design/performance.md "The protocol's messages as a table"): its bytes
// as embedded, how long a fresh page takes to load it and to read a large first snapshot, and the time of each message after that. No hub:
// made-up content, the same on every run, in one page with nothing else. The classes that stay written out (codecTable.ts, WRITTEN_OUT)
// run the same code on both sides, so how far THEY differ is what this measurement cannot see. Close everything else first.
//
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chromium> [PW_BROWSER=webkit] [ROUNDS=16] node scripts/perf-codecs.mjs
import { createServer } from 'node:http';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { deflateRawSync } from 'node:zlib';
import { launchWebKit } from './webkit-home.mjs';

const web = join(dirname(dirname(fileURLToPath(import.meta.url))), 'apps', 'web');
const { pruneCodecs } = await import(pathToFileURL(join(web, 'pruneEncode.ts')));
const { tableCodecs } = await import(pathToFileURL(join(web, 'codecTable.ts')));
// The bundler Vite brings, by itself: no Vite and no server of it runs here (vite-server.mjs is for those).
const { rolldown } = await import(pathToFileURL(createRequire(createRequire(join(web, 'package.json')).resolve('vite/package.json')).resolve('rolldown')));
const generated = join(web, 'src', 'gen', 'agora.js');
const pruned = pruneCodecs(readFileSync(generated, 'utf8'), join(web, 'src'));
const table = tableCodecs(pruned);

/** The protocol's module alone, minified as the window's build does it, with `code` in the generated file's place. */
async function bundle(code) {
  const build = await rolldown({ input: generated, logLevel: 'silent', plugins: [{ name: 'codecs', load: (id) => (id === generated ? code : null) }] });
  const { output } = await build.generate({ format: 'es', minify: true });
  return output[0].code;
}
const files = { '/written.js': await bundle(pruned), '/table.js': await bundle(table.code) };
const size = (code) => deflateRawSync(code, { level: 9 }).length;
console.log(`bytes as embedded: written out ${size(files['/written.js'])}, with the table ${size(files['/table.js'])}`);

// Content by the rows of all classes, so also of the ones that stay written out.
let seed = 3;
const any = (n) => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return (seed >>> 8) % n; };
const WORDS = 'agent machine project the web node review branch fix board task window message state running'.split(' ');
const rows = new Map(tableCodecs(pruned, []).rows.map((row) => {
  const [, name, list] = /^(\w+)<?>?\+? (.*)$/.exec(row);
  return [name, list.split(',').filter(Boolean).map((text) => { const [, field, type = 's', many, oneof] = /^\d*([\w$]+)(?::(\w+))?([*%]?)(\?|!\w+)?$/.exec(text); return { field, type, many, oneof }; })];
}));
const value = (type, depth) => (type === 's' ? Array.from({ length: 1 + any(5) }, () => WORDS[any(WORDS.length)]).join(' ') : type === 'b' ? Array.from({ length: 16 }, () => any(256))
  : type === 'o' ? true : type === 'l' ? 1.79e12 + any(1e6) : type === 'f' ? any(1e9) : type.length > 1 ? content(type, depth + 1) : 1 + any(5));
const content = (name, depth = 0) => {
  const out = {}, chosen = new Set();
  for (const f of rows.get(name) ?? []) {
    if ((depth > 3 && f.type.length > 1) || any(10) < 4 || (f.oneof?.[0] === '!' && chosen.has(f.oneof))) continue;
    chosen.add(f.oneof);
    out[f.field] = f.many === '*' ? Array.from({ length: any(3) }, () => value(f.type, depth)) : f.many ? { a: value(f.type, depth), b: value(f.type, depth) } : value(f.type, depth);
  }
  return out;
};
const events = rows.get('Event').filter((f) => f.oneof);
const event = (f) => ({ pos: 1000 + any(1e6), event: { producerId: 'node-1', atMs: 1.79e12, [f.field]: value(f.type, 0) } });
const OFTEN = ['agentStateChanged', 'taskChanged', 'agentUsageReported', 'nodeResources'].map((name) => events.find((f) => f.field === name));
const snapshot = Object.fromEntries(rows.get('Snapshot').filter((f) => f.many === '*' && f.type.length > 1)
  .map((f) => [f.field, Array.from({ length: f.field === 'tasks' ? 800 : f.field === 'agents' ? 120 : 12 }, () => value(f.type, 2))]));
const many = (n, make) => Array.from({ length: n }, (_, i) => make(i));
const sent = new Set([...pruned.matchAll(/^ {12}(\w+)\.encode = /gm)].map((m) => m[1]));
const read = {
  'first snapshot': ['Snapshot', [snapshot]],
  'frequent events': ['PositionedEvent', many(400, (i) => event(OFTEN[i % OFTEN.length]))],
  'every kind of event': ['PositionedEvent', events.flatMap((f) => [event(f), event(f)])],
  'chat entry': ['ChatEntry', many(300, () => content('ChatEntry'))],
  'chat of 500 entries': ['ChatSnapshot', [{ entries: many(500, () => content('ChatEntry')) }]],
  activity: ['AgentActivity', many(300, () => content('AgentActivity'))],
  'answers to commands': ['CommandResponse', many(300, () => content('CommandResponse'))],
};
// The page only reads these, so their bytes are made here, by the whole generated file.
const whole = join(mkdtempSync(join(tmpdir(), 'agora-codecs-')), 'whole.mjs');
let v1;
try {
  writeFileSync(whole, await bundle(readFileSync(generated, 'utf8')));
  v1 = (await import(pathToFileURL(whole))).agora.v1;
} finally { rmSync(dirname(whole), { recursive: true, force: true }); }
files['/data.json'] = JSON.stringify({
  read: Object.fromEntries(Object.entries(read).map(([k, [name, list]]) => [k, [name, list.map((m) => Buffer.from(v1[name].encode(m).finish()).toString('base64'))]])),
  send: sent.has('CommandRequest') ? many(300, () => content('CommandRequest')) : [],
});
files['/'] = `<!doctype html><script type="module">
const data = await (await fetch('/data.json')).json(), bytes = (s) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));
const quart = (xs) => { xs.sort((a, b) => a - b); return [xs[xs.length >> 2], xs[xs.length >> 1]]; };
const time = (run) => { const start = performance.now(); let n = 0; do { run(); n++; } while (performance.now() - start < 100); return (performance.now() - start) / n * 1000; };
window.cold = async (which) => {
  const first = bytes(data.read['first snapshot'][1][0]);
  await (await fetch('/' + which + '.js')).text();
  const start = performance.now(), { agora } = await import('/' + which + '.js'), loaded = performance.now();
  agora.v1.Snapshot.decode(first);
  return [loaded - start, performance.now() - loaded];
};
window.warm = async (rounds) => {
  const code = { written: (await import('/written.js')).agora.v1, table: (await import('/table.js')).agora.v1 }, out = [];
  const pair = (what, count, make) => {
    const took = { written: [], table: [] }, run = { written: make(code.written), table: make(code.table) };
    for (let i = 0; i < rounds; i++) for (const w of i % 2 ? ['written', 'table'] : ['table', 'written']) took[w].push(time(run[w]) / count);
    out.push([what, quart(took.written), quart(took.table)]);
  };
  for (const [what, [name, list]] of Object.entries(data.read)) { const all = list.map(bytes); pair(what, all.length, (v1) => () => { for (const b of all) v1[name].decode(b); }); }
  if (data.send.length) pair('commands sent', data.send.length, (v1) => () => { for (const m of data.send) v1.CommandRequest.encode(m).finish(); });
  return out;
};
window.ready = true;
</script>`;

const server = createServer((req, res) => {
  const body = files[req.url];
  if (body === undefined) { res.writeHead(404).end(); return; }
  res.writeHead(200, { 'content-type': req.url === '/' ? 'text/html' : req.url.endsWith('.js') ? 'text/javascript' : 'application/json' }).end(body);
}).listen(0, '127.0.0.1');
await new Promise((resolve) => server.once('listening', resolve));
const pw = createRequire(join(process.env.PW_DIR ?? web, 'x.js'))('playwright-core');
const kind = process.env.PW_BROWSER === 'webkit' ? 'webkit' : 'chromium', origin = `http://127.0.0.1:${server.address().port}/`;
const browser = kind === 'webkit' ? await launchWebKit(pw) : await pw.chromium.launch({ headless: true, ...(process.env.CHROME ? { executablePath: process.env.CHROME } : {}) });
try {
  const open = async (context) => { const page = await context.newPage(); await page.goto(origin); await page.waitForFunction(() => window.ready); return page; };
  const mid = (xs) => xs.sort((a, b) => a - b)[xs.length >> 1], fresh = { written: [], table: [] };
  for (let i = 0; i < 14; i++) for (const which of i % 2 ? ['written', 'table'] : ['table', 'written']) {
    const context = await browser.newContext();
    fresh[which].push(await (await open(context)).evaluate((w) => window.cold(w), which));
    await context.close();
  }
  console.log(`${kind} ${browser.version()}`);
  for (const which of ['written', 'table']) console.log(`${which}: loading the code ${mid(fresh[which].map((x) => x[0])).toFixed(1)} ms, then the first snapshot ${mid(fresh[which].map((x) => x[1])).toFixed(1)} ms`);
  for (const [what, a, b] of await (await open(browser)).evaluate((n) => window.warm(n), Number(process.env.ROUNDS ?? 16))) {
    console.log(`${what}: ${a[1].toFixed(2)} -> ${b[1].toFixed(2)} us (x${(b[1] / a[1]).toFixed(2)}, lower quarter x${(b[0] / a[0]).toFixed(2)})`);
  }
} finally { await browser.close(); server.close(); }
