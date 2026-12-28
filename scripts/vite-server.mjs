// The one place a script starts Vite's development server (t-16055). Vite keeps the packages it prepares for the browser in one folder,
// `apps/web/node_modules/.vite`, and a server started with other options deletes it at once. Another script whose server was about to draw
// its first page then got 504 for React and hung. So each server here has a folder of its own, removed when the server closes or the
// script ends. Ones left by a script that was killed go with a later run.
import { createRequire } from 'node:module';
import { mkdtempSync, readdirSync, realpathSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const web = fileURLToPath(new URL('../apps/web', import.meta.url));
const vite = await import(pathToFileURL(createRequire(join(web, 'package.json')).resolve('vite')).href);
const PREFIX = 'agora-vite-';
const DAY_MS = 24 * 60 * 60 * 1000;

function sweep(temp) {
  for (const name of readdirSync(temp)) {
    const pid = new RegExp(`^${PREFIX}.*-(\\d+)-[^-]+$`).exec(name)?.[1];
    if (!pid) continue;
    try {
      if (Date.now() - statSync(join(temp, name)).mtimeMs < DAY_MS) continue;
      try { process.kill(Number(pid), 0); continue; } catch (e) { if (e.code !== 'ESRCH') continue; }
      rmSync(join(temp, name), { recursive: true, force: true });
    } catch { /* another script took it away first */ }
  }
}

/** Vite's `createServer(options)` with a cache folder of its own. */
export async function createServer(options) {
  const temp = realpathSync(tmpdir());
  sweep(temp);
  const cacheDir = mkdtempSync(join(temp, `${PREFIX}${basename(process.argv[1] ?? 'script', '.mjs')}-${process.pid}-`));
  const remove = () => rmSync(cacheDir, { recursive: true, force: true, maxRetries: 3 });
  process.once('exit', remove);
  const server = await vite.createServer({ ...options, cacheDir });
  const close = server.close.bind(server);
  server.close = async () => { try { await close(); } finally { remove(); } };
  return server;
}

// A browser check with build-only inputs. Preview serves only this run's files on loopback.
export async function serveBuild(options) {
  const temp = realpathSync(tmpdir());
  sweep(temp);
  const outDir = mkdtempSync(join(temp, `${PREFIX}build-${process.pid}-`));
  const remove = () => rmSync(outDir, { recursive: true, force: true, maxRetries: 3 });
  process.once('exit', remove);
  try {
    await vite.build({ ...options, build: { ...options.build, outDir, emptyOutDir: false } });
    const server = await vite.preview({ root: options.root, configFile: false, logLevel: 'error',
      build: { outDir }, preview: { host: '127.0.0.1', port: 0 } });
    return { port: server.httpServer.address().port, async close() {
      try { await server.close(); } finally { remove(); process.off('exit', remove); }
    } };
  } catch (error) {
    remove();
    process.off('exit', remove);
    throw error;
  }
}
