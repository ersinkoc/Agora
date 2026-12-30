// t-11979: an answer to a request refused by a machine that cannot read one of its trust files whole (`device.trust_file_unreadable`
// {node_id, file}) is said with the machine and the file, in the shared error words; the codes the window knows keep their own words.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import { answeredKey, approvalNotice, stillUntrusted, untrustedAnswer, noticeOver, noticeWords } from './approval';
import { CommandError } from './live';

beforeEach(() => setLanguage('en'));
afterEach(() => setLanguage('en'));

const unreadable = () => new CommandError('device.trust_file_unreadable', { node_id: 'laptop', file: 'device-revocations' });
const namesTheFile = (text: string) => {
  expect(text).toContain('laptop');
  expect(text).toContain('device-revocations');
  expect(text).not.toContain('Try again');
};

describe('the notice for an answer nobody confirmed (F518533)', () => {
  const lost = () => new CommandError('node.offline', {}, true);
  it('says that it may have arrived, not that it did not go through, and is over once the request is no longer open', () => {
    const n = approvalNotice(lost(), false, 'n1/p1');
    expect(noticeWords(n)).toBe(t('approval-unanswered'));
    expect(noticeWords(approvalNotice(new CommandError('node.timeout'), false, 'n1/p1'))).toBe(t('approval-unanswered'));
    expect(noticeOver(n, [{ id: 'n1/p1' }, { id: 'n1/p2' }])).toBe(false);
    expect(noticeOver(n, [{ id: 'n1/p2' }])).toBe(true);
  });
  it('keeps an adapter timeout notice only while its own request is open', () => {
    const n = approvalNotice(new CommandError('adapter.no_answer'), false, 'n1/p1');
    expect(noticeWords(n)).toBe(t('approval-no-answer'));
    expect(noticeOver(n, [{ id: 'n1/p1' }])).toBe(false);
    expect(noticeOver(n, [{ id: 'n2/p1' }, { id: 'n1/p2' }])).toBe(true);
    expect(noticeOver(n, [])).toBe(true);
  });
  it('leaves an answer that never left this window, and one the machine refused, as they were', () => {
    const unsent = approvalNotice(new CommandError('node.offline'), false, 'n1/p1');
    // t-13602: this window's own link was closed before the answer left: it says so, and that the answer was not taken.
    expect(noticeWords(unsent)).toBe(`${t('refused-window-offline')} ${t('approval-not-taken')}`);
    expect(noticeOver(unsent, [])).toBe(false);
    expect(noticeOver(approvalNotice(new CommandError('approval.signature_invalid'), false, 'n1/p1'), [])).toBe(false);
    expect(noticeOver(undefined, [])).toBe(false);
  });
});

describe('the notice for an answer that came second (F518660)', () => {
  const gone = () => new CommandError('protocol.invalid_message', { field: 'approval_id' });
  it('says what became of the request, as its machine said', () => {
    const n = approvalNotice(gone(), false, 'n1/p1');
    expect(n.answered).toEqual({ node: 'n1', id: 'p1' });
    expect(noticeWords(n)).toBe(t('approval-not-taken'));
    const by = (how: 'allowed' | 'denied' | 'ended') => answeredKey(n, new Map([['n1', new Map([['p1', how]])], ['n2', new Map([['p1', 'denied' as const]])]]));
    expect(by('allowed')).toBe('approval-answered-allowed');
    expect(by('denied')).toBe('approval-answered-denied');
    expect(by('ended')).toBe('approval-answered');
    // A different window may still be waiting for delivery. Only the refusal of our answer is known.
    expect(answeredKey(n, undefined)).toBe('approval-not-taken');
    expect(answeredKey(n, new Map([['n2', new Map([['p1', 'allowed' as const]])]]))).toBe('approval-not-taken');
  });
  it('does not say who answered: a second tap after this window\'s own answer whose confirmation was lost gets the same refusal', () => {
    const first = approvalNotice(new CommandError('node.offline', {}, true), false, 'n1/p1');
    expect(noticeWords(first)).toBe(t('approval-unanswered'));
    const second = approvalNotice(gone(), false, 'n1/p1');
    const allowed = new Map([['n1', new Map([['p1', 'allowed' as const]])]]);
    for (const lang of ['en', 'tr'] as const) {
      setLanguage(lang);
      expect(t(answeredKey(second, allowed))).not.toMatch(/another window|başka bir pencere/);
    }
    setLanguage('en');
    expect(t(answeredKey(second, allowed))).toBe('That request was already answered: it was allowed. This answer changed nothing.');
  });
  it('leaves another field of an invalid message as it was', () => {
    expect(approvalNotice(new CommandError('protocol.invalid_message', { field: 'signature' }), false, 'n1/p1').answered).toBeUndefined();
  });
});

describe('the explanation of an answer refused for want of trust (F518663)', () => {
  const list = (...ids: string[]) => new Map([['n1', ids]]);
  it('stays when the window hears of the lost trust only after the refusal, and goes when the trust is back', () => {
    const refused = new Map([['n1/p1', untrustedAnswer('n1', 'phone', list('desk', 'phone'))]]);
    expect(stillUntrusted(refused, 'phone', list('desk', 'phone'))).toBe(refused);
    const heard = stillUntrusted(refused, 'phone', list('desk'));
    expect(heard.has('n1/p1')).toBe(true);
    expect(stillUntrusted(heard, 'phone', list('desk'))).toBe(heard);
    expect(stillUntrusted(heard, 'phone', list('desk', 'phone')).size).toBe(0);
  });
  it('goes when a browser that was not trusted is trusted', () => {
    const refused = new Map([['n1/p1', untrustedAnswer('n1', 'phone', list('desk'))]]);
    expect(stillUntrusted(refused, 'phone', undefined)).toBe(refused);
    expect(stillUntrusted(refused, 'phone', list('desk', 'phone')).size).toBe(0);
  });
});

describe('the notice for a refused answer (t-11979)', () => {
  it('an answer to a request names the machine and the file, and a known code keeps its own words', () => {
    namesTheFile(noticeWords(approvalNotice(unreadable(), false)));
    setLanguage('tr');
    const tr = noticeWords(approvalNotice(unreadable(), false));
    expect(tr).toContain('laptop');
    expect(tr).toContain('device-revocations');
    expect(tr).not.toBe(t('approval-failed'));
    setLanguage('en');
    expect(noticeWords(approvalNotice(new CommandError('approval.signature_invalid'), true))).toBe(t('start-approval-remote-clock'));
    expect(noticeWords(approvalNotice(new CommandError('approval.expired'), false))).toBe(t('approval-ran-out'));
    expect(noticeWords(approvalNotice(new Error('gone'), false))).toBe(t('approval-failed'));
    expect(noticeWords({ key: 'approval-scope-unavailable' })).toBe(t('approval-scope-unavailable'));
  });

});
