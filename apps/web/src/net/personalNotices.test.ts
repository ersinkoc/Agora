// ADR-0130 Amendment B in the window: the hub's hint for this person's own notices is taken at the position the window is at, from the
// hub only; pages are read in full and shown as Team chat rows that say the task was the person's.
import { describe, expect, it } from 'vitest';
import { applyEvent, emptyView } from './view';
import { personalRows, readPersonalNotices } from './notices';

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
    const got = await readPersonalNotices(command as never);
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
    const got = await readPersonalNotices(command as never);
    expect(got.map((n) => n.byLeader)).toEqual([true, undefined]);
    const rows = personalRows(got, []);
    expect(rows.map((r) => [r.id, r.byLeader])).toEqual([['personal-l', true], ['personal-o', undefined]]);
  });
});
