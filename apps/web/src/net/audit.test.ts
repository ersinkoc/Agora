import { describe, expect, it } from 'vitest';
import { actionKey, loadAudit, outcomeKind, outcomeMark } from './audit';

const reply = (status: number, body: unknown = []) => (async () => new Response(JSON.stringify(body), { status })) as unknown as typeof fetch;

describe('audit', () => {
  it('lists the newest row first and asks for one person only when the name is plain', async () => {
    let seen = '';
    const f = (async (url: string) => { seen = url; return new Response(JSON.stringify([
      { id: 1, at_ms: 10, who: 'owner', action: 'sign_in', node: '', outcome: 'ok' },
      { id: 2, at_ms: 20, who: 'eda', session: 'a1b2c3', action: 'AgentStop', node: 'n1', outcome: 'auth.forbidden' },
    ])); }) as unknown as typeof fetch;
    const r = await loadAudit('tok', 'eda', f);
    expect(seen).toBe('/api/audit?limit=500&who=eda');
    expect(r.ok && r.rows.map((x) => x.id)).toEqual([2, 1]);
    // A row from a hub that predates sessions in the trail has none.
    expect(r.ok && r.rows.map((x) => x.session)).toEqual(['a1b2c3', '']);
    await loadAudit('tok', 'a b&c', f);
    expect(seen).toBe('/api/audit?limit=500');
  });
  // K14: a minute of terminal input is written when the minute closes and says when it began; by time, it sits where it happened.
  it('orders by time, not by order of writing, and keeps a rolled-up minute\'s count', async () => {
    const f = reply(200, [
      { id: 1, at_ms: 360_003, who: 'eda', action: 'TerminalInput', node: 'n1', outcome: 'approval.grant_required' },
      { id: 2, at_ms: 300_000, who: 'eda', action: 'TerminalInput[count=3]', node: 'n1', outcome: 'ok', count: 3 },
      { id: 3, at_ms: 360_000, who: 'eda', action: 'TerminalInput[count=2]', node: 'n1', outcome: 'ok', count: 2 },
      { id: 4, at_ms: 360_000, who: 'eda', action: 'AgentStop', node: 'n1', outcome: 'ok', count: 'x' },
    ]);
    const r = await loadAudit('tok', '', f);
    if (!r.ok) throw new Error('not ok');
    expect(r.rows.map((x) => [x.id, x.count])).toEqual([[1, undefined], [4, undefined], [3, 2], [2, 3]]);
  });

  // K18: the mark of a machine-reported decision; the outcome's kind stays the decision's.
  it('reads a decision outcome\'s mark and keeps its kind', () => {
    expect(outcomeMark('allowed_once:late')).toBe('late');
    expect(outcomeMark('allowed_always:machine')).toBe('machine');
    expect(outcomeMark('denied:machine')).toBe('machine');
    expect(outcomeMark('allowed_once')).toBeUndefined();
    expect(outcomeMark('ok:late')).toBeUndefined();
    expect(outcomeMark('denied:later')).toBeUndefined();
    expect(outcomeKind('allowed_once:late')).toBe('allowed-once');
    expect(outcomeKind('denied:machine')).toBe('denied');
    expect(outcomeKind('ok:late')).toBe('problem');
  });

  it('keeps the device a decision names', async () => {
    const r = await loadAudit('t', '', reply(200, [{ id: 1, at_ms: 1, who: '', action: 'approval.decision.edit', node: 'n', outcome: 'denied:machine', requested_device_id: 'web-1' }, { id: 2, at_ms: 0, who: 'o', action: 'AgentStop', node: 'n', outcome: 'ok', requested_device_id: '' }]));
    expect(r.ok && r.rows.map((x) => x.device)).toEqual(['web-1', undefined]);
  });

  it('says why it could not', async () => {
    expect(await loadAudit('t', '', reply(403))).toEqual({ ok: false, reason: 'owner-only' });
    expect(await loadAudit('t', '', reply(401))).toEqual({ ok: false, reason: 'signed-out' });
    expect(await loadAudit('t', '', reply(500))).toEqual({ ok: false, reason: 'failed' });
    expect(await loadAudit('t', '', (async () => { throw new Error('down'); }) as unknown as typeof fetch)).toEqual({ ok: false, reason: 'failed' });
  });
  it('makes audit row metadata visible', async () => {
    const r = await loadAudit('tok', '', reply(200, [{
      id: 1, at_ms: 10, who: 'Ow\u3164ner', session: 'se\u202ession', action: 'cu\u2066stom', node: 'no\u2800de', outcome: 'er\u034fror',
    }]));
    expect(r).toEqual({ ok: true, rows: [{
      id: 1, atMs: 10, who: 'Ow\\u{3164}ner', session: 'se\\u{202e}ssion', action: 'cu\\u{2066}stom', node: 'no\\u{2800}de', agentId: '', outcome: 'er\\u{34f}ror',
    }] });
  });
  it('verifies audit metadata across control and private-use characters', async () => {
    const r = await loadAudit('tok', '', reply(200, [{
      id: 2, at_ms: 20, who: 'İş\u0001', session: '会\ue000', action: 'a\u202eb', node: 'n\u2066', agent_id: 'agent\u202e', outcome: 'x\u3164',
    }]));
    expect(r.ok && r.rows[0]).toEqual({
      id: 2, atMs: 20, who: 'İş\\u{1}', session: '会\\u{e000}', action: 'a\\u{202e}b', node: 'n\\u{2066}', agentId: 'agent\\u{202e}', outcome: 'x\\u{3164}',
    });
  });
  it('names actions and outcomes', () => {
    expect(actionKey('AgentStop')).toBe('audit-action-agentstop');
    expect(actionKey('approval.decision.run')).toBe('audit-action-approval-decision-run');
    expect(['allowed_once', 'allowed_always', 'denied'].map(outcomeKind)).toEqual(['allowed-once', 'allowed-always', 'denied']);
    expect(actionKey('user.add')).toBe('audit-action-user-add');
    expect(['ok', 'sent', 'node.timeout'].map(outcomeKind)).toEqual(['done', 'sent', 'problem']);
  });
});
