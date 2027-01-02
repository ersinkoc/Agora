import { lstatSync, readdirSync, rmSync } from 'node:fs';
import { dirname, resolve } from 'node:path';

const TWO_DAYS_MS = 2 * 24 * 60 * 60 * 1000;

export function cachePeriod(now = Date.now()): number {
  return Math.floor(now / TWO_DAYS_MS);
}

interface CacheEntry { name: string; directory: boolean; symbolicLink: boolean }

/** Only earlier numeric periods. The previous period also stays for overlapping runs. */
export function expiredCachePeriods(entries: readonly CacheEntry[], current: number): string[] {
  return entries.filter(({ name, directory, symbolicLink }) => directory && !symbolicLink
    && /^(0|[1-9]\d*)$/.test(name) && Number.isSafeInteger(Number(name)) && Number(name) < current - 1)
    .map(({ name }) => name);
}

/** Best effort: a cache or an old directory that cannot be removed never fails a test run. */
export function pruneCachePeriods(base: string, current: number): void {
  const root = resolve(base);
  try {
    const stat = lstatSync(root);
    if (!stat.isDirectory() || stat.isSymbolicLink()) return;
    const entries = readdirSync(root, { withFileTypes: true }).map((entry) => ({
      name: entry.name, directory: entry.isDirectory(), symbolicLink: entry.isSymbolicLink(),
    }));
    const expired = expiredCachePeriods(entries, current);
    if (expired.length) console.info('Vitest: removing older module-cache folders...');
    for (const name of expired) {
      const target = resolve(root, name);
      if (dirname(target) !== root) continue;
      try {
        const stat = lstatSync(target);
        if (stat.isDirectory() && !stat.isSymbolicLink()) rmSync(target, { recursive: true, force: true });
      } catch { /* another runner removed it, or this machine cannot remove it yet */ }
    }
  } catch { /* absent, inaccessible or linked cache root: leave it alone */ }
}

/** The repository uses `vitest run`; restart a watch server before leaving it open for two days. */
export function prepareTestCache(base: string, {
  now = Date.now(), args = process.argv, override = process.env.VITEST_FS_MODULE_CACHE_PATH,
  testing = Boolean(process.env.VITEST),
}: { now?: number; args?: readonly string[]; override?: string; testing?: boolean } = {}): string | undefined {
  if (override) return override;
  // Let Vitest parse the value, including its --flag=value form and kebab spelling.
  if (args.some((arg) => arg.split('=')[0]!.replaceAll('-', '').toLowerCase() === 'fsmodulecachepath')) return undefined;
  const period = cachePeriod(now);
  if (testing) pruneCachePeriods(base, period);
  return resolve(base, String(period));
}
