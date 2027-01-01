// @vitest-environment jsdom
// The desktop app's connect screen (apps/desktop/ui, ADR-0048 Amendment F, t-4246, t-11056), run as the app runs it: its index.html
// and shell.js in a page, with the app's commands answered here. Its words come from the app (`connect_words`); this stub keeps them
// in step with locales/en/desktop.ftl. agent-85's WHITE check (0.3.61): with a saved hub that did not answer and another hub asked
// for by `agora desktop`, the note "asked for the hub at X" sat right above the saved hub's fingerprint, so it read as X's.
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, describe, expect, it } from 'vitest';
import { installDesktopStillPage } from './desktopShell';

// The module's URL as a string (jsdom's own URL object is not one node:url takes); on Windows its pathname would be "/D:/…".
const ui = join(dirname(fileURLToPath(import.meta.url)), '../../../desktop/ui');
const html = readFileSync(join(ui, 'index.html'), 'utf8');
const script = readFileSync(join(ui, 'shell.js'), 'utf8');

const SAVED = { hub: 'old-hub:7444', ca_pem: '-----BEGIN CERTIFICATE-----OLD', port: 0 };
// A saved hub as the app writes it: its port is never 0 (`Saved::for_connection`).
const PINNED = { hub: 'old-hub:7444', ca_pem: '-----BEGIN CERTIFICATE-----OLD', port: 4321 };
const ASKED = { hub: 'new-hub:7444', ca_pem: '-----BEGIN CERTIFICATE-----NEW' };

