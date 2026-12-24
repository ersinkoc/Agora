import { setLanguage, t } from '../i18n';
import { expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { removalResult } from './deviceRemoval';

it('keeps absent, zero and positive counts distinct on the wire', () => {
  const { CommandOk, DeviceInfo } = agora.v1;
  const counts = [undefined, 0, 3];
  for (const count of counts) {
    const device = DeviceInfo.decode(DeviceInfo.encode({ signIns: count }).finish());
    expect(device.signIns ?? undefined).toBe(count);
    const ok = CommandOk.decode(CommandOk.encode(count === undefined ? { empty: {} } : {
      deviceRevoke: count ? { endedSignIns: count } : {},
    }).finish());
    expect(removalResult(ok)).toEqual(count === undefined ? true : { endedSignIns: count });
  }
});

it('points to older sign-ins before and after a zero in both languages', () => {
  try {
    for (const language of ['en', 'tr'] as const) {
      setLanguage(language);
      const path = t('shell-settings-sign-in');
      const question = t('device-remove-none');
      const answer = t('device-remove-ended', { count: 0 });
      expect(question).toContain(path);
      expect(question).toContain(language === 'en' ? 'may still be signed in' : 'oturumu hâlâ açık olabilir');
      expect(answer).toContain(path);
      expect(t('device-remove-ended', { count: 1 })).not.toContain(path);
    }
  } finally { setLanguage('en'); }
});
