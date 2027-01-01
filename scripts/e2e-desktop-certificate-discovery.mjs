// The packaged desktop connection form with its Tauri commands stubbed. The Rust suite exercises the TLS handshake and IPC grants.
// PW_DIR=<dir containing node_modules/playwright-core> CHROME=<chrome> node scripts/e2e-desktop-certificate-discovery.mjs
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { launch } from './e2e-engine.mjs';

const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const browser = await launch(pw, { executablePath: process.env.CHROME });
const shots = process.env.AGORA_SCREENSHOTS;
if (shots) mkdirSync(shots, { recursive: true });

const certificate = {
  ca_pem: '-----BEGIN CERTIFICATE-----\nYWJj\n-----END CERTIFICATE-----\n',
  fingerprint: 'BA:78:16:BF:8F:01:CF:EA:41:41:40:DE:5D:AE:22:23:B0:03:61:A3:96:17:7A:9C:B4:10:FF:61:F2:00:15:AD',
};
const hub = 'hub.test:7443';
// locales/en/desktop.ftl as the app renders it (`connect_words`); the two words that name a hub get the hub the app was given.
const words = {
  title: 'Connect to your Agora',
  intro: "Enter your Agora's address and get its certificate.",
  address: "Your Agora's address",
  ca: 'CA certificate',
  discover: 'Get it from this address',
  discovering: "Reading your Agora's certificate…",
  caHelp: "Get it from the address above, or run agora hub ca on the machine your Agora runs on and paste what it prints. agora hub ca path says where the file is.",
  compareFetched: 'Compare it with the certificate fingerprint “agora hub fingerprint” prints on the machine your Agora runs on.',
  confirmFetched: 'The fingerprints match',
  certificateChanged: 'This certificate differs from the one already shown or saved for this address. Compare the new fingerprint before connecting.',
  addressError: "Enter your Agora's address with its port, for example hub.example.com:7443.",
  certificateUnavailable: 'This address did not provide a usable certificate. Check the address or paste the certificate from the machine your Agora runs on.',
  confirm: 'Check that this certificate fingerprint matches the one “agora hub fingerprint” prints on the machine your Agora runs on, then connect.',
  connect: 'Connect',
  failed: 'Could not connect. Check the address and the certificate.',
  badca: "Get or paste the certificate for this address, and check its fingerprint before you connect.",
  unreachable: 'Your Agora did not answer. Check the address and that it is running.',
  untrusted: "The connection could not be verified. Check the address, and compare the certificate fingerprint with the one agora hub fingerprint prints on the machine your Agora runs on.",
  asked: '“agora desktop” filled this in for your Agora on this machine. Check the fingerprint against the one it printed, then connect.',
  askedca: "The certificate file “agora desktop” named could not be read as a certificate of at most 64 KB. Paste your Agora's ca.pem here.",
  askedca2: '“agora desktop” asked for this Agora with another certificate. The certificate above is the one this app trusted before.',
  useca: 'Use this certificate instead',
  busyFallback: "Your Agora's usual local address is busy, so the app opened it on another one for this run. It will ask you to sign in again.",
  cancel: 'Cancel',
  edit: 'Edit',
  cut: 'Cut',
  copy: 'Copy',
  paste: 'Paste',
  selectAll: 'Select all',
};
const wordsFor = (hub) => hub
  ? {
      ...words,
      askedother: `“agora desktop” asked for another Agora: ${hub}. The address and certificate above are the Agora this app connected to before.`,
      useother: `Use ${hub} instead`,
    }
  : words;
const assets = {
  '/': ['index.html', 'text/html'],
  '/shell.js': ['shell.js', 'text/javascript'],
  '/shell.css': ['shell.css', 'text/css'],
};

