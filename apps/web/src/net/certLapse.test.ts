import { describe, expect, it } from 'vitest';
import { certEnded, lapseDue, lapseKey } from './certLapse';
import { emptyView, machines, type NodeV, type View } from './view';

const DAY = 86_400_000;
const END = 100 * DAY;
const node = (over: Partial<NodeV> = {}): NodeV => ({ hostname: 'm', os: 'linux', online: false, lastEventMs: END - 5 * DAY, agentsRunning: 0, certEndsMs: END, ...over });
const viewOf = (n: NodeV, snapshotAtMs?: number): View => {
  const v = emptyView();
  v.nodes.set('m', n);
  if (snapshotAtMs !== undefined) v.snapshotAtMs = snapshotAtMs;
  return v;
};

describe('a machine whose certificate ended (t-6183)', () => {
  it('needs to join again only offline, last heard from before its end, and with that end the hub said after it', () => {
    expect(certEnded(node(), END + 1)).toBe(END);
    expect(certEnded(node(), END)).toBe(END);
    expect(certEnded(node(), END - 1), 'the end came after the snapshot: it may have renewed since').toBeUndefined();
    expect(certEnded(node({ online: true }), END + 1)).toBeUndefined();
    expect(certEnded(node({ certEndsMs: undefined }), END + 1), 'not known').toBeUndefined();
    expect(certEnded(node({ lastEventMs: END + 1 }), END + 2), 'heard from after it: it renewed').toBeUndefined();
    expect(certEnded(node({ forgotten: true }), END + 1)).toBeUndefined();
    expect(certEnded(node(), undefined), 'no snapshot yet').toBeUndefined();
  });

  it('the machine list says it with the end', () => {
    expect(machines(viewOf(node(), END + 1))[0]?.certEndedMs).toBe(END);
    expect(machines(viewOf(node(), END - 1))[0]?.certEndedMs).toBeUndefined();
  });

  it('a fresh snapshot is due once an end held from an older snapshot has passed, and not again for that end', () => {
    const v = viewOf(node(), END - DAY);
    expect(lapseDue(v, END - 1, new Set())).toEqual({ due: [], nextAt: END });
    expect(lapseDue(v, END, new Set())).toEqual({ due: [lapseKey('m', END)] });
    expect(lapseDue(v, END + 1, new Set([lapseKey('m', END)]))).toEqual({ due: [] });
    // Its end is already the hub's word after it, an online machine, and one heard from since: nothing to ask.
    expect(lapseDue(viewOf(node(), END + 1), END + 2, new Set())).toEqual({ due: [] });
    expect(lapseDue(viewOf(node({ online: true }), END - DAY), END + 1, new Set())).toEqual({ due: [] });
    expect(lapseDue(viewOf(node({ lastEventMs: END + 1 }), END - DAY), END + 2, new Set())).toEqual({ due: [] });
  });
});
