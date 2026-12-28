// t-11898 in a real browser: a chat agent's unsent words and waiting images stay when the window crosses the phone width (the
// conversation is drawn again there) and when the person opens another agent and comes back, as a terminal agent's words always did.
// They are kept for the window's connection only, per agent: the other agent's box starts empty. Only agora-fake-agent.
import { dirname, join } from 'node:path';
import { startStack, root } from './browser-harness.mjs';

let passed = 0;
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (ok) passed++; else failed++; };
const fake = join(dirname(process.env.AGORA_TEST_BINARY ?? process.env.AGORA_PERF_BIN ?? join(root, 'target/debug/agora')),
  `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
// The bytes of a GIF signature: a name tile in the composer (no browser draws them), which is all this needs.
const GIF = Buffer.from('GIF89a');

let stack;
try {
  stack = await startStack({ viewport: { width: 1280, height: 800 }, hostname: 'laptop', manifests: {
    'imaging.toml': `kind = "imaging-agent"\ndisplay_name = "Imaging agent"\nversion = "1"\nmin_engine = 47\n[structured]\nacp = { argv = ${JSON.stringify([fake, '--acp'])} }\n[paste]\nimage = "acp"\n`,
  } });
  const { page, run, proj } = stack;
  page.setDefaultTimeout(15000);
  const one = run(['agent', 'start', 'imaging-agent', '--cwd', proj]).match(/agent-\d+/)?.[0];
  const two = run(['agent', 'start', 'imaging-agent', '--cwd', proj]).match(/agent-\d+/)?.[0];
  const open = async (id) => {
    await page.evaluate((a) => { window.location.hash = `#/agent/laptop%2F${a}`; }, id);
    await page.waitForSelector('form textarea', { timeout: 30000 });
    await page.waitForSelector('[data-composer-image-pick]', { state: 'attached', timeout: 30000 });
    await page.waitForTimeout(500);
  };
  const box = () => page.inputValue('form textarea');
  const images = () => page.locator('[data-composer-image]').count();
  const draw = async (width, height) => {
    await page.setViewportSize({ width, height });
    await page.waitForSelector('form textarea', { timeout: 15000 });
    await page.waitForTimeout(800);
  };

  await open(one);
  await page.click('[data-composer-more] button');
  const [chooser] = await Promise.all([page.waitForEvent('filechooser', { timeout: 10000 }), page.click("[role=menu] [aria-label^='Add images']")]);
  await chooser.setFiles({ name: 'screen.gif', mimeType: 'image/gif', buffer: GIF });
  await page.locator('[data-composer-image]').waitFor({ timeout: 10000 });
  for (let i = 0; i < 5; i++) {
    await page.fill('form textarea', 'what is in it?');
    await page.waitForTimeout(300);
    if ((await box()) === 'what is in it?') break;
  }
  check((await box()) === 'what is in it?' && (await images()) === 1, 'the chat composer holds the words and one image');

  await draw(390, 844);
  check((await box()) === 'what is in it?', `on a phone's width the words are still in the box ("${await box()}")`);
  check((await images()) === 1, `and the image still waits (${await images()})`);

  await draw(1280, 800);
  check((await box()) === 'what is in it?' && (await images()) === 1, 'back at a desktop width, both are still there');

  await open(two);
  check((await box()) === '' && (await images()) === 0, "another agent's box starts empty");
  await open(one);
  check((await box()) === 'what is in it?' && (await images()) === 1, 'and coming back to the first agent, its words and image are there');
} catch (e) {
  console.error('FAIL', e);
  failed++;
} finally {
  await stack?.close?.();
}
console.log(`${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
