// t-11979: an answer to a request refused by a machine that cannot read one of its trust files whole (`device.trust_file_unreadable`
// {node_id, file}) is said with the machine and the file, in the shared error words; the codes the window knows keep their own words.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import { approvalNotice, noticeWords } from './approval';
import { CommandError } from './live';

beforeEach(() => setLanguage('en'));
afterEach(() => setLanguage('en'));

const unreadable = () => new CommandError('device.trust_file_unreadable', { node_id: 'laptop', file: 'device-revocations' });
const namesTheFile = (text: string) => {
  expect(text).toContain('laptop');
  expect(text).toContain('device-revocations');
  expect(text).not.toContain('Try again');
};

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
