// @vitest-environment jsdom
// The desktop app's connect screen (apps/desktop/ui, ADR-0048 Amendment F, t-4246), run as the app runs it: its index.html and shell.js
// in a page, with the app's commands answered here. agent-85's WHITE check (0.3.61): with a saved hub that did not answer and another
// hub asked for by `agora desktop`, the note "asked for the hub at X" sat right above the saved hub's fingerprint, so it read as X's.
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, describe, expect, it } from 'vitest';

// The module's URL as a string (jsdom's own URL object is not one node:url takes); on Windows its pathname would be "/D:/…".
const ui = join(dirname(fileURLToPath(import.meta.url)), '../../../desktop/ui');
const html = readFileSync(join(ui, 'index.html'), 'utf8');
const script = readFileSync(join(ui, 'shell.js'), 'utf8');

const SAVED = { hub: 'old-hub:7444', ca_pem: '-----BEGIN CERTIFICATE-----OLD', port: 0 };
const ASKED = { hub: 'new-hub:7444', ca_pem: '-----BEGIN CERTIFICATE-----NEW' };

type Call = [string, Record<string, unknown> | undefined];
function start(saved: typeof SAVED | null, asked: { hub: string; ca_pem: string | null } | null) {
  const calls: Call[] = [];
  document.documentElement.innerHTML = html.replace(/^[\s\S]*?<html[^>]*>/, '').replace(/<\/html>\s*$/, '');
  const invoke = (cmd: string, args?: Record<string, unknown>) => {
    calls.push([cmd, args]);
    switch (cmd) {
      case 'saved': return Promise.resolve(saved);
      case 'asked': return Promise.resolve(asked);
      case 'ca_fingerprint': {
        const pem = String(args?.caPem ?? '');
        return pem.startsWith('-----BEGIN CERTIFICATE-----') ? Promise.resolve(`print of ${pem.slice(27).trim()}`) : Promise.reject(new Error('bad'));
      }
      case 'connect': return Promise.reject('unreachable');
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
  // (`$'`, `$\``, `$&`), which made the note and the button show pieces of their own template instead of the hub.
  it('names the asked hub exactly as it was given, `$` patterns included', async () => {
    const hub = "new$'hub$`x$&:7444";
    start(SAVED, { ...ASKED, hub });
    await flush();
    expect($('other').textContent).toBe(`“agora desktop” asked for another hub: ${hub}. The address and certificate above are the hub this app connected to before.`);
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
    expect($('other').textContent).toBe('“agora desktop” asked for this hub with another certificate. The certificate above is the one this app trusted before.');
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
