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
// No real agent and no account: the agent is `sh` under a kind of its own whose manifest's `[paste]` says `path`, as Claude Code's and
// Codex's do, so the window's lookup reads it from the node's `agent.kinds` answer. Needs a node that offers agent.attach.v1 (t-11700):
// I1–I4 say so when it does not.
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-image-paste.mjs   (E2E_ENGINE=webkit runs it in WebKit;
//   E2E_SHOTS=<dir> saves the pane with its note in both themes)
import { existsSync, mkdirSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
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
const give = (page, kind, b64, name, type) => page.evaluate(({ kind, b64, names, type }) => {
  const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
  const dt = new DataTransfer();
  for (const name of names) dt.items.add(new File([bytes], name, { type }));
  const target = document.querySelector('.xterm-helper-textarea');
  if (kind === 'paste') { target.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true })); return; }
  const host = document.querySelector('.terminal-host');
  host.dispatchEvent(new DragEvent('dragover', { dataTransfer: dt, bubbles: true, cancelable: true }));
  host.dispatchEvent(new DragEvent('drop', { dataTransfer: dt, bubbles: true, cancelable: true }));
}, { kind, b64, names: [name].flat(), type });
const note = (page) => page.locator('.terminal-frame').getByText(/[Ii]mages? sent to|Only PNG|Sending the image/).first().innerText().catch(() => '');

let stack;
try {
  stack = await startStack({ viewport: { width: 1280, height: 800 }, hostname: 'laptop',
    // `[paste]` needs engine 47. The Shell's own manifest is replaced by one that says `path` too, which the window must ignore (rule c).
    manifests: {
      'pasting.toml': 'kind = "pasting-agent"\ndisplay_name = "Pasting agent"\nversion = "1"\nmin_engine = 47\n[process]\nlaunch = ["sh"]\n[paste]\nimage = "path"\n',
      'shell.toml': 'kind = "shell"\ndisplay_name = "Shell"\nversion = "1"\nmin_engine = 47\n[process]\nlaunch = ["sh"]\n[paste]\nimage = "path"\n',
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
  check(stack.errors.length === 0, `no page errors${stack.errors.length ? `: ${stack.errors[0]}` : ''}`);
} catch (e) {
  check(false, e.message);
  if (shots) await stack?.page.screenshot({ path: join(shots, 'image-paste-e2e-failed.png') }).catch(() => {});
} finally {
  await stack?.close();
}
process.exit(failed ? 1 : 0);
