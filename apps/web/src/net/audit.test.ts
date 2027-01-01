import { describe, expect, it } from 'vitest';
import { actionKey } from '../pages/auditWords';
import { loadAudit, outcomeKind, outcomeMark } from './audit';

const reply = (status: number, body: unknown = []) => (async () => new Response(JSON.stringify(body), { status })) as unknown as typeof fetch;

describe('audit', () => {
  it('lists the newest row first and asks for one person only when the name is plain', async () => {
    let seen = '';
    const f = (async (url: string) => { seen = url; return new Response(JSON.stringify([
      { id: 1, at_ms: 10, who: 'owner', action: 'sign_in', node: '', outcome: 'ok' },
      { id: 2, at_ms: 20, who: 'eda', session: 'a1b2c3', action: 'AgentStop', node: 'n1', outcome: 'auth.forbidden' },
    ])); }) as unknown as typeof fetch;
    const r = await loadAudit('tok', 'eda', f);
    expect(seen).toBe('/api/audit?limit=501&who=eda');
    expect(r.ok && r.rows.map((x) => x.id)).toEqual([2, 1]);
    // A row from a hub that predates sessions in the trail has none.
    expect(r.ok && r.rows.map((x) => x.session)).toEqual(['a1b2c3', '']);
    // F519062: text no id can come of is nobody's: no rows, and the hub is not asked for everyone's.
    seen = '';
    expect(await loadAudit('tok', '&', f)).toEqual({ ok: true, rows: [], older: false });
    expect(seen).toBe('');
  });
  // F519062: a person's id keeps the letters of their name ("Ayşe K." is `ayşe-k` on the hub), sent percent-encoded.
  it('asks for a person whose id has letters beyond ASCII', async () => {
    let seen = '';
    const f = (async (url: string) => { seen = url; return new Response('[]'); }) as unknown as typeof fetch;
    await loadAudit('tok', 'ayşe-k', f);
    expect(seen).toBe('/api/audit?limit=501&who=ay%C5%9Fe-k');
  });
  // F519062: the Person field is free text; what is typed is made into an id as the hub makes one of a name (`Users::add`).
  it('asks for the id the hub made of the name typed', async () => {
    let seen = '';
    const f = (async (url: string) => { seen = url; return new Response('[]'); }) as unknown as typeof fetch;
    const who = async (typed: string) => { seen = ''; await loadAudit('tok', typed, f); return seen ? decodeURIComponent(new URL(seen, 'http://h').searchParams.get('who') ?? '') : undefined; };
    expect(await who('Ayşe K.')).toBe('ayşe-k');
    expect(await who('AYŞE-K')).toBe('ayŞe-k'); // only ASCII is lowered, as on the hub
    expect(await who('Ays\u0327e K.')).toBe('ayşe-k'); // a decomposed ş, as text pasted from a Mac may hold
    expect(await who('Eda ')).toBe('eda');
    expect(await who('EDA')).toBe('eda');
    expect(await who('eda-2')).toBe('eda-2');
    expect(await who('a b&c')).toBe('a-b-c');
    // Nothing an id can come of: nobody's, and the hub is not asked.
    expect(await who('..')).toBeUndefined();
    expect(await loadAudit('tok', ' - ', f)).toEqual({ ok: true, rows: [], older: false });
  });
  // F519063: the page shows the newest 500; one more is asked for so it can say that older ones are left out.
  it('keeps the newest 500 and says when older ones are left out', async () => {
    const many = (n: number) => reply(200, Array.from({ length: n }, (_, i) => ({ id: i + 1, at_ms: (i + 1) * 10, who: 'eda', action: 'AgentStop', node: 'n1', outcome: 'ok' })));
    const cut = await loadAudit('tok', '', many(501));
    if (!cut.ok) throw new Error('not ok');
    expect([cut.rows.length, cut.rows[0]?.id, cut.rows.at(-1)?.id, cut.older]).toEqual([500, 501, 2, true]);
    const whole = await loadAudit('tok', '', many(500));
    if (!whole.ok) throw new Error('not ok');
    expect([whole.rows.length, whole.older]).toEqual([500, false]);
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
    }], older: false });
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
