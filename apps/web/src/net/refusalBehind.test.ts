// t-18379: a card a hub opened from an older copy holds is refused with reason `behind`; the window says so in its own words, in every
// locale, and an ordinary `task.not_open` keeps its own.
import { afterEach, describe, expect, it } from 'vitest';
import { languageReady, setLanguage, t } from '../i18n';
import { refusalCode, refusalKey } from './refusal';

afterEach(() => setLanguage('en'));

describe('a card the board does not know the last state of', () => {
  it('is said in its own words, not as taken', () => {
    expect(refusalKey(refusalCode('task.not_open', { reason: 'behind' }))).toBe('refusal-task-behind');
    expect(refusalKey(refusalCode('task.not_owner', { reason: 'behind', task_id: 't-2' }))).toBe('refusal-task-behind');
    expect(refusalKey(refusalCode('task.not_open', { task_id: 't-2' }))).toBe('refusal-task-taken');
    expect(refusalKey(refusalCode('task.not_owner', { task_id: 't-2' }))).toBeUndefined();
  });

  it('names the window\'s own buttons in English and Turkish', async () => {
    for (const lang of ['en', 'tr']) {
      setLanguage(lang);
      await languageReady();
      // The buttons of a held task, and those of a report in Review.
      for (const button of ['board-task-take-back', 'board-task-mark-done', 'board-task-archive', 'board-review-accept', 'board-review-return']) {
        expect(t('refusal-task-behind'), `${lang} ${button}`).toContain(t(button));
      }
    }
  });
});