async function openForm(theme, locale, saved, connectAnswer) {
  const context = await browser.newContext({ colorScheme: theme, locale, viewport: { width: 640, height: 800 } });
  await context.route('http://desktop.test/**', async (route) => {
    const asset = assets[new URL(route.request().url()).pathname];
    if (!asset) return route.abort();
    const [file, contentType] = asset;
    await route.fulfill({ path: fileURLToPath(new URL(`../apps/desktop/ui/${file}`, import.meta.url)), contentType });
  });
  await context.addInitScript(({ certificate, saved, words, connectAnswer }) => {
    window.calls = [];
    window.__TAURI__ = { core: { invoke: async (method, args) => {
      window.calls.push({ method, args });
      if (method === 'saved') return saved;
      if (method === 'connect_words') return { tag: 'en', words: wordsFor(args?.hub) };
      if (method === 'ca_fingerprint') return args.caPem === saved?.ca_pem ? 'OLD' : certificate.fingerprint;
      if (method === 'connect') return connectAnswer ? connectAnswer : Promise.reject('untrusted');
      if (method === 'discover_hub_certificate') {
        if (args.hub === 'slow.test:7443') return new Promise((resolve) => { window.finishSlow = () => resolve(certificate); });
        if (args.hub === 'wrong.test:7443') throw 'certificate-unavailable';
        return certificate;
      }
    } } };
    function wordsFor(hub) {
      return hub
        ? { ...words,
            askedother: `“agora desktop” asked for another hub: ${hub}. The address and certificate above are the hub this app connected to before.`,
            useother: `Use ${hub} instead` }
        : words;
    }
  }, { certificate, saved, words, connectAnswer });
  const page = await context.newPage();
  await page.goto('http://desktop.test/');
  return { context, page };
}

// The standalone connection form has its own palette, outside the web widget kit.
async function assertTextContrast(page, theme) {
  const ratios = await page.evaluate(() => {
    const luminance = (rgb) => {
      const [r, g, b] = rgb.match(/\d+/g).map((part) => {
        const c = Number(part) / 255;
        return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
      });
      return 0.2126 * r + 0.7152 * g + 0.0722 * b;
    };
    const ratio = (selector, surface) => {
      const text = luminance(getComputedStyle(document.querySelector(selector)).color);
      const bg = luminance(getComputedStyle(document.querySelector(surface)).backgroundColor);
      return (Math.max(text, bg) + 0.05) / (Math.min(text, bg) + 0.05);
    };
    return [ratio('#go', '#go'), ratio('#error', 'body')];
  });
  assert.ok(ratios.every((r) => r >= 4.5), `${theme} connect and error text need 4.5:1, got ${ratios.join(', ')}`);
}

async function assertFingerprintLayout(page, width) {
  const layout = await page.locator('#print-value').evaluate((print) => {
    const text = document.createTreeWalker(print, NodeFilter.SHOW_TEXT);
    const first = text.nextNode();
    let last = first;
    const positions = [];
    for (let node = first; node; node = text.nextNode()) {
      last = node;
      for (let offset = 0; offset < node.length; offset++) {
        const char = document.createRange();
        char.setStart(node, offset);
        char.setEnd(node, offset + 1);
        const rect = char.getBoundingClientRect();
        positions.push({ top: rect.top, right: rect.right });
      }
    }
    const selection = window.getSelection();
    const range = document.createRange();
    range.setStart(first, 0);
    range.setEnd(last, last.length);
    selection.removeAllRanges();
    selection.addRange(range);
    const selected = selection.toString();
    selection.removeAllRanges();
    return { selected, positions };
  });
  assert.equal(layout.selected, certificate.fingerprint);
  const rows = new Map();
  for (let offset = 0; offset < layout.positions.length; offset += 3) {
    const byte = layout.positions.slice(offset, offset + 3);
    assert.ok(byte.every((char) => char.top === byte[0].top && char.right <= width),
      `fingerprint byte ${offset / 3 + 1} must stay together at ${width}px`);
    rows.set(byte[0].top, (rows.get(byte[0].top) ?? 0) + 1);
  }
  assert.deepEqual([...rows.values()], [8, 8, 8, 8], `fingerprint rows at ${width}px`);
}

