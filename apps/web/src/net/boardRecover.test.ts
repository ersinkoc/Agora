import { describe, expect, it } from 'vitest';
import { addChunk, downloadName, sha256Hex, startDownload, verified, type Download, type Step } from './boardRecover';

const bytes = (n: number, seed = 1) => Uint8Array.from({ length: n }, (_, i) => (i * 31 + seed) & 0xff);

async function chunked(record: Uint8Array, size: number) {
  const sha256 = await sha256Hex(record);
  return (offset: number) => {
    const chunk = record.slice(offset, offset + size);
    const end = offset + chunk.length;
    return { totalBytes: record.length, sha256, chunk, nextOffset: end >= record.length ? 0 : end };
  };
}

function run(answer: (offset: number) => Parameters<typeof addChunk>[1]): Step {
  let d: Download = startDownload();
  for (let i = 0; i < 100; i++) {
    const step = addChunk(d, answer(d.offset));
    if (step.kind !== 'more') return step;
    d = step.download;
  }
  throw new Error('no end');
}

describe('board recovery download', () => {
  it('joins the chunks into the exact record and checks its hash', async () => {
    const record = bytes(1000);
    const step = run(await chunked(record, 300));
    expect(step.kind).toBe('done');
    if (step.kind !== 'done') return;
    expect(step.bytes).toEqual(record);
    expect(await verified(step)).toBe(true);
  });

  it('takes a record in one chunk, and an empty record', async () => {
    const one = run(await chunked(bytes(10), 512));
    expect(one.kind === 'done' && one.bytes.length).toBe(10);
    const empty = run(await chunked(new Uint8Array(), 512));
    expect(empty.kind === 'done' && empty.bytes.length).toBe(0);
  });

  it('keeps no file whose bytes are not the record the hub named', async () => {
    const record = bytes(100);
    const answer = await chunked(record, 40);
    const step = run(o => ({ ...answer(o), chunk: bytes(answer(o).chunk.length, 7) }));
    expect(step.kind).toBe('done');
    if (step.kind === 'done') expect(await verified(step)).toBe(false);
  });

  it('notices a record that changed between chunks', async () => {
    const first = await chunked(bytes(100), 40);
    const other = await chunked(bytes(100, 9), 40);
    expect(run(o => (o === 0 ? first(o) : other(o)))).toEqual({ kind: 'fault', fault: 'changed' });
    const longer = await chunked(bytes(120), 40);
    expect(run(o => (o === 0 ? first(o) : { ...longer(o), sha256: first(0).sha256 }))).toEqual({ kind: 'fault', fault: 'changed' });
  });

  it('refuses answers that skip, repeat, overrun or end early', async () => {
    const answer = await chunked(bytes(100), 40);
    expect(run(o => ({ ...answer(o), nextOffset: o === 0 ? 50 : answer(o).nextOffset }))).toEqual({ kind: 'fault', fault: 'broken' });
    expect(run(o => ({ ...answer(o), chunk: new Uint8Array(), nextOffset: o }))).toEqual({ kind: 'fault', fault: 'broken' });
    expect(run(o => ({ ...answer(o), chunk: bytes(200) }))).toEqual({ kind: 'fault', fault: 'broken' });
    expect(run(o => ({ ...answer(o), nextOffset: 0 }))).toEqual({ kind: 'fault', fault: 'broken' });
    expect(run(o => ({ ...answer(o), sha256: 'ABC' }))).toEqual({ kind: 'fault', fault: 'broken' });
  });

  it('names the file after the project and the record', () => {
    const sha = 'a'.repeat(64);
    expect(downloadName('github.com/acme/app', sha)).toBe('github.com-acme-app-board-aaaaaaaaaaaa.bin');
    expect(downloadName('../../etc', sha)).toBe('etc-board-aaaaaaaaaaaa.bin');
    expect(downloadName('', sha)).toBe('board-board-aaaaaaaaaaaa.bin');
  });
});
