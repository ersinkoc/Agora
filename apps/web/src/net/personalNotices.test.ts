// ADR-0130 Amendment B in the window: the hub's hint for this person's own notices is taken at the position the window is at, from the
// hub only; pages are read in full and shown as Team chat rows that say the task was the person's.
import { describe, expect, it } from 'vitest';
import { applyEvent, emptyView } from './view';
import { flowRows, personalRows, readPersonalNotices } from './notices';

describe('personal notices', () => {
  it('takes the hint at the window\'s own position, from the hub only', () => {
    const v = emptyView();
    v.pos = 7;
    applyEvent(v, 7, { producerId: 'n1', body: 'personalNoticesChanged', personalNoticesChanged: {} } as never);
    expect(v.personalHint ?? 0).toBe(0);
    applyEvent(v, 7, { producerId: 'hub', body: 'personalNoticesChanged', personalNoticesChanged: {} } as never);
    applyEvent(v, 7, { producerId: 'hub', body: 'personalNoticesChanged', personalNoticesChanged: {} } as never);
    expect(v.personalHint).toBe(2);
    expect(v.pos).toBe(7);
  });

  it('reads every page and shows the newest as rows of a task the person gave', async () => {
    const pages: unknown[] = [];
    const command = async (_node: string, body: { personalNoticesPage?: { afterNoticeId?: string } }) => {
      pages.push(body.personalNoticesPage);
      const after = body.personalNoticesPage?.afterNoticeId ?? '';
      return after === ''
        ? { personalNoticesPage: { notices: [{ noticeId: 'a', projectId: 'p', taskId: 't1', reportRevision: 1, acceptedMs: 10, createdMs: 10 }], more: true } }
        : { personalNoticesPage: { notices: [{ noticeId: 'b', projectId: 'p', taskId: 't2', reportRevision: 1, acceptedMs: 20, createdMs: 20 }], more: false } };
    };
    const got = (await readPersonalNotices(command as never)).notices;
    expect(got.map((n) => n.id)).toEqual(['a', 'b']);
    expect(pages).toHaveLength(2);
    const rows = personalRows(got, [{ projectId: 'p', project: 'demo', tasks: [{ taskId: 't2', title: 'Fix the login' }] } as never]);
    expect(rows[0]).toMatchObject({ id: 'personal-b', personal: true, title: 'Fix the login', project: 'demo', atMs: 20 });
    expect(rows[1]).toMatchObject({ id: 'personal-a', personal: true, project: 'demo' });
    expect(rows[1]?.title).toBeUndefined();
    expect(rows.some((r) => r.byLeader)).toBe(false);
  });

  // t-6239: a notice of a task the person's leader gave says so; one without the field is the person's own.
  it('keeps who gave the task: the person or their leader', async () => {
    const command = async () => ({ personalNoticesPage: { notices: [
      { noticeId: 'l', projectId: 'p', taskId: 't1', reportRevision: 1, acceptedMs: 30, createdMs: 30, byLeader: true },
      { noticeId: 'o', projectId: 'p', taskId: 't2', reportRevision: 1, acceptedMs: 20, createdMs: 20, byLeader: false },
    ], more: false } });
    const got = (await readPersonalNotices(command as never)).notices;
    expect(got.map((n) => n.byLeader)).toEqual([true, undefined]);
    const rows = personalRows(got, []);
    expect(rows.map((r) => [r.id, r.byLeader])).toEqual([['personal-l', true], ['personal-o', undefined]]);
  });

  // ADR-0169 Amendment B (t-6526): a flow's messages come in the same pages; the next page starts after the later of both lists' last rows,
  // and each is a row with the flow's name and its text, newest first.
  it('reads a flow\'s messages with the notices, paging over both', async () => {
    const pages: { afterCreatedMs?: number; afterNoticeId?: string }[] = [];
    const command = async (_node: string, body: { personalNoticesPage?: { afterCreatedMs?: number; afterNoticeId?: string } }) => {
      pages.push(body.personalNoticesPage ?? {});
      return pages.length === 1
        ? { personalNoticesPage: {
          notices: [{ noticeId: 'n1', projectId: 'p', taskId: 't1', reportRevision: 1, acceptedMs: 10, createdMs: 10 }],
          flowMessages: [{ noticeId: 'f1', projectId: 'p', taskId: 't2', flowName: 'triage', text: 'Look at it, please.', createdMs: 30 }],
          more: true,
        } }
        : { personalNoticesPage: {
          notices: [],
          flowMessages: [{ noticeId: 'f2', projectId: 'p', taskId: 't1', flowName: 'triage', text: 'Second\nline', createdMs: 40 }, { noticeId: '', projectId: 'p' }],
          more: false,
        } };
    };
    const got = await readPersonalNotices(command as never);
    expect(pages[1]).toMatchObject({ afterCreatedMs: 30, afterNoticeId: 'f1' });
    expect(got.notices.map((n) => n.id)).toEqual(['n1']);
    expect(got.flows.map((n) => [n.id, n.flowName, n.text])).toEqual([['f1', 'triage', 'Look at it, please.'], ['f2', 'triage', 'Second\nline']]);
    const rows = flowRows(got.flows, [{ projectId: 'p', project: 'demo', tasks: [{ taskId: 't2', title: 'Fix the login' }] } as never]);
    expect(rows.map((r) => r.id)).toEqual(['flow-f2', 'flow-f1']);
    expect(rows[1]).toMatchObject({ flow: { name: 'triage', text: 'Look at it, please.' }, title: 'Fix the login', project: 'demo', atMs: 30 });
    expect(rows[0]?.title).toBeUndefined();
    expect(rows.some((r) => r.personal)).toBe(false);
  });
});
