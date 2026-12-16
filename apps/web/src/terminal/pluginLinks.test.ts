import { Terminal, type IBufferCell, type IBufferLine } from '@xterm/xterm';
import { describe, expect, it, vi } from 'vitest';
import { readManifest } from '../plugins/package';
import type { LoadedPlugin, PluginState } from '../plugins/store';
import { baseManifest, ENTRY } from '../plugins/testPackage';
import { pluginLinkProvider, readPluginLinks } from './pluginLinks';

function plugin(id: string, pattern: string, allowed = true, state: LoadedPlugin['state'] = 'ready'): LoadedPlugin {
  const result = readManifest(baseManifest({ 'panel.js': ENTRY }, {
    id, name: id, capabilities: ['links.handle'],
    links: [{ id: 'ticket', panel: 'main', label: 'Ticket', pattern }],
  }));
  if (!result.ok) throw new Error(result.detail);
  return {
    plugin: { manifest: result.manifest, files: new Map() }, text: '', dev: true, state,
    granted: allowed ? ['links.handle'] : [],
  };
}

function grants(plugins: readonly LoadedPlugin[], safe = false): PluginState {
  return { plugins, safe, ready: true, replaced: [] };
}

function terminal(text: string, columns = [...text]) {
  const getCell = vi.fn((index: number) => {
    const ch = columns[index];
    if (ch === undefined) return undefined;
    return { getChars: () => ch, getWidth: () => ch === '界' ? 2 : ch === '' ? 0 : 1 } as IBufferCell;
  });
  const translateToString = vi.fn((_trim?: boolean, start?: number, end?: number) => text.slice(start, end));
  const line: IBufferLine = { getCell, translateToString, isWrapped: false, length: columns.length };
  const getLine = vi.fn(() => line);
  const getNullCell = vi.fn(() => undefined as unknown as IBufferCell);
  return { getLine, getNullCell, getCell, translateToString };
}

