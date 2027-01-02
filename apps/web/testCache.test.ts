import { afterEach, describe, expect, it } from 'vitest';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { cachePeriod, expiredCachePeriods, prepareTestCache, pruneCachePeriods } from './testCache';

const scratch: string[] = [];
function fixture(): string {
  const root = mkdtempSync(join(tmpdir(), 'vitest-periods-'));
  scratch.push(root);
  return root;
}
afterEach(() => { for (const root of scratch.splice(0)) rmSync(root, { recursive: true, force: true }); });

describe('the test module cache periods', () => {
  it('uses the same directory for two UTC days, independent of the local timezone', () => {
    const period = cachePeriod(Date.parse('2027-01-01T00:00:00Z'));
    expect(cachePeriod(Date.parse('2027-01-01T23:59:59.999Z'))).toBe(period);
    // Test the exact boundary rather than assuming a calendar date starts a period.
    expect(cachePeriod(period * 172_800_000 + 172_799_999)).toBe(period);
    expect(cachePeriod((period + 1) * 172_800_000)).toBe(period + 1);
  });

  it('selects only old, canonical numeric directories and keeps the previous and future periods', () => {
    const names = ['0', '8', '9', '10', '11', '08', '-1', '1.0', '1e1', '../8', 'watch', '_metadata.json', '9007199254740992'];
    const entries = names.map((name) => ({ name, directory: true, symbolicLink: false }));
    entries.push({ name: '6', directory: false, symbolicLink: false }, { name: '7', directory: true, symbolicLink: true });
    expect(expiredCachePeriods(entries, 10)).toEqual(['0', '8']);
  });

  it('removes old directories while keeping current, previous, future and unrelated files', () => {
    const root = fixture();
    const cache = join(root, '.vitest-cache-by-days');
    for (const name of ['8', '9', '10', '11', 'watch', '08']) {
      mkdirSync(join(cache, name), { recursive: true });
      writeFileSync(join(cache, name, 'module'), name);
    }
    writeFileSync(join(cache, '7'), 'a regular file');
    const legacy = join(root, '.vitest-cache');
    mkdirSync(legacy);
    writeFileSync(join(legacy, 'module'), 'legacy');
    pruneCachePeriods(cache, 10);
    expect(existsSync(join(cache, '8'))).toBe(false);
    for (const name of ['9', '10', '11', 'watch', '08']) expect(readFileSync(join(cache, name, 'module'), 'utf8')).toBe(name);
    expect(readFileSync(join(cache, '7'), 'utf8')).toBe('a regular file');
    expect(readFileSync(join(legacy, 'module'), 'utf8')).toBe('legacy');
    expect(() => pruneCachePeriods(cache, 10)).not.toThrow();
  });

  it('does not follow a linked old directory or a linked cache root', () => {
    const root = fixture();
    const outside = join(root, 'outside');
    const cache = join(root, 'cache');
    mkdirSync(outside);
    mkdirSync(cache);
    writeFileSync(join(outside, 'keep'), 'kept');
    symlinkSync(outside, join(cache, '8'), 'junction');
    pruneCachePeriods(cache, 10);
    expect(existsSync(join(cache, '8'))).toBe(true);
    expect(readFileSync(join(outside, 'keep'), 'utf8')).toBe('kept');
    const linkedRoot = join(root, 'linked-root');
    symlinkSync(cache, linkedRoot, 'junction');
    mkdirSync(join(cache, '7'));
    pruneCachePeriods(linkedRoot, 10);
    expect(existsSync(join(cache, '7'))).toBe(true);
  });

  it('leaves absent paths and a non-directory root alone', () => {
    const root = fixture();
    expect(() => pruneCachePeriods(join(root, 'absent'), 10)).not.toThrow();
    const file = join(root, 'file');
    writeFileSync(file, 'kept');
    expect(() => pruneCachePeriods(file, 10)).not.toThrow();
    expect(readFileSync(file, 'utf8')).toBe('kept');
  });

  it('uses the same warm directory in a period and removes old ones only for a test run', () => {
    const root = fixture();
    const now = 10 * 172_800_000;
    mkdirSync(join(root, '8'));
    const options = { now, args: [], override: '', testing: false };
    expect(prepareTestCache(root, options)).toBe(join(root, '10'));
    expect(existsSync(join(root, '8'))).toBe(true);
    expect(prepareTestCache(root, { ...options, testing: true })).toBe(join(root, '10'));
    expect(existsSync(join(root, '8'))).toBe(false);
    expect(prepareTestCache(root, { ...options, now: now + 60_000 })).toBe(join(root, '10'));
  });

  it('keeps explicit CLI and environment cache paths and does not prune another cache', () => {
    const root = fixture();
    mkdirSync(join(root, '8'));
    const options = { now: 10 * 172_800_000, args: [], override: '', testing: true };
    for (const args of [
      ['run', '--fsModuleCachePath', './custom'],
      ['run', '--fsModuleCachePath=./custom'],
      ['run', '--fs-module-cache-path', './custom'],
    ]) expect(prepareTestCache(root, { ...options, args })).toBeUndefined();
    expect(prepareTestCache(root, { ...options, override: './from-env' })).toBe('./from-env');
    expect(existsSync(join(root, '8'))).toBe(true);
  });
});
