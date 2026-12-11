// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { diffSource, hasLineCounts, lineTotals, readDiff } from '../net/diff';
import { ChangeFilesDisclosure } from './ChangeFilesDisclosure';

const bytes = (name: string) => new TextEncoder().encode(name);
const source = diffSource({ diffTruncated: true, paths: [
  { path: bytes('new.txt'), oldPath: bytes('old.txt'), status: 4, added: 0, removed: 0 },
  { path: bytes('changed.txt'), status: 2, added: 3, removed: 1 },
  { path: bytes('asset.bin'), status: 2, binary: true },
  { path: bytes('old-node.txt'), status: 2 },
] });

it('keeps numstat counts independently of unread text and distinguishes unknown from zero', () => {
  const files = readDiff(source);
  expect(files.map((file) => [file.path, hasLineCounts(file), file.binary, file.unread])).toEqual([
    ['new.txt', true, false, true], ['changed.txt', true, false, true],
    ['asset.bin', false, true, true], ['old-node.txt', false, false, true],
  ]);
  expect(lineTotals(files)).toEqual({ added: 3, removed: 1, counted: 2, incomplete: true });
});

it('loads only when opened and shows numeric counts, binary files and unavailable counts', async () => {
  setLanguage('en');
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  const load = vi.fn(async () => source);
  const agent = { id: 'one' } as AgentTileModel;
  try {
    await act(async () => { root.render(<ChangeFilesDisclosure agent={agent} load={load} />); });
    expect(load).not.toHaveBeenCalled();
    await act(async () => {
      const details = host.querySelector('details')!;
      details.open = true;
      details.dispatchEvent(new Event('toggle'));
    });
    expect(load).toHaveBeenCalledExactlyOnceWith(agent);
    const rows = [...host.querySelectorAll('li')].map((row) => row.textContent);
    expect(rows).toEqual(expect.arrayContaining([
      expect.stringContaining('+0 −0'), expect.stringContaining('+3 −1'),
      expect.stringContaining('Binary'), expect.stringContaining('Counts unavailable'),
    ]));
    expect(host.querySelector('p')?.textContent).toContain('+3 −1');
  } finally {
    await act(async () => root.unmount());
    host.remove();
  }
});