describe('plugin links at the pointer', () => {
  it('reads one requested buffer row and maps string offsets back to terminal cells', () => {
    const buffer = terminal('界AB-1', ['界', '', 'A', 'B', '-', '1']);
    const links = readPluginLinks(buffer, 9_975, 5, grants([plugin('issues', 'AB-[0-9]')]), true);
    expect(buffer.getLine.mock.calls).toEqual([[9_974]]);
    expect(buffer.translateToString.mock.calls).toEqual([[true]]);
    expect(links).toEqual([expect.objectContaining({
      pluginId: 'issues', patternId: 'ticket', text: 'AB-1',
      range: { start: { x: 3, y: 9_975 }, end: { x: 6, y: 9_975 } },
    })]);
  });

  it('uses a real xterm buffer with 10,000 rows of scrollback', async () => {
    const term = new Terminal({ allowProposedApi: true, rows: 4, cols: 40, scrollback: 10_000 });
    try {
      await new Promise<void>((done) => term.write('AB-0\r\n'.repeat(10_002) + '界AB-1', done));
      const buffer = term.buffer.active;
      const watched = { getLine: vi.fn((row: number) => buffer.getLine(row)), getNullCell: () => buffer.getNullCell() };
      const links = readPluginLinks(watched, buffer.length, 5, grants([plugin('issues', 'AB-[0-9]')]), true);
      expect(watched.getLine.mock.calls).toEqual([[buffer.length - 1]]);
      expect(links).toEqual([expect.objectContaining({
        text: 'AB-1', range: { start: { x: 3, y: buffer.length }, end: { x: 6, y: buffer.length } },
      })]);
    } finally {
      term.dispose();
    }
  });

  it('reads no row when the window is hidden, in safe mode, or lacks a ready grant', () => {
    const buffer = terminal('AB-1');
    const on = plugin('issues', 'AB-[0-9]');
    expect(readPluginLinks(buffer, 1, 1, grants([on]), false)).toEqual([]);
    expect(readPluginLinks(buffer, 1, 1, grants([on], true), true)).toEqual([]);
    expect(readPluginLinks(buffer, 1, 1, grants([plugin('issues', 'AB-[0-9]', false)]), true)).toEqual([]);
    expect(readPluginLinks(buffer, 1, 1, grants([plugin('issues', 'AB-[0-9]', true, 'held')]), true)).toEqual([]);
    expect(buffer.getLine).not.toHaveBeenCalled();
  });

  it('offers granted hub links and suppresses a queued click after replacement', () => {
    const buffer = terminal('AB-1');
    const on = { ...plugin('issues', 'AB-[0-9]'), dev: false };
    let state = grants([on]);
    const open = vi.fn();
    const source = pluginLinkProvider(() => buffer as unknown as import('@xterm/xterm').IBuffer, { state: () => state, show: vi.fn(), open }, () => true);
    const reply = vi.fn<Parameters<typeof source.provider.provideLinks>[1]>();
    source.move(1, 1);
    source.provider.provideLinks(1, reply);
    const link = reply.mock.calls[0]?.[0]?.[0];
    expect(link?.text).toBe('AB-1');
    const click = { isTrusted: true, button: 0 } as MouseEvent;
    link?.activate(click, 'AB-1');
    expect(open).toHaveBeenCalledTimes(1);
    state = grants([{ ...on, plugin: { ...on.plugin } }]);
    link?.activate(click, 'AB-1');
    expect(open).toHaveBeenCalledTimes(1);
  });

  it('does not read text from a blank cell or a line beyond the character cap', () => {
    const buffer = terminal(' AB-1');
    const state = grants([plugin('issues', 'AB-[0-9]')]);
    expect(readPluginLinks(buffer, 1, 1, state, true)).toBeUndefined();
    expect(buffer.translateToString).not.toHaveBeenCalled();
    const long = terminal('AB-1' + 'x'.repeat(1_997));
    expect(readPluginLinks(long, 1, 1, state, true)).toEqual([]);
  });

  it('gives the first granted plugin precedence', () => {
    const buffer = terminal('AB-1');
    const state = grants([plugin('first', 'AB-[0-9]'), plugin('second', 'AB-[0-9]')]);
    expect(readPluginLinks(buffer, 4, 1, state, true)).toEqual([
      expect.objectContaining({ pluginId: 'first', text: 'AB-1' }),
    ]);
  });

  it('waits for a populated cell on the same row and rechecks the grant on activation', () => {
    const buffer = terminal(' AB-1');
    const on = plugin('issues', 'AB-[0-9]');
    let state = grants([on]);
    const open = vi.fn();
    const show = vi.fn();
    const source = pluginLinkProvider(() => buffer as unknown as import('@xterm/xterm').IBuffer, { state: () => state, show, open }, () => true);
    const reply = vi.fn<Parameters<typeof source.provider.provideLinks>[1]>();
    source.move(1, 1);
    source.provider.provideLinks(1, reply);
    expect(reply).not.toHaveBeenCalled();
    source.move(1, 2);
    const link = reply.mock.calls[0]?.[0]?.[0];
    expect(link?.range).toEqual({ start: { x: 2, y: 1 }, end: { x: 2, y: 1 } });
    link?.hover?.({} as MouseEvent, 'AB-1');
    expect(show).toHaveBeenCalledWith(expect.objectContaining({ text: 'AB-1' }));
    link?.activate({ isTrusted: false, button: 0 } as MouseEvent, 'AB-1');
    expect(open).not.toHaveBeenCalled();
    state = grants([]);
    link?.activate({ isTrusted: true, button: 0 } as MouseEvent, 'AB-1');
    expect(open).not.toHaveBeenCalled();
    state = grants([on]);
    link?.activate({ isTrusted: true, button: 0 } as MouseEvent, 'AB-1');
    expect(open).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ text: 'AB-1' }));
    source.endMove();
    buffer.getLine.mockClear();
    source.provider.provideLinks(1, vi.fn());
    expect(buffer.getLine).not.toHaveBeenCalled();
  });

  it('never sends part of a composed terminal cell or an overlapping match', () => {
    const composed = terminal('AB\u0301', ['A', 'B\u0301']);
    expect(readPluginLinks(composed, 1, 1, grants([plugin('issues', 'AB')]), true)).toEqual([]);
    const overlaps = terminal('AAAAA');
    expect(readPluginLinks(overlaps, 1, 1, grants([plugin('issues', 'AA{1,2}')]), true)?.map((link) => link.text)).toEqual(['AAA', 'AA']);
  });
});
