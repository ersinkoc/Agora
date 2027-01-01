import { afterEach, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { errorText } from './errorText';

afterEach(() => setLanguage('en'));

// The hub and the machines send `expires_at` in milliseconds since the epoch, and the window keeps a refusal's numbers as text.
it.each(['en', 'tr'])('says until when a file is locked as a time of day, never as milliseconds (%s)', (lang) => {
  setLanguage(lang);
  const at = new Date(2027, 0, 1, 14, 5).getTime();
  const clock = new Date(at).toLocaleTimeString(lang, { hour: '2-digit', minute: '2-digit' });
  for (const expires_at of [String(at), at]) {
    const text = errorText('lease.held', { path: 'src/a.ts', holder_agent_id: 'agent-7', expires_at });
    expect(text).toContain(clock);
    expect(text).toContain('agent-7');
    expect(text).not.toContain(String(at).slice(0, 7));
  }
});
