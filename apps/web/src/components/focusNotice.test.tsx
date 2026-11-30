// @vitest-environment jsdom
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { Focus } from '../screens';

// An answer given in an agent's full-size view that the machine refuses (here: it does not trust this browser yet) says why there, as
// Home and the phone do. Before, the full view was given no notice, so the request just stayed (Windows real-machine run, 2026-11-30).
const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: 'n/a', name: 'rm-acp · slate', accent: '#fff', machine: 'm', workspace: '/w', state: 'needs-you', preview: '', ...over });
const view = (a: AgentTileModel, notice?: string) => renderToStaticMarkup(<Focus agent={a} notice={notice} onBack={() => {}} />);

beforeEach(() => setLanguage('en'));

describe('the full-size view of an agent', () => {
  it('says why an answer did not go through, as an alert', () => {
    const notice = t('approval-not-trusted');
    for (const a of [agent(), agent({ terminal: false })]) {
      const html = view(a, notice);
      expect(html).toContain('role="alert"');
      expect(html).toContain('This device is not trusted by that machine yet.');
    }
  });
  it('shows no alert when there is nothing to say', () => {
    expect(view(agent())).not.toContain('role="alert"');
  });
});
