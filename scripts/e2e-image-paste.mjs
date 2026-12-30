// ADR-0199 step 1 in a real browser (docs/ux/image-paste.md section 4, t-11708): an image pasted or dropped on an agent's terminal goes to the
// agent's node, which keeps it in its attachments folder, and the file's path there is typed at the cursor, quoted, with no Enter.
//   I1  a PNG pasted (a paste with a file and no text, as Ctrl/Cmd+V gives a screenshot) types a path; the file holds the same bytes;
//   I2  the pane says where it went ("Image sent to laptop");
//   I3  a file that is no image by its bytes (an SVG named .png) is refused in words and nothing is typed;
//   I4  two images dropped on the pane at once (a browser drop) both go, each with its own path typed;
//   I5  a text paste is unchanged;
//   I6  a Shell's pane never takes an image, even when its manifest says `path` (agent-24's rule c): nothing is sent or typed;
//   I7  on a phone, the agent's ⋯ has Send an image; it opens the picker from the tap, and a picked image is sent and its path typed in
//       that terminal; a Shell's ⋯ has none.
//   I8  (step 2b) a chat agent whose kind says `acp`: its composer's Add images opens the picker; the picked image waits as a thumbnail
//       (a name tile when the browser cannot draw it), and Send uploads it and sends the message naming it: the fake ACP agent
//       (agora-fake-agent --acp with AGORA_FAKE_ACP_IMAGE) answers "image-ok" only when the prompt carried exactly that image as an image
//       block. The thumbnail goes once the message went.
//   I9  (step 4, Chromium off a Mac) Alt+V with an image on the clipboard types its path, as a paste does; with text there the program
//       gets Alt+V itself (ESC v, which the terminal echoes as ^[v).
//   I10 (local Linux, t-11900) a scripted fake reads the quoted path. Check permissions, bytes, the 32 MiB cap and cleanup on exit.
//   I11 a photo's metadata never reaches the agent: a JPEG the browser drew, with a camera's EXIF (GPS, orientation 6) and a comment added,
//       is pasted; the file on the node holds no GPS, no comment and no camera data, keeps the orientation, and its scan byte for byte.
//   I12 (ADR-0199 Amendment A, t-16000) the sent message's bubble names its images: this window's picture, or a tile with the size; a
//       press opens the picture large, Escape closes it and the keyboard is back on it; after a
//       reload the pictures come from the agent's machine (Amendment C), and one that cannot be drawn says so.
//   I13 (ADR-0199 Amendment B) on a node that offers chat.images_only.v1, an image alone is a message: Send goes with no words, the fake
//       ACP agent gets the image block and no text block ("images-only:1"), and the bubble is the image only: no line of words, no Copy.
//   I14 (local Linux, t-12335) a WrongStack-shaped prompt: a kind with the shipped wrongstack.toml's own `[paste]`, its submitted line read
//       with WrongStack's scan (below). Two images pasted at once, then words and Enter: both paths attach, in order.
// No real agent and no account: the agent is `sh` under a kind of its own whose manifest's `[paste]` says `path`, as Claude Code's and
// Codex's do, so the window's lookup reads it from the node's `agent.kinds` answer. Needs a node that offers agent.attach.v1 (t-11700):
// I1–I4 say so when it does not.
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-image-paste.mjs   (E2E_ENGINE=webkit runs it in WebKit;
//   E2E_SHOTS=<dir> saves the pane with its note in both themes)
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, isAbsolute, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { startStack } from './browser-harness.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const shots = process.env.E2E_SHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const en = readFileSync(resolve(fileURLToPath(new URL('../locales/en/web.ftl', import.meta.url))), 'utf8');
const words = (id) => en.match(new RegExp(`^${id} = (.*)$`, 'm'))?.[1];
// A 1×1 PNG, and an SVG under a PNG's name.
const PNG = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==';
const SVG = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>').toString('base64');
const screen = (page) => page.evaluate(() => [...document.querySelectorAll('.terminal')].find((e) => e.getBoundingClientRect().width > 0)?.querySelector('.xterm-rows')?.innerText ?? '');
const pathIn = (text) => text.match(/"?(\/[^\s"]*\/attachments\/[^\s"]+)"?/)?.[1];
// What the browser gives the page for Ctrl/Cmd+V of an image, or for a drop of a file: a DataTransfer with the file and no text.
// `name` may be a list: one file each, all in one paste or drop.
const give = (page, kind, b64, name, type, paddedSize = 0) => page.evaluate(({ kind, b64, names, type, paddedSize }) => {
  const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
  const dt = new DataTransfer();
  // Pad GIF fixtures in the browser so the test driver never serializes a multi-MiB string.
  const parts = paddedSize > bytes.length ? [bytes, new Uint8Array(paddedSize - bytes.length)] : [bytes];
  for (const name of names) dt.items.add(new File(parts, name, { type }));
  const target = document.querySelector('.xterm-helper-textarea');
  if (kind === 'paste') { target.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true })); return; }
  const host = document.querySelector('.terminal-host');
  host.dispatchEvent(new DragEvent('dragover', { dataTransfer: dt, bubbles: true, cancelable: true }));
  host.dispatchEvent(new DragEvent('drop', { dataTransfer: dt, bubbles: true, cancelable: true }));
}, { kind, b64, names: [name].flat(), type, paddedSize });
const note = (page) => page.locator('.terminal-frame').getByText(/[Ii]mages? sent to|Only PNG|Sending the image/).first().innerText().catch(() => '');

