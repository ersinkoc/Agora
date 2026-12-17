import { describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { chatLine, mergeLines, noticeText, type ChatLine } from './chat';
import { setLanguage, t } from '../i18n';

const line = (id: number): ChatLine => ({ id, atMs: 0, role: 'agent', kind: 'text', text: `m${id}`, path: '' });

describe('chat lines', () => {
  it('reads an entry', () => {
    const l = chatLine(agora.v1.ChatEntry.create({ entryId: 3, atMs: 9, role: agora.v1.ChatRole.CHAT_ROLE_USER, kind: agora.v1.ChatKind.CHAT_KIND_DIFF, text: '@@', path: 'a.rs' }));
    expect(l).toEqual({ id: 3, atMs: 9, role: 'user', kind: 'diff', text: '@@', path: 'a.rs' });
  });
  it('merges without repeating a line that is already held', () => {
    expect(mergeLines([line(1), line(2)], [line(2), line(3)]).map((l) => l.id)).toEqual([1, 2, 3]);
    expect(mergeLines([], [line(1)]).map((l) => l.id)).toEqual([1]);
  });
  it('reads a notice and says it in words, or uses a plain fallback for an unknown or incomplete notice', () => {
    setLanguage('en');
    const l = chatLine(agora.v1.ChatEntry.create({ entryId: 4, kind: agora.v1.ChatKind.CHAT_KIND_NOTICE, code: 'adapter.turn_stopped', params: { stop_reason: 'refusal' } }));
    expect([l.kind, l.code, l.params]).toEqual(['notice', 'adapter.turn_stopped', { stop_reason: 'refusal' }]);
    expect(noticeText(l, t)).toContain('refusal');
    const exited = chatLine(agora.v1.ChatEntry.create({ kind: agora.v1.ChatKind.CHAT_KIND_NOTICE, code: 'adapter.agent_exited', params: { stage: 'turn', stderr_tail: '<b>x</b>' } }));
    expect(noticeText(exited, t)).toContain('exit code ?');
    expect(noticeText(exited, t)).toContain('<b>x</b>'); // shown as text by React, never as HTML
    const empty = chatLine(agora.v1.ChatEntry.create({ kind: agora.v1.ChatKind.CHAT_KIND_NOTICE, code: 'adapter.turn_empty', params: { stderr_tail: 'invalid x-api-key (auth)' } }));
    expect(noticeText(empty, t)).toContain('invalid x-api-key (auth)');
    expect(noticeText(chatLine(agora.v1.ChatEntry.create({ kind: agora.v1.ChatKind.CHAT_KIND_NOTICE, code: 'adapter.turn_empty' })), t)).not.toContain('{');
    // ADR-0168: a terminal agent's conversation file the machine cannot read says why, per reason, and that the terminal still shows all.
    const unavailable = (reason: string) => noticeText(chatLine(agora.v1.ChatEntry.create({ kind: agora.v1.ChatKind.CHAT_KIND_NOTICE, code: 'agent.transcript_unavailable', params: { reason } })), t);
    const said = ['gone', 'too_long', 'link', 'unreadable'].map(unavailable);
    expect(new Set(said).size).toBe(4);
    for (const s of said) expect(s).toContain('terminal still shows everything');
    expect(unavailable('a_reason_from_a_newer_machine')).toBe(unavailable('unreadable'));
    const unknown = chatLine(agora.v1.ChatEntry.create({ kind: agora.v1.ChatKind.CHAT_KIND_NOTICE, code: 'future.thing' }));
    expect(noticeText(unknown, t)).toBe(t('notice-other'));
    expect(noticeText(unknown, t)).not.toContain('future.thing');
    expect(noticeText({ ...unknown, code: 'adapter.no_answer' }, t)).toBe(t('notice-other'));
  });
});

describe('the Inbox notice (ADR-0167)', () => {
  it('says Agora told the agent, never that the person wrote it, in English and Turkish', () => {
    const mark: ChatLine = { id: 1, atMs: 0, role: 'agent', kind: 'notice', text: '', path: '', code: 'mesh.inbox_notice' };
    setLanguage('en');
    expect(noticeText(mark, t)).toBe('Agora told the agent that messages from other agents are waiting for it.');
    setLanguage('tr');
    expect(noticeText(mark, t)).toContain('Agora');
    expect(noticeText(mark, t)).not.toContain('mesh.inbox_notice');
    setLanguage('en');
  });
});

describe('resume markers (ADR-0089 decision 5)', () => {
  it('a resume and a fresh start say where the conversation goes on, in English and Turkish', () => {
    setLanguage('en');
    const mark = (code: string): ChatLine => ({ id: 1, atMs: 0, role: 'agent', kind: 'notice', text: '', path: '', code });
    expect(noticeText(mark('agent.resumed'), t)).toContain('goes on here');
    expect(noticeText(mark('agent.started_again'), t)).toContain('kept on the machine');
    setLanguage('tr');
    expect(noticeText(mark('agent.resumed'), t)).toContain('devam');
    setLanguage('en');
  });
});
