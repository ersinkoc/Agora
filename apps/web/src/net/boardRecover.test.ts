import { describe, expect, it } from 'vitest';
import { BOARD_RECOVER_CAPABILITY, addChunk, boardRecoverApi, downloadName, recoverErrorKey, sha256Hex, startDownload, verified, type Download, type Step } from './boardRecover';
import type { Live } from './live';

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

  it('refuses answers past the published chunk and record limits', () => {
    const chunkBytes = 512 * 1024;
    const sha256 = 'a'.repeat(64);
    const answer = (totalBytes: number, length = chunkBytes) => ({ totalBytes, sha256, chunk: new Uint8Array(length), nextOffset: 0 });
    expect(addChunk(startDownload(), answer(chunkBytes)).kind).toBe('done');
    expect(addChunk(startDownload(), answer(chunkBytes + 1, chunkBytes + 1))).toEqual({ kind: 'fault', fault: 'broken' });
    expect(addChunk(startDownload(), answer(chunkBytes * 2048 + 1))).toEqual({ kind: 'fault', fault: 'broken' });
  });

  it('names the file after the project and the record', () => {
    const sha = 'a'.repeat(64);
    expect(downloadName('github.com/acme/app', sha)).toBe('github.com-acme-app-board-aaaaaaaaaaaa.bin');
    expect(downloadName('../../etc', sha)).toBe('etc-board-aaaaaaaaaaaa.bin');
    expect(downloadName('', sha)).toBe('board-board-aaaaaaaaaaaa.bin');
  });
});

describe('the owner\'s recovery commands', () => {
  type Sent = { node: string; body: { boardRecover?: { projectId?: string; action?: number; offset?: number; expectedSha256?: string } } };
  function hub(answer: (r: NonNullable<Sent['body']['boardRecover']>) => object) {
    const sent: Sent[] = [];
    const command = (async (node: string, body: Sent['body']) => {
      sent.push({ node, body });
      return { boardRecover: answer(body.boardRecover ?? {}) };
    }) as unknown as Live['command'];
    return { sent, api: boardRecoverApi(command, [BOARD_RECOVER_CAPABILITY]) };
  }

  it('is offered only when the hub offers the capability', () => {
    expect(boardRecoverApi((async () => ({})) as unknown as Live['command'], ['board.history.v1'])).toBeUndefined();
  });

  it('STATUS names the refused record, and a board with nothing to recover is none', async () => {
    const sha256 = 'b'.repeat(64);
    const { api, sent } = hub(() => ({ totalBytes: 42, sha256 }));
    expect(await api?.status('p1')).toEqual({ totalBytes: 42, sha256 });
    expect(sent).toEqual([{ node: '', body: { boardRecover: { projectId: 'p1', action: 3 } } }]);
    const none = boardRecoverApi((async () => { throw { code: 'board.recover_not_needed', params: { project_id: 'p1' } }; }) as unknown as Live['command'], [BOARD_RECOVER_CAPABILITY]);
    expect(await none?.status('p1')).toBeUndefined();
    const refused = boardRecoverApi((async () => { throw { code: 'auth.forbidden' }; }) as unknown as Live['command'], [BOARD_RECOVER_CAPABILITY]);
    await expect(refused?.status('p1')).rejects.toEqual({ code: 'auth.forbidden' });
    expect(await hub(() => ({ totalBytes: 1, sha256: 'not hex' })).api?.status('p1')).toBeUndefined();
  });

  it('EXPORT asks chunk by chunk from each next offset and keeps only the verified record', async () => {
    const record = bytes(1000);
    const answer = await chunked(record, 400);
    const { api, sent } = hub(r => answer(r.offset ?? 0));
    const got = await api?.download('p1');
    expect(got?.kind === 'done' && got.bytes).toEqual(record);
    expect(sent.map(s => [s.body.boardRecover?.action, s.body.boardRecover?.offset])).toEqual([[1, 0], [1, 400], [1, 800]]);
    const forged = hub(r => ({ ...answer(r.offset ?? 0), chunk: bytes(answer(r.offset ?? 0).chunk.length, 5) }));
    expect(await forged.api?.download('p1')).toEqual({ kind: 'fault', fault: 'unverified' });
  });

  it('RESET sends the downloaded hash and reads what the hub keeps', async () => {
    const { api, sent } = hub(() => ({ keptCopies: 2, setAsideAtMs: 1700 }));
    expect(await api?.reset('p1', 'c'.repeat(64))).toEqual({ keptCopies: 2, setAsideAtMs: 1700 });
    expect(sent[0]?.body.boardRecover).toEqual({ projectId: 'p1', action: 2, expectedSha256: 'c'.repeat(64) });
  });

  it('says each refusal in its own words', () => {
    expect(recoverErrorKey({ code: 'board.recover_mismatch' })).toBe('board-recover-mismatch');
    expect(recoverErrorKey({ code: 'board.recover_not_needed' })).toBe('board-recover-not-needed');
    expect(recoverErrorKey({ code: 'auth.forbidden' })).toBe('board-recover-forbidden');
    expect(recoverErrorKey(new Error())).toBe('board-recover-failed');
  });
});