// I8's chat agent: the fake ACP agent, started through a shell that sets its switch (the bridge clears the environment), beside the agora the
// harness runs (as browser-harness.mjs takes it). Its kind says `acp`, so the window offers its composer images.
const fakeAgent = join(dirname(process.env.AGORA_TEST_BINARY ?? process.env.AGORA_PERF_BIN ?? join(resolve(fileURLToPath(new URL('..', import.meta.url))), 'target/debug/agora')),
  `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
const imagingArgv = process.platform === 'win32'
  ? ['C:\\Windows\\System32\\cmd.exe', '/d', '/c', `set AGORA_FAKE_ACP_IMAGE=1&& ${fakeAgent} --acp`]
  : ['/bin/sh', '-c', `AGORA_FAKE_ACP_IMAGE=1 exec '${fakeAgent}' --acp`];
// The bytes the fake checks for: a GIF's six-byte signature (base64 "R0lGODlh"), which no browser can draw.
const GIF = Buffer.from('GIF89a');

// I10 (Linux, local only): the path has a space, so the fake agent must receive both quotes.
// Keep the hub and node alive until the agent has exited and its own folder has disappeared.
async function terminalLifetime() {
  const parent = mkdtempSync(join(tmpdir(), 'img '));
  const previous = process.env.TMPDIR;
  let local;
  try {
    const script = join(parent, 'read.toml');
    writeFileSync(script, '[[frame]]\ntext = "PASTE-HERE"\ninput = true\n[[frame]]\ntext = "NEXT"\nclear = false\ninput = true\n');
    // startStack puts its private node home under tmpdir().
    process.env.TMPDIR = parent;
    local = await startStack({ hostname: 'laptop', viewport: { width: 1920, height: 900 }, manifests: {
      'reader.toml': `kind = "image-reader"
display_name = "Image reader"
version = "1"
min_engine = 47
[process]
launch = ${JSON.stringify([fakeAgent, '--script', script])}
[paste]
image = "path"
`,
    } });
    const { page, start, home, proj } = local;
    await start('Image reader');
    const agent = decodeURIComponent(page.url().split('#/agent/')[1]).split('/').pop();
    const folder = join(home, 'data', 'attachments', agent);
    const terminal = page.locator('.xterm-rows');
    await terminal.getByText('PASTE-HERE').waitFor();
    await page.focus('.xterm-helper-textarea');
    const size = 8 * 1024 * 1024;
    const paste = (count) => give(page, 'paste', GIF.toString('base64'),
      Array.from({ length: count }, (_, i) => `shot-${i}.gif`), 'image/gif', size);
    const status = (text) => page.locator('.terminal-frame').getByText(text).first().waitFor({ timeout: 90000 });
    await paste(1);
    await status('Image sent to');
    const names = readdirSync(folder);
    if (names.length !== 1) throw new Error(`I10 expected one file in the agent folder, got ${names.length}`);
    const path = join(folder, names[0]);
    check(path.endsWith('.gif') && !path.startsWith(proj + '/'), 'I10 one GIF outside the worktree in the agent folder');
    check((statSync(folder).mode & 0o777) === 0o700 && (statSync(path).mode & 0o777) === 0o600, 'I10 private folder 0700 and file 0600');
    const expected = Buffer.alloc(size);
    GIF.copy(expected);
    check(readFileSync(path).equals(expected), 'I10 all 8 MiB arrive in order');
    await terminal.getByText(`"${path}"`).first().waitFor();
    // The marker must reach the fake on the same line. An automatic Enter would submit only the path.
    await page.keyboard.type('after-paste');
    await page.keyboard.press('Enter');
    await terminal.getByText('NEXT').waitFor();
    check((await screen(page)).includes(`SUBMITTED: "${path}" after-paste`), 'I10 the fake reads the quoted path and following text on one line');

    await paste(3);
    await status('3 images sent to');
    const full = readdirSync(folder).sort();
    check(full.length === 4 && full.every(name => statSync(join(folder, name)).size === size), 'I10 the agent can hold exactly 32 MiB');
    await give(page, 'paste', GIF.toString('base64'), 'extra.gif', 'image/gif');
    await status(words('image-refused-agent-full'));
    const remaining = readdirSync(folder).sort();
    check(remaining.length === full.length && full.every((name, i) => name === remaining[i]), 'I10 the next small image is refused without a partial file');
    await page.keyboard.press('Enter');
    const until = Date.now() + 20000;
    while (existsSync(folder) && Date.now() < until) await page.waitForTimeout(100);
    check(!existsSync(folder) && existsSync(home), 'I10 ending the fake removes its folder before node shutdown');
    check(!local.errors.length, 'I10 no page errors');
  } finally {
    if (previous === undefined) delete process.env.TMPDIR;
    else process.env.TMPDIR = previous;
    await local?.close();
    rmSync(parent, { recursive: true, force: true });
  }
}

// I14: which paths in a submitted line WrongStack attaches, as white/agent-167 read its source for t-12335 (1.8.18,
// packages/tui/src/prompt-images.ts at Enter). Each candidate is its own token ("…", '…' or bare), an absolute path whose name ends in
// .png, .jpg, .jpeg, .gif or .webp and whose bytes are that image; a regular non-empty file (no link); at most 8 candidates and 10 MiB
// in all. A model of that rule for this check, not WrongStack's code.
const wrongstackAttaches = (line) => {
  const taken = [];
  let total = 0;
  let candidates = 0;
  for (const [, dq, sq, bare] of line.matchAll(/"([^"]*)"|'([^']*)'|(\S+)/g)) {
    const token = dq ?? sq ?? bare;
    if (!isAbsolute(token) || !/\.(png|jpe?g|gif|webp)$/i.test(token)) continue;
    if (++candidates > 8) break;
    let st;
    try { st = lstatSync(token); } catch { continue; }
    if (!st.isFile() || st.size === 0 || total + st.size > 10 * 1024 * 1024) continue;
    const b = readFileSync(token);
    const image = b.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]))
      || (b[0] === 0xff && b[1] === 0xd8 && b[2] === 0xff) || /^GIF8[79]a/.test(b.subarray(0, 6).toString('latin1'))
      || (b.subarray(0, 4).toString('latin1') === 'RIFF' && b.subarray(8, 12).toString('latin1') === 'WEBP');
    if (!image) continue;
    total += st.size;
    taken.push(token);
  }
  return taken;
};

// I14 (Linux, local only): the kind takes `[paste]` from the shipped wrongstack.toml, so a manifest that says `none` sends nothing. The
// node's home lies under a folder with a space, so the paths are typed quoted, as on Windows.
async function wrongstackShaped() {
  const parent = mkdtempSync(join(tmpdir(), 'ws img '));
  const previous = process.env.TMPDIR;
  let local;
  try {
    const shipped = readFileSync(resolve(fileURLToPath(new URL('../manifests/agents/wrongstack.toml', import.meta.url))), 'utf8');
    const paste = shipped.match(/^\[paste\]\n(?:[a-z_]+ = .*\n)+/m)?.[0];
    if (!paste) throw new Error('wrongstack.toml has no [paste]');
    const script = join(parent, 'prompt.toml');
    writeFileSync(script, '[[frame]]\ntext = "PROMPT-HERE"\ninput = true\n[[frame]]\ntext = "SENT"\nclear = false\ninput = true\n');
    process.env.TMPDIR = parent;
    local = await startStack({ hostname: 'laptop', viewport: { width: 1920, height: 900 }, manifests: {
      'ws-shaped.toml': `kind = "wrongstack-shaped"\ndisplay_name = "WrongStack shaped"\nversion = "1"\nmin_engine = 47\n[process]\n`
        + `launch = ${JSON.stringify([fakeAgent, '--script', script])}\n${paste}`,
    } });
    const { page } = local;
    await local.start('WrongStack shaped');
    const terminal = page.locator('.xterm-rows');
    await terminal.getByText('PROMPT-HERE').waitFor();
    await page.focus('.xterm-helper-textarea');
    await give(page, 'paste', PNG, ['one.png', 'two.png'], 'image/png');
    await page.locator('.terminal-frame').getByText('2 images sent to').first().waitFor({ timeout: 30000 });
    await page.keyboard.type('what changed?');
    await page.keyboard.press('Enter');
    await terminal.getByText('SENT').waitFor();
    // Two quoted paths under a long temporary directory can wrap across terminal rows. Read the fake's one
    // submitted line up to its next frame, then join the rows as in I7. If the screen trims a space at a row boundary,
    // joining cannot restore it and the checks below may still fail.
    const line = (await screen(page)).match(/SUBMITTED: ([\s\S]*?)\nSENT/)?.[1].replace(/\n/g, '') ?? '';
    const taken = wrongstackAttaches(line);
    check(taken.length === 2 && taken.every((p) => p.endsWith('.png') && line.includes(`"${p}"`)) && line.endsWith('what changed?'),
      `I14 WrongStack's scan attaches both quoted paths of one paste, and the words stay (${line.slice(0, 160)})`);
    check(!local.errors.length, 'I14 no page errors');
  } finally {
    if (previous === undefined) delete process.env.TMPDIR;
    else process.env.TMPDIR = previous;
    await local?.close();
    rmSync(parent, { recursive: true, force: true });
  }
}

