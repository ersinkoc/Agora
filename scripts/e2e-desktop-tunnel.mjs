// What the window needs from the desktop app's tunnel, in a real browser with no desktop (t-13191): a throw-away hub and node, and the
// window's page loaded through the tunnel itself (`crates/agora-desktop-tunnel`; browser-harness.mjs, E2E_TUNNEL). The sign-in, the
// live connection and a shell's start go through it, and a plugin's sandboxed frame runs: its origin is opaque, so the browser asks for
// its script as `Sec-Fetch-Site: cross-site`, which the tunnel refused from 0.3.88 on (t-6678).
//
//   (cd apps/web && npm ci && npm run gen && npm run build); cargo build -p agora -p agora-fake-agent
//   cargo build -p agora-desktop-tunnel --example mirror_harness
//   PW_DIR=<dir with node_modules/playwright-core> [E2E_ENGINE=webkit] node scripts/e2e-desktop-tunnel.mjs
//
// Any other script on startStack runs through the tunnel too, with E2E_TUNNEL=1.
process.env.E2E_TUNNEL = '1';
const { startStack } = await import('./browser-harness.mjs');
const { checkPluginTerminalLink } = await import('./plugin-terminal-link.mjs');

let failed = 0;
const check = (ok, what) => { if (!ok) failed += 1; console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); };
const engine = process.env.E2E_ENGINE === 'webkit' ? 'webkit' : 'chromium';
const stack = await startStack();
try {
  const { page, origin } = stack;
  check(new URL(page.url()).origin === origin && origin.startsWith('http://127.0.0.1:'), 'the window signed in through the tunnel');
  await stack.start('Shell');
  await page.locator('.xterm-screen').first().waitFor({ timeout: 20000 });
  check(true, 'a shell starts and its terminal is drawn over the tunnel');
  check(stack.errors.length === 0, `no page errors (${stack.errors.join(' | ')})`);
  await checkPluginTerminalLink(page.context().browser(), origin, engine, check);
} catch (e) {
  failed += 1;
  console.log(`FAIL ${e.message.split('\n')[0]}`);
} finally {
  await stack.close();
}
if (failed) { console.log(`\n${failed} failed in ${engine}`); process.exit(1); }
console.log(`\nall passed in ${engine}`);