try {
  for (const [theme, locale] of [['light', 'en'], ['dark', 'tr']]) {
    const { context, page } = await openForm(theme, locale);
    await page.locator('#hub').fill('slow.test:7443');
    await page.locator('#discover').click();
    await page.waitForFunction(() => window.finishSlow);
    await page.locator('#hub').fill('wrong.test:7443');
    await page.locator('#discover').click();
    await page.locator('#error').waitFor();
    await assertTextContrast(page, theme);
    await page.evaluate(() => window.finishSlow());
    assert.equal(await page.locator('#ca').inputValue(), '');
    assert.equal(await page.locator('#print').isVisible(), false);

    await page.locator('#hub').fill(hub);
    await page.locator('#discover').click();
    await page.locator('#confirm-fetched').waitFor();
    assert.equal(await page.locator('#print').textContent(), certificate.fingerprint);
    assert.match(await page.locator('#confirm').textContent(), /certificate fingerprint/);
    assert.equal(await page.locator('#go').isEnabled(), false);
    await page.locator('#form').dispatchEvent('submit');
    assert.equal(await page.evaluate(() => window.calls.filter((call) => call.method === 'connect').length), 0);
    for (const width of [640, 360]) {
      await page.setViewportSize({ width, height: 800 });
      await assertFingerprintLayout(page, width);
      if (shots) {
        const suffix = width === 640 ? '' : `-${width}`;
        await page.screenshot({ path: join(shots, `desktop-fetch-certificate-${theme}${suffix}.png`) });
      }
    }

    await page.locator('#fingerprint-confirmed').check();
    await page.locator('#ca').fill(`${certificate.ca_pem}\n`);
    assert.equal(await page.locator('#go').isEnabled(), false);
    await page.locator('#fingerprint-confirmed').check();
    assert.equal(await page.evaluate(() => window.calls.filter((call) => call.method === 'connect').length), 0);
    await page.locator('#go').click();
    assert.deepEqual(await page.evaluate(() => window.calls.filter((call) => call.method === 'connect')), [{
      method: 'connect', args: { hub, caPem: `${certificate.ca_pem}\n`, port: null, cause: 'submit' },
    }]);
    await page.locator('#hub').fill('other.test:7443');
    assert.equal(await page.locator('#ca').inputValue(), '');
    await page.locator('#ca').fill(certificate.ca_pem);
    await page.locator('#print').waitFor();
    assert.equal(await page.locator('#confirm-fetched').isVisible(), false);
    assert.equal(await page.locator('#go').isEnabled(), true);
    await context.close();
  }

  const saved = { hub, ca_pem: 'previous-cert', port: 4321 };
  const { context, page } = await openForm('light', 'en', saved);
  await page.locator('#error').waitFor();
  await page.locator('#discover').click();
  await page.locator('#certificate-changed').waitFor();
  assert.equal(await page.locator('#go').isEnabled(), false);
  assert.deepEqual(await page.evaluate(() => window.calls.filter((call) => call.method === 'connect')), [
    { method: 'connect', args: { hub, caPem: saved.ca_pem, port: saved.port, cause: 'saved' } },
  ]);
  await context.close();

  // t-11056: the saved hub's usual local port held by another program — the connect succeeds on another port, and the screen says so
  // (the hub will ask for a new sign-in) and waits for Connect instead of jumping to the page that would ask for one.
  const { context: busyContext, page: busyPage } = await openForm('dark', 'en', saved, 'http://127.0.0.1:53123/');
  await busyPage.locator('#note').waitFor();
  assert.equal(await busyPage.locator('#hub').inputValue(), hub);
  assert.match(await busyPage.locator('#note').textContent(), /sign in again/);
  assert.equal(await busyPage.locator('#go').isEnabled(), true);
  if (shots) await busyPage.screenshot({ path: join(shots, 'desktop-connect-busy-port-dark.png') });
  await busyContext.close();
  console.log('PASS desktop certificate discovery, stale replies, explicit confirmation, saved-pin change and busy-port note');
} finally {
  await browser.close();
}
