// t-11979: an answer to a request refused by a machine that cannot read one of its trust files whole (`device.trust_file_unreadable`
// {node_id, file}) is said with the machine and the file, in the shared error words; the codes the window knows keep their own words.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import { approvalNotice, noticeOver, noticeWords } from './approval';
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
  it('leaves an answer that never left this window, and one the machine refused, as they were', () => {
    const unsent = approvalNotice(new CommandError('node.offline'), false, 'n1/p1');
    // t-13602: this window's own link was closed before the answer left: it says so, and that the answer was not taken.
    expect(noticeWords(unsent)).toBe(`${t('refused-window-offline')} ${t('approval-not-taken')}`);
    expect(noticeOver(unsent, [])).toBe(false);
    expect(noticeOver(approvalNotice(new CommandError('approval.signature_invalid'), false, 'n1/p1'), [])).toBe(false);
    expect(noticeOver(undefined, [])).toBe(false);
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
