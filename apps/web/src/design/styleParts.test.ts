// design/app.css is a list of parts and nothing else (t-15612). Their order is part of the look: of two rules equally strong the later one
// wins, so the kit stands after the pages it finishes and before those that change it.
import { readdirSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { readStyles } from './readStyles';

const app = readFileSync('src/design/app.css', 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');
// The two folders Tailwind must not read, wherever the working tree lies (t-18037). By their words: no other line may join them.
const NOT_READ = ["@source not '../../node_modules';", "@source not '../../dist';"];
const lines = app.split('\n').map((l) => l.trim()).filter(Boolean);
const imports = lines.filter((l) => !NOT_READ.includes(l));
const part = (l: string) => /^@import '\.\/parts\/([\w-]+)\.css';$/.exec(l)?.[1];

describe('the parts of the window’s styles', () => {
  it('app.css holds imports only, Tailwind and the tokens first, and at its end the two folders not to read', () => {
    expect(lines.slice(-2)).toEqual(NOT_READ);
    expect(lines).toHaveLength(imports.length + 2);
    expect(imports.slice(0, 2)).toEqual(["@import 'tailwindcss';", "@import './tokens.css';"]);
    expect(imports.slice(2).filter((l) => !part(l))).toEqual([]);
  });
  it('every file of parts/ is loaded once', () => {
    expect(imports.slice(2).map(part).sort()).toEqual(readdirSync('src/design/parts').map((f) => f.replace(/\.css$/, '')).sort());
  });
  it('the base comes first; requests, machines and settings come after the kit they change', () => {
    const order = imports.slice(2).map(part);
    expect(order[0]).toBe('base');
    const kit = order.indexOf('kit');
    for (const p of ['requests', 'machines', 'settings']) expect(order.indexOf(p), p).toBeGreaterThan(kit);
    for (const p of ['shared', 'panes', 'home', 'team', 'chat', 'board', 'start']) expect(order.indexOf(p), p).toBeLessThan(kit);
  });
  it('a test that reads the styles gets every part', () => {
    const css = readStyles();
    expect(css).not.toContain("@import './parts/");
    for (const s of ['.kit-btn {', '.machines {', '.board-lane-row {', '.composer-images {']) expect(css).toContain(s);
  });
});
