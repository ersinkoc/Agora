import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { shellWanted } from './nav';

const kv = (v: string | null) => ({ getItem: () => v });

describe('the window shell is the default (t-3703 S5)', () => {
  it('is drawn unless this browser stores agora.shell=off', () => {
    expect(shellWanted(kv(null))).toBe(true);
    expect(shellWanted(kv('on'))).toBe(true);
    expect(shellWanted(kv('off'))).toBe(false);
    expect(shellWanted(undefined)).toBe(true);
  });
  it('is drawn when the storage cannot be read', () => {
    expect(shellWanted({ getItem: () => { throw new Error('blocked'); } })).toBe(true);
  });
  it('holds absolute parts with no positioned parent inside its clip, so a long list never scrolls the page', () => {
    const rule = /\n\.shell \{([^}]*)\}/.exec(readFileSync('src/shell/shell.css', 'utf8'))?.[1] ?? '';
    expect(rule).toMatch(/overflow: hidden/);
    expect(rule).toMatch(/position: relative/);
  });
});
