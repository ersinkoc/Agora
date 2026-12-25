// Apart from KeyboardSettings.tsx: a theme pack names these problems too, and would bring the whole Keyboard page into the first window.
import { t } from '../i18n';
import type { KeyIssue } from './file';

/** A problem of a keybindings file in words. */
export function issueText(i: KeyIssue): string {
  switch (i.code) {
    case 'field': return t('keys-error-field', { name: i.at });
    case 'command': case 'request': case 'fixed-command': case 'twice': case 'too-many-keys': return t(`keys-error-${i.code}`, { command: i.command });
    case 'key': return t('keys-error-key', { command: i.command, key: i.key });
    case 'fixed-key': return t('keys-error-fixed-key', { command: i.command, key: i.key, reason: t(`keys-fixed-${i.reason}`) });
    case 'plugin-key': return t('keys-error-plugin-key', { command: i.command, key: i.key });
    case 'more': return t('keys-error-more', { count: i.count });
    default: return t(`keys-error-${i.code}`);
  }
}
