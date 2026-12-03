import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { approvalFailureKey, signedMessage, signedMessageV2, toHex } from './approval';
import { approvalList, emptyView, applyEvent } from './view';

// ADR-0028 Amendment A: the window signs a single decision over the same bytes the node verifies (the shared vectors).
interface Vector { name: string; node: string; approval_id: string; approved: boolean; action: string; detail: string; hex: string }
const vectors = JSON.parse(readFileSync('../../schema/fixtures/signing/approval-v2.json', 'utf8')) as { cases: Vector[] };

describe('a single decision that names what was read', () => {
  it('signs the shared agora-approval-v2 vectors byte for byte', async () => {
    expect(vectors.cases.length).toBeGreaterThanOrEqual(4);
    for (const c of vectors.cases) {
      expect(toHex(await signedMessageV2(c.node, c.approval_id, c.approved, c.action, c.detail)), c.name).toBe(c.hex);
    }
  });
  it('is never the older message', async () => {
    const v2 = await signedMessageV2('n', 'ap', true, 'run_command', 'ls');
    expect(toHex(v2)).not.toBe(toHex(signedMessage('n', 'ap', true)));
  });
  it('says what a refusal for the older signature means', () => {
    expect(approvalFailureKey('approval.signature_required')).toBe('approval-signature-required');
  });
});

describe('the machine says which it verifies', () => {
  it('carries signedDetail from the request to the card, and leaves it off for a machine that did not say it', () => {
    const v = emptyView();
    applyEvent(v, 1, { producerId: 'n', body: 'approvalRequested', approvalRequested: { approvalId: 'ap-1', agentId: 'a', action: 'run_command', detail: 'git push', signedDetail: true } });
    applyEvent(v, 2, { producerId: 'n', body: 'approvalRequested', approvalRequested: { approvalId: 'ap-2', agentId: 'a', action: 'run_command', detail: 'ls' } });
    const cards = new Map(approvalList(v).map((a) => [a.localId, a]));
    expect(cards.get('ap-1')?.signedDetail).toBe(true);
    expect(cards.get('ap-2')?.signedDetail).toBeUndefined();
  });
});