if (process.platform === 'linux' && !process.env.AGORA_REMOTE_ORIGIN) {
  try { await terminalLifetime(); } catch (e) { check(false, `I10 terminal lifetime: ${e.message}`); }
  try { await wrongstackShaped(); } catch (e) { check(false, `I14 WrongStack-shaped prompt: ${e.message}`); }
}

let stack;
try {
  stack = await startStack({ viewport: { width: 1280, height: 800 }, hostname: 'laptop',
    // `[paste]` needs engine 47. The Shell's own manifest is replaced by one that says `path` too, which the window must ignore (rule c).
    manifests: {
      'pasting.toml': 'kind = "pasting-agent"\ndisplay_name = "Pasting agent"\nversion = "1"\nmin_engine = 47\n[process]\nlaunch = ["sh"]\n[paste]\nimage = "path"\n',
      'shell.toml': 'kind = "shell"\ndisplay_name = "Shell"\nversion = "1"\nmin_engine = 47\n[process]\nlaunch = ["sh"]\n[paste]\nimage = "path"\n',
      'imaging.toml': `kind = "imaging-agent"\ndisplay_name = "Imaging agent"\nversion = "1"\nmin_engine = 47\n[structured]\nacp = { argv = ${JSON.stringify(imagingArgv)} }\n[paste]\nimage = "acp"\n`,
    } });
  const { page, start } = stack;
  page.setDefaultTimeout(15000);
  await start('Pasting agent');
  await page.waitForSelector('.xterm-helper-textarea', { state: 'attached', timeout: 15000 });
  await page.waitForFunction(() => /\$\s*$/.test((document.querySelector('.xterm-rows')?.innerText ?? '').trim()), null, { timeout: 30000 });
  await page.focus('.xterm-helper-textarea');

  // I1, I2: `printf '%s\n' ` then the pasted path, then Enter: the shell prints the path the node chose.
  await page.keyboard.type("printf 'got:%s\\n' ", { delay: 2 });
  await give(page, 'paste', PNG, 'shot.png', 'image/png');
  const sent = await page.waitForFunction(() => /Image sent to/.test(document.querySelector('.terminal-frame')?.innerText ?? ''), null, { timeout: 20000 }).then(() => true, () => false);
  // I1–I4 need a node that offers agent.attach.v1: one that does not makes the pane say so, which is named here rather than read as a bug.
  if (!sent && (await page.locator('.terminal-frame').innerText()).includes(words('image-off-machine'))) {
    console.log('FAIL the node offers no agent.attach.v1, so I1–I4 cannot run: build agora from this tree (AGORA_TEST_BINARY)');
  }
  check(sent, `I2 the pane says where the image went ("${await note(page)}")`);
  check((await note(page)).includes('laptop'), 'I2 and names the machine');
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => /got:\//.test(document.querySelector('.xterm-rows')?.innerText ?? ''), null, { timeout: 10000 }).catch(() => {});
  const printed = (await screen(page)).match(/got:(\/\S+)/)?.[1];
  check(!!printed && /\/attachments\//.test(printed), `I1 the typed path is the node's attachments folder (${printed})`);
  check(!!printed && existsSync(printed) && readFileSync(printed).equals(Buffer.from(PNG, 'base64')), 'I1 and that file holds the pasted bytes');
  if (shots) {
    await give(page, 'paste', PNG, 'shot.png', 'image/png');
    await page.waitForFunction(() => /\/attachments\//.test((document.querySelector('.xterm-rows')?.innerText ?? '').trimEnd().split('\n').pop() ?? ''), null, { timeout: 20000 }).catch(() => {});
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.screenshot({ path: join(shots, `image-paste-e2e-${theme}.png`) });
    }
    await page.keyboard.press('Control+U');
  }
  // The prompt line holds no path before I3 (the shots' paste is cleared, and the shell has redrawn it).
  await page.waitForFunction(() => !/\/attachments\//.test((document.querySelector('.xterm-rows')?.innerText ?? '').trimEnd().split('\n').pop() ?? ''), null, { timeout: 10000 }).catch(() => {});

  // I3: an SVG under a PNG's name: refused by its bytes, in words, and nothing typed: the screen holds as many paths as before.
  const paths = (text) => (text.match(/\/attachments\//g) ?? []).length;
  const before = paths(await screen(page));
  await give(page, 'paste', SVG, 'evil.png', 'image/png');
  const refused = await page.waitForFunction((w) => (document.querySelector('.terminal-frame')?.innerText ?? '').includes(w), words('image-refused-type'), { timeout: 10000 }).then(() => true, () => false);
  check(refused, 'I3 a file that is no image by its bytes is refused in words');
  await page.waitForTimeout(500);
  check(paths(await screen(page)) === before, 'I3 and no path is typed');

  // I4: a browser drop of two images on the pane: both go, one after the other, and both paths are typed (agent-249: the pane renders
  // again between them, which once dropped the second).
  await page.keyboard.type("printf 'drop:%s\\n' ", { delay: 2 });
  await give(page, 'drop', PNG, ['drop-1.png', 'drop-2.png'], 'image/png');
  const both = await page.waitForFunction(() => /2 images sent to/.test(document.querySelector('.terminal-frame')?.innerText ?? ''), null, { timeout: 20000 }).then(() => true, () => false);
  check(both, `I4 a drop of two images says both went ("${await note(page)}")`);
  await page.waitForTimeout(300);
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => ((document.querySelector('.xterm-rows')?.innerText ?? '').match(/drop:\//g) ?? []).length >= 2, null, { timeout: 10000 }).catch(() => {});
  const dropped = [...(await screen(page)).matchAll(/drop:(\/\S+)/g)].map((m) => m[1]);
  check(dropped.length === 2 && dropped[0] !== dropped[1] && dropped.every((d) => existsSync(d) && d !== printed),
    `I4 and each has its own path typed (${dropped.join(', ')})`);

  // I5: a text paste is as before.
  await page.evaluate(() => {
    const dt = new DataTransfer();
    dt.setData('text/plain', 'echo text-paste-ok');
    document.querySelector('.xterm-helper-textarea').dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }));
  });
  await page.keyboard.press('Enter');
  const text = await page.waitForFunction(() => ((document.querySelector('.xterm-rows')?.innerText ?? '').match(/text-paste-ok/g) ?? []).length >= 2, null, { timeout: 10000 }).then(() => true, () => false);
  check(text, 'I5 a text paste is typed as before');

  // I9 (step 4): Alt+V reads the clipboard (Chromium only: the clipboard permission is Chromium's; a Mac's Option+V types a character).
  if (process.platform !== 'darwin' && (process.env.E2E_ENGINE ?? 'chromium') === 'chromium') {
    await page.context().grantPermissions(['clipboard-read', 'clipboard-write'], { origin: new URL(page.url()).origin });
    const lastLine = () => page.evaluate(() => (document.querySelector('.xterm-rows')?.innerText ?? '').trimEnd().split('\n').pop() ?? '');
    await page.focus('.xterm-helper-textarea');
    await page.keyboard.type("printf 'altv:%s\\n' ", { delay: 2 });
    const wrote = await page.evaluate(async (b64) => {
      const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
      try { await navigator.clipboard.write([new ClipboardItem({ 'image/png': new Blob([bytes], { type: 'image/png' }) })]); return true; } catch (e) { return String(e); }
    }, PNG);
    check(wrote === true, `I9 an image is on the clipboard (${wrote})`);
    await page.focus('.xterm-helper-textarea');
    await page.keyboard.press('Alt+v');
    const typed = await page.waitForFunction(() => /altv:.*\/attachments\//.test((document.querySelector('.xterm-rows')?.innerText ?? '').trimEnd().split('\n').pop() ?? ''), null, { timeout: 20000 }).then(() => true, () => false);
    check(typed && /Image sent to/.test(await note(page)), `I9 Alt+V sends the clipboard's image and types its path (${await lastLine()})`);
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => /altv:\//.test(document.querySelector('.xterm-rows')?.innerText ?? ''), null, { timeout: 10000 }).catch(() => {});
    const altPath = (await screen(page)).match(/altv:(\/\S+)/)?.[1];
    check(!!altPath && existsSync(altPath) && readFileSync(altPath).subarray(0, 4).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47])), `I9 and the file there is the PNG (${altPath})`);
    await page.evaluate(() => navigator.clipboard.writeText('plain words'));
    await page.focus('.xterm-helper-textarea');
    await page.keyboard.press('Alt+v');
    const passed = await page.waitForFunction(() => /\^\[v\s*$/.test((document.querySelector('.xterm-rows')?.innerText ?? '').trimEnd().split('\n').pop() ?? ''), null, { timeout: 10000 }).then(() => true, () => false);
    check(passed && !(await lastLine()).includes('plain words'), `I9 with text on the clipboard, the program gets Alt+V itself (${await lastLine()})`);
    await page.keyboard.press('Control+U');
  }

  // I11: a photo's metadata stays behind. The browser draws a small JPEG; a camera's EXIF (orientation 6 and a GPS IFD naming a datum) and
  // a comment go in after its JFIF segment, as a phone writes them.
  {
    const drawn = Buffer.from(await page.evaluate(async () => {
      const c = document.createElement('canvas');
      c.width = 8; c.height = 8;
      const g = c.getContext('2d');
      g.fillStyle = '#3a7'; g.fillRect(0, 0, 8, 8); g.fillStyle = '#e52'; g.fillRect(0, 0, 4, 4);
      const blob = await new Promise((r) => c.toBlob(r, 'image/jpeg', 0.9));
      return btoa(String.fromCharCode(...new Uint8Array(await blob.arrayBuffer())));
    }), 'base64');
    const seg = (marker, body) => Buffer.concat([Buffer.from([0xff, marker, (body.length + 2) >> 8, (body.length + 2) & 0xff]), body]);
    const be16 = (n) => [n >> 8, n & 0xff];
    const be32 = (n) => [(n >>> 24) & 0xff, (n >> 16) & 0xff, (n >> 8) & 0xff, n & 0xff];
    const tiff = Buffer.concat([Buffer.from([0x4d, 0x4d, 0, 42, ...be32(8), ...be16(2),
      0x01, 0x12, ...be16(3), ...be32(1), ...be16(6), 0, 0,
      0x88, 0x25, ...be16(4), ...be32(1), ...be32(38), ...be32(0),
      ...be16(1), 0x00, 0x12, ...be16(2), ...be32(18), ...be32(56), ...be32(0)]), Buffer.from('SECRET-GPS-DATUM\0\0')]);
    const app0End = 4 + drawn.readUInt16BE(4);
    const photo = Buffer.concat([drawn.subarray(0, app0End), seg(0xe1, Buffer.concat([Buffer.from('Exif\0\0'), tiff])),
      seg(0xfe, Buffer.from('SECRET-COMMENT')), drawn.subarray(app0End)]);
    await page.focus('.xterm-helper-textarea');
    await page.keyboard.type("printf 'exif:%s\\n' ", { delay: 2 });
    await give(page, 'paste', photo.toString('base64'), 'photo.jpg', 'image/jpeg');
    await page.waitForFunction(() => /exif:.*\/attachments\//.test((document.querySelector('.xterm-rows')?.innerText ?? '').trimEnd().split('\n').pop() ?? ''), null, { timeout: 20000 }).catch(() => {});
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => /exif:\//.test(document.querySelector('.xterm-rows')?.innerText ?? ''), null, { timeout: 10000 }).catch(() => {});
    const exifPath = (await screen(page)).match(/exif:(\/\S+)/)?.[1];
    const got = exifPath && existsSync(exifPath) ? readFileSync(exifPath) : Buffer.alloc(0);
    const sos = (b) => b.indexOf(Buffer.from([0xff, 0xda]));
    check(got.length > 0 && !got.includes('SECRET') && !got.includes(Buffer.from([0x88, 0x25])), `I11 the photo reached the agent without its GPS, comment or camera data (${exifPath})`);
    check(got.length > 0 && got.subarray(sos(got)).equals(drawn.subarray(sos(drawn))), 'I11 and its pixels are the same bytes (not redrawn)');
    const at = got.indexOf('Exif\0\0');
    check(at > 0 && got.readUInt16BE(at + 6 + 18) === 6, 'I11 and it still says how to turn it upright (orientation 6)');
  }

  // I6: a Shell, whose manifest says `path` here, takes no image: the paste does nothing, as before.
  await start('Shell');
  await page.waitForSelector('.xterm-helper-textarea', { state: 'attached', timeout: 15000 });
  await page.waitForFunction(() => /\$\s*$/.test((document.querySelector('.xterm-rows')?.innerText ?? '').trim()), null, { timeout: 30000 });
  await page.focus('.xterm-helper-textarea');
  const shellBefore = await screen(page);
  await give(page, 'paste', PNG, 'shell.png', 'image/png');
  await page.waitForTimeout(1500);
  check(!/Image sent to|Sending the image/.test(await page.locator('.terminal-frame').first().innerText().catch(() => '')), 'I6 a Shell says nothing of a pasted image');
  check(pathIn((await screen(page)).replace(shellBefore, '')) === undefined, 'I6 and no path is typed into it');

  // I7 (step 2): on a phone, the pasting agent's ⋯ has Send an image; it opens the system picker from the tap itself, and the picked image
  // is sent to its terminal and its path typed there, with the same note. The Shell's ⋯ has no such item.
  await page.setViewportSize({ width: 390, height: 844 });
  await page.evaluate(() => { window.location.hash = '#/agent/laptop%2Fagent-1'; });
  await page.waitForSelector('.xterm-helper-textarea', { state: 'attached', timeout: 15000 });
  await page.locator('.xterm-helper-textarea').focus();
  await page.keyboard.type("printf 'phone:%s\\n' ", { delay: 2 });
  const actions = page.locator('button[aria-label^="Actions for"]').first();
  await actions.click();
  const sendItem = page.getByRole('menuitem', { name: words('image-send-one') });
  const offered = await sendItem.waitFor({ timeout: 10000 }).then(() => true, () => false);
  const itemBox = offered ? await sendItem.boundingBox() : null;
  check(offered && !!itemBox && itemBox.height >= 44, `I7 the agent's ⋯ offers "${words('image-send-one')}" on the phone (${itemBox ? Math.round(itemBox.height) : 0} px tall)`);
  if (shots && offered) {
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.screenshot({ path: join(shots, `image-paste-e2e-phone-menu-${theme}.png`) });
    }
  }
  const [chooser] = await Promise.all([page.waitForEvent('filechooser', { timeout: 10000 }), sendItem.click()]);
  check(chooser.isMultiple(), 'I7 the picker opens from the tap, and takes several images');
  await chooser.setFiles({ name: 'camera.png', mimeType: 'image/png', buffer: Buffer.from(PNG, 'base64') });
  const phoneSent = await page.waitForFunction(() => /Image sent to laptop/.test(document.body.innerText), null, { timeout: 20000 }).then(() => true, () => false);
  check(phoneSent, 'I7 a picked image is sent, and the note says where');
  await page.waitForTimeout(300);
  await page.locator('.xterm-helper-textarea').focus();
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => /phone:\//.test(document.querySelector('.xterm-rows')?.innerText ?? ''), null, { timeout: 10000 }).catch(() => {});
  // A phone's terminal is narrow: the path wraps over several rows, so the rows are joined before it is read.
  const phonePath = (await screen(page)).replace(/\n/g, '').match(/phone:(\/\S+?\.png)/)?.[1];
  check(!!phonePath && existsSync(phonePath) && readFileSync(phonePath).equals(Buffer.from(PNG, 'base64')), `I7 and its path is typed in that terminal (${phonePath})`);
  if (shots) {
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.screenshot({ path: join(shots, `image-paste-e2e-phone-${theme}.png`) });
    }
  }
  await page.evaluate(() => { window.location.hash = '#/agent/laptop%2Fagent-2'; });
  await page.waitForSelector('.xterm-helper-textarea', { state: 'attached', timeout: 15000 });
  await page.waitForTimeout(500);
  await page.locator('button[aria-label^="Actions for"]').first().click();
  await page.getByRole('menuitem').first().waitFor({ timeout: 10000 }).catch(() => {});
  check(await page.getByRole('menuitem', { name: words('image-send-one') }).count() === 0, "I7 a Shell's ⋯ has no Send an image");
  await page.keyboard.press('Escape');

  // I8 (step 2b): a chat agent's composer sends the image with the message, as an ACP image block.
  await page.setViewportSize({ width: 1280, height: 800 });
  const chatId = stack.run(['agent', 'start', 'imaging-agent', '--cwd', stack.proj]).match(/agent-\d+/)?.[0];
  await page.evaluate((id) => { window.location.hash = `#/agent/laptop%2F${id}`; }, chatId);
  await page.waitForSelector('form textarea', { timeout: 30000 });
  // Images are a row of the "+" menu beside the box (t-16001); the hidden picker is there once the window knows the machine takes them.
  const addImages = page.locator('[role=menu] [role=menuitem]', { hasText: words('image-add') });
  const pickImages = async () => {
    await page.click('[data-composer-more] button');
    const [chooser] = await Promise.all([page.waitForEvent('filechooser', { timeout: 10000 }), addImages.click()]);
    return chooser;
  };
  await page.waitForSelector('[data-composer-image-pick]', { state: 'attached', timeout: 15000 }).catch(() => {});
  await page.click('[data-composer-more] button');
  const offeredChat = await addImages.waitFor({ timeout: 15000 }).then(() => true, () => false);
  check(offeredChat && (await addImages.getAttribute('aria-label')) === words('image-add-label').replace('{ $count }', '6'), `I8 the chat composer offers "${words('image-add')}"`);
  const [chatChooser] = await Promise.all([page.waitForEvent('filechooser', { timeout: 10000 }), addImages.click()]);
  await chatChooser.setFiles({ name: 'screen.gif', mimeType: 'image/gif', buffer: GIF });
  const staged = await page.locator('[data-composer-image]').waitFor({ timeout: 10000 }).then(() => true, () => false);
  check(staged && (await page.locator('[data-composer-image]').count()) === 1, 'I8 the picked image waits in the composer (a name tile: no browser draws these bytes)');
  for (let i = 0; i < 5; i++) {
    await page.fill('form textarea', 'image-check');
    await page.waitForTimeout(300);
    if ((await page.inputValue('form textarea')) === 'image-check') break;
  }
  if (shots) {
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.screenshot({ path: join(shots, `image-paste-e2e-composer-${theme}.png`) });
    }
  }
  await page.click('[data-send]');
  const answered = await page.waitForFunction(() => /image-(ok|missing)/.test(document.querySelector('[role=log]')?.textContent ?? ''), null, { timeout: 20000 })
    .then(() => page.evaluate(() => (document.querySelector('[role=log]')?.textContent ?? '').match(/image-(ok|missing)/)?.[0]), () => undefined);
  check(answered === 'image-ok', `I8 the agent got the image as an image block with the message (${answered ?? 'no answer'})`);
  check((await page.locator('[data-composer-image]').count()) === 0, 'I8 and the thumbnail went with it');
  // I12 (ADR-0199 Amendment A, docs/ux/image-paste.md section 5a): the bubble of a message names the images it carried, once the agent took
  // it. These GIF bytes draw no picture, so even this window shows the tile: its size, and its type in its name.
  const bubbleImages = (n) => page.locator('[role=log] [data-user-message]').nth(n).locator('[data-chat-image]');
  const gifTile = await bubbleImages(-1).first().waitFor({ timeout: 10000 }).then(() => true, () => false);
  check(gifTile && (await bubbleImages(-1).count()) === 1 && (await bubbleImages(-1).first().getAttribute('data-chat-image')) === 'tile'
    && /^GIF image, \d+ B$/.test((await bubbleImages(-1).first().locator('[role=img]').getAttribute('aria-label')) ?? ''), 'I12 the sent message\'s bubble names its image: a GIF tile with its size');
  // A picture this window drew shows as itself. The agent says it is not the image it checks for, which does not matter here: the
  // node named it because the agent took the message.
  const pngChooser = await pickImages();
  await pngChooser.setFiles({ name: 'dot.png', mimeType: 'image/png', buffer: Buffer.from(PNG, 'base64') });
  await page.locator('[data-composer-image] img').waitFor({ timeout: 10000 });
  await page.fill('form textarea', 'and this one');
  await page.click('[data-send]');
  const thumbShown = await page.locator('[role=log] [data-user-message]').last().locator('[data-chat-image="picture"] img').waitFor({ timeout: 10000 }).then(() => true, () => false);
  check(thumbShown && (await bubbleImages(-1).first().getAttribute('title')) === 'dot.png'
    && /^Open PNG image, \d+ B$/.test((await bubbleImages(-1).first().locator('button').getAttribute('aria-label')) ?? ''), 'I12 an image this window drew shows in the bubble, named by its file');
  await bubbleImages(-1).first().locator('button').click();
  const large = page.locator('[data-image-view] img');
  const opened = await large.waitFor({ timeout: 10000 }).then(() => true, () => false);
  const save = await page.locator('[data-image-view] [data-image-save]').count();
  if (shots) await page.screenshot({ path: join(shots, 'image-paste-e2e-large.png') });
  await page.keyboard.press('Escape');
  await large.waitFor({ state: 'detached', timeout: 10000 }).catch(() => {});
  // The dialog gives the keyboard back a moment after it is gone from the page.
  const back = await page.waitForFunction(() => !!document.activeElement?.closest('[data-chat-image]'), null, { timeout: 5000 }).then(() => true, () => false);
  check(opened && save === 1 && (await large.count()) === 0 && back, `I12 a press opens it large with Save image, and Escape closes it, back on the picture (opened ${opened}, save ${save}, back ${back})`);
  if (shots) {
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.screenshot({ path: join(shots, `image-paste-e2e-bubble-${theme}.png`) });
    }
  }
  // Another window (here: this one after a reload) never had the pictures: it reads them from the agent's machine (ADR-0199 Amendment C).
  // The GIF's bytes draw no picture, so its box says so and offers to try again.
  await page.reload();
  const pictureBack = await page.locator('[role=log] [data-chat-image="picture"] img').first().waitFor({ timeout: 20000 }).then(() => true, () => false);
  const undrawn = await page.locator('[role=log] [data-chat-image-state="failed"] button[data-show]').first().waitFor({ timeout: 10000 }).then(() => true, () => false);
  const kinds = await page.locator('[role=log] [data-chat-image]').evaluateAll((els) => els.map((e) => e.getAttribute('data-chat-image')));
  check(pictureBack && undrawn && kinds.join() === 'tile,picture', `I12 after a reload the picture is read from the machine, and one that cannot be drawn says so (${kinds.join(',')})`);
  await page.locator('[role=log] [data-chat-image="picture"] button').first().click();
  const largeAgain = await large.waitFor({ timeout: 10000 }).then(() => true, () => false);
  check(largeAgain && (await page.locator('[data-image-view] [data-image-save]').count()) === 1, 'I12 and it opens large, with Save image');
  await page.keyboard.press('Escape');
  await large.waitFor({ state: 'detached', timeout: 10000 }).catch(() => {});
  // I13 (ADR-0199 Amendment B): an image alone, with no words, on a node that takes one.
  const aloneChooser = await pickImages();
  await aloneChooser.setFiles({ name: 'alone.gif', mimeType: 'image/gif', buffer: GIF });
  await page.locator('[data-composer-image]').waitFor({ timeout: 10000 });
  const sendable = await page.locator('[data-send]').isEnabled();
  const asked = await page.locator('[data-composer-images-note]').count();
  check(sendable && asked === 0, `I13 an image alone can be sent, and no line asks for words (send ${sendable ? 'on' : 'off'}, ${asked} note)`);
  await page.click('[data-send]');
  const alone = await page.waitForFunction(() => /images-only:1/.test(document.querySelector('[role=log]')?.textContent ?? ''), null, { timeout: 20000 }).then(() => true, () => false);
  check(alone, 'I13 the agent got the image block alone, no text block (images-only:1)');
  const last = page.locator('[role=log] [data-user-message]').last();
  await last.locator('[data-chat-image]').first().waitFor({ timeout: 10000 }).catch(() => {});
  const lone = { images: await last.locator('[data-chat-image]').count(), words: await last.locator('.whitespace-pre-wrap').count(), copy: await last.locator('[data-user-foot] button').count() };
  check(lone.images === 1 && lone.words === 0 && lone.copy === 0, `I13 its bubble is the image only: no line of words, no Copy (${JSON.stringify(lone)})`);
  if (shots) {
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await last.scrollIntoViewIfNeeded();
      await page.screenshot({ path: join(shots, `image-paste-e2e-alone-${theme}.png`) });
    }
  }
  // On a phone the same composer (drawn again at that width): an image waits there too, and its remove button takes it away.
  await page.setViewportSize({ width: 390, height: 844 });
  await page.waitForSelector('[data-composer-image-pick]', { state: 'attached', timeout: 15000 });
  const phoneChooser = await pickImages();
  await phoneChooser.setFiles({ name: 'screen.gif', mimeType: 'image/gif', buffer: GIF });
  await page.locator('[data-composer-image]').waitFor({ timeout: 10000 });
  await page.fill('form textarea', 'what is in it?');
  if (shots) {
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.screenshot({ path: join(shots, `image-paste-e2e-composer-phone-${theme}.png`) });
    }
  }
  const removeBox = await page.locator('[data-composer-image-remove]').boundingBox();
  await page.click('[data-composer-image-remove]');
  check((await page.locator('[data-composer-image]').count()) === 0 && (removeBox?.width ?? 0) > 0, 'I8 on a phone, an image waits and its remove button takes it away');
  check(stack.errors.length === 0, `no page errors${stack.errors.length ? `: ${stack.errors[0]}` : ''}`);
} catch (e) {
  check(false, e.message);
  if (shots) await stack?.page.screenshot({ path: join(shots, 'image-paste-e2e-failed.png') }).catch(() => {});
} finally {
  await stack?.close();
}
process.exit(failed ? 1 : 0);
