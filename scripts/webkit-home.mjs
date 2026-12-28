// Every start of Playwright's WebKit goes through here (t-16919). WebKit on macOS seals a page's stored keys with one of its own, which it
// keeps in the login keychain: started in the person's home, a test writes to the person's keychain. So there the browser gets a scratch
// home, which has no login keychain. WebKit then refuses to store a key, and the window would have no device: `keepKeys` stores the test's
// own throwaway keys as plain text in the test's profile instead. What it cannot show: that WebKit keeps a key that cannot be read out.
// Elsewhere nothing changes.
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { scratchHomeEnv } from './scratch-home.mjs';

/** Starts WebKit from the script's playwright-core (WEBKIT names its executable, else Playwright's own). */
export async function launchWebKit(pw) {
  const options = process.env.WEBKIT ? { executablePath: process.env.WEBKIT } : {};
  if (process.platform !== 'darwin') return pw.webkit.launch(options);
  const home = mkdtempSync(join(tmpdir(), 'agora-webkit-home-'));
  const remove = () => rmSync(home, { recursive: true, force: true, maxRetries: 3 });
  process.once('exit', remove);
  const browser = await pw.webkit.launch({ ...options, env: { ...process.env, ...scratchHomeEnv(home), CFFIXED_USER_HOME: home } });
  browser.on('disconnected', () => { try { remove(); } catch { /* a last write; the exit takes it */ } });
  const newContext = browser.newContext.bind(browser);
  browser.newContext = async (o) => {
    const context = await newContext(o);
    await context.addInitScript(keepKeys);
    return context;
  };
  // A page straight from the browser has a context of its own, which goes with it.
  browser.newPage = async (o) => {
    const context = await browser.newContext(o);
    const page = await context.newPage();
    page.on('close', () => void context.close().catch(() => {}));
    return page;
  };
  return browser;
}

// Runs in the page, before its own code. The keys the page makes are made readable, so their text can be kept (localStorage, one entry a
// key); a stored record holds the entry's name, and reading it gives the key back, as unreadable as the page asked for.
function keepKeys() {
  if (!globalThis.crypto?.subtle || !globalThis.indexedDB) return;
  let kept;
  try { kept = window.localStorage; } catch { return; } // a frame with no storage of its own
  const PREFIX = 'agora.test.key.';
  const { subtle } = crypto;
  const names = new WeakMap();
  const keys = new Map();
  const restore = async (name) => {
    if (keys.has(name)) return;
    const { jwk, algorithm, extractable, usages } = JSON.parse(kept.getItem(name));
    const key = await subtle.importKey('jwk', jwk, algorithm, extractable, usages);
    keys.set(name, key);
    names.set(key, name);
  };
  const restoreAll = () => Promise.all(Object.keys(kept).filter((name) => name.startsWith(PREFIX)).map(restore));

  const generateKey = subtle.generateKey.bind(subtle);
  subtle.generateKey = async (algorithm, extractable, usages) => {
    const made = await generateKey(algorithm, true, usages);
    if (!made.privateKey) return extractable ? made : generateKey(algorithm, extractable, usages); // a shared key is never stored
    const pair = {};
    for (const [part, key] of Object.entries({ publicKey: made.publicKey, privateKey: made.privateKey })) {
      const name = PREFIX + crypto.randomUUID();
      const { name: kind, namedCurve, hash } = key.algorithm;
      kept.setItem(name, JSON.stringify({
        jwk: { ...await subtle.exportKey('jwk', key), ext: true }, usages: key.usages, extractable: part === 'publicKey' || extractable,
        algorithm: { name: kind, ...(namedCurve ? { namedCurve } : {}), ...(hash ? { hash: hash.name } : {}) },
      }));
      await restore(name);
      pair[part] = keys.get(name);
    }
    return pair;
  };

  const swap = (value, f) => {
    const out = f(value);
    if (out !== value || value === null || typeof value !== 'object') return out;
    if (Array.isArray(value)) return value.map((x) => swap(x, f));
    if (Object.getPrototypeOf(value) !== Object.prototype) return value;
    return Object.fromEntries(Object.entries(value).map(([k, x]) => [k, swap(x, f)]));
  };
  const hide = (x) => (x instanceof CryptoKey && names.has(x) ? { agoraTestKey: names.get(x) } : x);
  const show = (x) => (typeof x?.agoraTestKey === 'string' ? keys.get(x.agoraTestKey) ?? (() => { throw new Error('a test key is not read back yet'); })() : x);
  for (const method of ['put', 'add']) {
    const real = IDBObjectStore.prototype[method];
    IDBObjectStore.prototype[method] = function (value, ...key) { return real.call(this, swap(value, hide), ...key); };
  }
  const result = Object.getOwnPropertyDescriptor(IDBRequest.prototype, 'result');
  Object.defineProperty(IDBRequest.prototype, 'result', { ...result, get() { return swap(result.get.call(this), show); } });
  // The page opens the store before it reads a key: the opening waits until every key kept so far is back (another tab's too).
  const opened = Object.getOwnPropertyDescriptor(IDBRequest.prototype, 'onsuccess');
  Object.defineProperty(IDBOpenDBRequest.prototype, 'onsuccess', {
    configurable: true,
    get() { return opened.get.call(this); },
    set(f) { opened.set.call(this, f && ((e) => { void restoreAll().then(() => f.call(this, e)); })); },
  });
}