// locales/en/desktop.ftl as the app renders it; the two words that name a hub are rendered with the hub the app was given.
const WORDS: Record<string, string> = {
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
const wordsFor = (hub: unknown) => hub
  ? {
      ...WORDS,
      askedother: `“agora desktop” asked for another Agora: ${String(hub)}. The address and certificate above are the Agora this app connected to before.`,
      useother: `Use ${String(hub)} instead`,
    }
  : WORDS;

type Call = [string, Record<string, unknown> | undefined];
function start(saved: typeof SAVED | null, asked: { hub: string; ca_pem: string | null } | null, connectAnswer?: string | ((n: number) => Promise<string>), failWords = false) {
  const calls: Call[] = [];
  document.documentElement.innerHTML = html.replace(/^[\s\S]*?<html[^>]*>/, '').replace(/<\/html>\s*$/, '');
  const invoke = (cmd: string, args?: Record<string, unknown>) => {
    calls.push([cmd, args]);
    switch (cmd) {
      case 'saved': return Promise.resolve(saved);
      case 'asked': return Promise.resolve(asked);
      case 'connect_words': return failWords ? Promise.reject(new Error('no words')) : Promise.resolve({ tag: 'en', words: wordsFor(args?.hub) });
      case 'ca_fingerprint': {
        const pem = String(args?.caPem ?? '');
        return pem.startsWith('-----BEGIN CERTIFICATE-----') ? Promise.resolve(`print of ${pem.slice(27).trim()}`) : Promise.reject(new Error('bad'));
      }
      case 'discover_hub_certificate': return Promise.resolve({ ca_pem: ASKED.ca_pem, fingerprint: 'print of NEW' });
      case 'connect': return typeof connectAnswer === 'function' ? connectAnswer(connects(calls).length) : connectAnswer ? Promise.resolve(connectAnswer) : Promise.reject('unreachable');
      default: return Promise.resolve(null);
    }
  };
  (window as unknown as { __TAURI__: unknown }).__TAURI__ = { core: { invoke } };
  new Function(script)();
  return calls;
}
const flush = async () => { for (let i = 0; i < 10; i++) await new Promise((ok) => setTimeout(ok, 0)); };
const $ = (id: string) => document.getElementById(id) as HTMLElement & HTMLInputElement;
const shown = (id: string) => !$(id).hidden;
const connects = (calls: Call[]) => calls.filter(([c]) => c === 'connect').map(([, a]) => a?.hub);

afterEach(() => { document.documentElement.innerHTML = ''; });

describe('the desktop connect screen with a hub asked for by agora desktop', () => {
  it('names the asked hub below the error, apart from the saved hub\'s fingerprint, and fills it in only when asked to', async () => {
    const calls = start(SAVED, ASKED);
    await flush();
    expect([$('hub').value, $('print').textContent]).toEqual(['old-hub:7444', 'print of OLD']);
    expect(shown('error') && shown('other') && shown('use-other')).toBe(true);
    expect($('other').textContent).toContain('new-hub:7444');
    expect($('use-other').textContent).toBe('Use new-hub:7444 instead');
    expect(shown('note')).toBe(false);
    // Below the error, outside the form: never read as the fingerprint's.
    expect($('error').compareDocumentPosition($('other')) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect($('form').contains($('other'))).toBe(false);
    expect($('use-other').getAttribute('type')).toBe('button');
    expect(connects(calls)).toEqual(['old-hub:7444']);
    $('use-other').click();
    await flush();
    expect([$('hub').value, $('ca').value, $('print').textContent]).toEqual(['new-hub:7444', ASKED.ca_pem, 'print of NEW']);
    expect(shown('note') && !shown('other') && !shown('use-other') && !shown('error')).toBe(true);
    expect(connects(calls)).toEqual(['old-hub:7444']);
    ($('form') as unknown as HTMLFormElement).requestSubmit();
    await flush();
    expect(connects(calls)).toEqual(['old-hub:7444', 'new-hub:7444']);
  });

  it('with no saved hub, fills the asked one in and connects nothing until Connect', async () => {
    const calls = start(null, ASKED);
    await flush();
    expect([$('hub').value, $('print').textContent, shown('note'), shown('other')]).toEqual(['new-hub:7444', 'print of NEW', true, false]);
    expect(connects(calls)).toEqual([]);
  });

  // F2041 (the desktop trust path audit, 2026-12-08): the hub is put into the words as it is, never read as a replacement pattern
  // (`$'`, `$\``, `$&`), which made the note and the button show pieces of their own template instead of the hub. With the words
  // rendered by the app (`connect_words`), the hub is data of the words themselves, and the screen places it as it came.
  it('names the asked hub exactly as it was given, `$` patterns included', async () => {
    const hub = "new$'hub$`x$&:7444";
    start(SAVED, { ...ASKED, hub });
    await flush();
    expect($('other').textContent).toBe(`“agora desktop” asked for another Agora: ${hub}. The address and certificate above are the Agora this app connected to before.`);
    expect($('use-other').textContent).toBe(`Use ${hub} instead`);
  });

  // agent-191 (2026-12-08, the desktop trust path audit): another hub is another address or another CA. After a CA change (a
  // takeover, a reinstall) `agora desktop` asks for the same address with the new CA, and the saved hub fails: the screen offers that
  // certificate the same way, apart from the saved one's fingerprint, and nothing connects until Connect.
  it('offers the certificate agora desktop asked for when it is another one for the same address', async () => {
    const calls = start(SAVED, { ...ASKED, hub: SAVED.hub });
    await flush();
    expect([$('hub').value, $('print').textContent]).toEqual(['old-hub:7444', 'print of OLD']);
    expect(shown('error') && shown('other') && shown('use-other')).toBe(true);
    expect($('other').textContent).toBe('“agora desktop” asked for this Agora with another certificate. The certificate above is the one this app trusted before.');
    expect($('use-other').textContent).toBe('Use this certificate instead');
    expect($('form').contains($('other'))).toBe(false);
    $('use-other').click();
    await flush();
    expect([$('hub').value, $('ca').value, $('print').textContent]).toEqual(['old-hub:7444', ASKED.ca_pem, 'print of NEW']);
    expect(connects(calls)).toEqual(['old-hub:7444']);
    ($('form') as unknown as HTMLFormElement).requestSubmit();
    await flush();
    expect(calls.filter(([c]) => c === 'connect').map(([, x]) => x?.caPem)).toEqual([SAVED.ca_pem, ASKED.ca_pem]);
  });

  it('says nothing more when the asked hub is the saved one with the same certificate, or nothing was asked', async () => {
    // The same certificate saved with other line ends is still the same one: judged by its fingerprint.
    for (const asked of [{ hub: SAVED.hub, ca_pem: SAVED.ca_pem }, { hub: SAVED.hub, ca_pem: `${SAVED.ca_pem}\r\n` }, { hub: SAVED.hub, ca_pem: null }, null]) {
      start(SAVED, asked);
      await flush();
      expect([shown('error'), shown('other'), shown('use-other')]).toEqual([true, false, false]);
    }
  });
});

describe('the way back and the busy port (t-11056)', () => {
  it('offers Cancel while the form is not the saved hub, and reconnects to it', async () => {
    const calls = start(SAVED, ASKED);
    await flush();
    // The form is the saved hub: nothing to undo.
    expect(shown('cancel')).toBe(false);
    $('use-other').click();
    await flush();
    expect(shown('cancel')).toBe(true);
    $('cancel').click();
    await flush();
    expect([$('hub').value, $('ca').value, $('print').textContent]).toEqual(['old-hub:7444', SAVED.ca_pem, 'print of OLD']);
    expect(shown('cancel')).toBe(false);
    expect(connects(calls)).toEqual(['old-hub:7444', 'old-hub:7444']);
    expect(calls.filter(([c]) => c === 'connect').map(([, a]) => a?.cause)).toEqual(['saved', 'cancel']);
  });

  it('says when the saved hub opened on another port (a new sign-in) and waits for Connect', async () => {
    const calls = start(PINNED, null, 'http://127.0.0.1:53123/');
    await flush();
    // The connect succeeded, but on another port than the saved one: the note names the new sign-in, the form is the saved hub
    // again, and Connect — not the app — opens the page.
    expect(shown('note') && $('note').textContent).toBe(WORDS.busyFallback);
    expect([$('hub').value, $('ca').value, $('print').textContent]).toEqual(['old-hub:7444', PINNED.ca_pem, 'print of OLD']);
    expect(shown('cancel')).toBe(false);
    expect(shown('error')).toBe(false);
    expect(connects(calls)).toEqual(['old-hub:7444']);
    expect(($('go') as unknown as HTMLButtonElement).disabled).toBe(false);
    // An edit leaves the held page behind: Connect connects the form as it is now.
    $('hub').value = 'other-hub:7443';
    $('hub').dispatchEvent(new Event('input', { bubbles: true }));
    await flush();
    expect(shown('note')).toBe(false);
    ($('form') as unknown as HTMLFormElement).requestSubmit();
    await flush();
    expect(connects(calls)).toEqual(['old-hub:7444', 'other-hub:7443']);
    expect(calls.filter(([c]) => c === 'connect').map(([, a]) => a?.cause)).toEqual(['saved', 'submit']);
  });

  // The saved port is the page's origin, where its sign-in and device key are (apps/desktop/README.md). F517450: Connect on the saved
  // hub, after it did not answer at start, asked for no port, so the hub came back signed out, and the new port was saved for good.
  it('connects the saved hub on its saved port with Connect too, and another hub or certificate on one of its own', async () => {
    for (const [hub, pem, port] of [
      [PINNED.hub, PINNED.ca_pem, 4321], [` ${PINNED.hub} `, `${PINNED.ca_pem}\n`, 4321], [PINNED.hub, ASKED.ca_pem, null], [ASKED.hub, PINNED.ca_pem, null],
    ] as const) {
      const calls = start(PINNED, null);
      await flush();
      $('hub').value = hub;
      $('ca').value = pem;
      $('ca').dispatchEvent(new Event('input', { bubbles: true }));
      await flush();
      ($('form') as unknown as HTMLFormElement).requestSubmit();
      await flush();
      expect(calls.filter(([c]) => c === 'connect').map(([, a]) => a?.port)).toEqual([4321, port]);
    }
  });

  it('says so when Connect finds the saved hub\'s port taken by another program, as the start does', async () => {
    const calls = start(PINNED, null, (n) => n === 1 ? Promise.reject('unreachable') : Promise.resolve('http://127.0.0.1:53123/'));
    await flush();
    ($('form') as unknown as HTMLFormElement).requestSubmit();
    await flush();
    expect(calls.filter(([c]) => c === 'connect').map(([, a]) => a?.port)).toEqual([4321, 4321]);
    expect(shown('note') && $('note').textContent).toBe(WORDS.busyFallback);
    expect(shown('error')).toBe(false);
  });

  it('has Connect enabled once the start settles: no saved hub, one that fails, or the words missing', async () => {
    for (const [saved, failWords] of [[null, false], [null, true], [PINNED, false], [PINNED, true]] as const) {
      start(saved, null, undefined, failWords);
      await flush();
      expect(($('go') as unknown as HTMLButtonElement).disabled).toBe(false);
    }
  });

  // F517451: two connects at once end in either order, and the last one's tunnel replaces the one under the page already open.
  it('makes no second connect while the saved hub is still being connected', async () => {
    let refuse: (code: string) => void = () => {};
    const calls = start(PINNED, null, (n) => new Promise((_, no) => { if (n === 1) refuse = no; }));
    await flush();
    const go = $('go') as unknown as HTMLButtonElement;
    expect(go.disabled).toBe(true);
    $('hub').value = ASKED.hub;
    $('hub').dispatchEvent(new Event('input', { bubbles: true }));
    $('ca').value = ASKED.ca_pem;
    $('ca').dispatchEvent(new Event('input', { bubbles: true }));
    await flush();
    ($('form') as unknown as HTMLFormElement).requestSubmit();
    await flush();
    expect(connects(calls)).toEqual([PINNED.hub]);
    refuse('unreachable');
    await flush();
    expect(go.disabled).toBe(false);
    ($('form') as unknown as HTMLFormElement).requestSubmit();
    await flush();
    expect(connects(calls)).toEqual([PINNED.hub, PINNED.hub]);
  });

  it('connects with a certificate fetched over the busy-port note, not the page held for the old one (F517452)', async () => {
    const calls = start(PINNED, null, 'http://127.0.0.1:53123/');
    await flush();
    expect(shown('note')).toBe(true);
    $('discover').click();
    await flush();
    expect(shown('note')).toBe(false);
    $('fingerprint-confirmed').click();
    ($('form') as unknown as HTMLFormElement).requestSubmit();
    await flush();
    expect(calls.filter(([c]) => c === 'connect').map(([, a]) => a?.caPem)).toEqual([PINNED.ca_pem, ASKED.ca_pem]);
  });

  it('takes the note about the asked hub away with Cancel, also when the saved hub still does not answer (F517453)', async () => {
    start(PINNED, ASKED);
    await flush();
    $('use-other').click();
    await flush();
    expect(shown('note')).toBe(true);
    $('cancel').click();
    await flush();
    expect([$('hub').value, shown('note'), shown('error')]).toEqual([PINNED.hub, false, true]);
  });

  it('falls back to the English words when the app does not answer, and wires the screen anyway', async () => {
    const calls = start(SAVED, null, undefined, true);
    await flush();
    // A connect screen is never blank: the English words stand in, the language is announced, and the listeners work.
    expect(document.documentElement.lang).toBe('en');
    expect(document.querySelector('h1')?.textContent).toBe(WORDS.title);
    expect([$('hub').value, $('print').textContent]).toEqual([SAVED.hub, 'print of OLD']);
    $('hub').value = 'other-hub:7443';
    $('hub').dispatchEvent(new Event('input', { bubbles: true }));
    await flush();
    expect(($('discover') as unknown as HTMLButtonElement).disabled).toBe(false);
    expect(shown('cancel')).toBe(true);
  });
});

describe('the page keeps still inside the desktop app (t-12496)', () => {
  const root = document.documentElement;
  afterEach(() => { root.style.removeProperty('overscroll-behavior'); });

  it('forbids the bounce there, and leaves a browser its own', () => {
    installDesktopStillPage(window);
    expect(root.style.getPropertyValue('overscroll-behavior')).toBe('');
    const app = Object.assign(Object.create(null) as object, { document, isTauri: true, __TAURI_INTERNALS__: { invoke: () => Promise.resolve(null) } });
    installDesktopStillPage(app as unknown as Window);
    expect(root.style.getPropertyValue('overscroll-behavior')).toBe('none');
  });

  it('is asked for by the entry, so the sign-in screen has it too', () => {
    expect(readFileSync(join(dirname(fileURLToPath(import.meta.url)), '../main.tsx'), 'utf8')).toMatch(/^installDesktopStillPage\(\);$/m);
  });
});
