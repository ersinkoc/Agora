// @vitest-environment jsdom
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { AgentFacts } from './AgentHeader';
import { AgentQuotaDetails } from './Quota';
import { Focus } from '../screens';

const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: 'n/a', name: 'claude · amber', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle', preview: '', tokens: 215, ...over });
const view = (a: AgentTileModel) => renderToStaticMarkup(<><Focus agent={a} onBack={() => {}} /><AgentFacts agent={a} /><AgentQuotaDetails agent={a} /></>);
const header = (html: string) => html.slice(0, html.indexOf('</header>'));

beforeEach(() => setLanguage('en'));

describe('a chat agent in the full-size view', () => {
  it('shows its state once in the header and its tokens once in usage', () => {
    const html = view(agent({ terminal: false, session: { modes: [], models: [], currentMode: '', currentModel: '', contextTokens: 0, contextWindow: 0 } }));
    expect(html.match(/215 tokens used/g)).toHaveLength(1);
    expect(html.match(/class="state state--idle"/g)).toHaveLength(1);
    expect(header(html)).toContain('class="state state--');
    expect(header(html)).not.toContain('tokens used');
  });
  it('keeps the header state of a closed chat agent, whose session bar shows none', () => {
    const html = view(agent({ terminal: false, closed: true }));
    expect(header(html)).toContain('class="state state--idle"');
    expect(html).not.toContain('data-state-pill=');
    expect(html.match(/215 tokens used/g)).toHaveLength(1);
  });
  it('leaves a terminal agent as it was: state in the header and tokens in usage', () => {
    const html = view(agent({ state: 'working' }));
    expect(header(html)).toContain('class="state state--working"');
    expect(header(html)).toContain('data-head-usage=');
    expect(html.match(/215 tokens used/g)).toHaveLength(1);
  });

  // RM-13 / RM-65: an agent whose program failed says so in its own header, as Home and its tab do, never "Finished".
  it('says a failed agent ended with an error, with its exit code, and a clean end Finished', () => {
    for (const terminal of [false, undefined]) {
      const failed = header(view(agent({ terminal, closed: true, state: 'finished', exitCode: 3 })));
      expect(failed).toContain('class="state state--failed"');
      expect(failed).toContain('Ended with an error (exit code 3)');
      expect(failed).not.toContain('Finished');
      const crashed = header(view(agent({ terminal, closed: true, state: 'finished', exitCode: -11 })));
      expect(crashed).toContain('class="state state--failed"');
      expect(crashed).toContain('Ended with an error<');
      const clean = header(view(agent({ terminal, closed: true, state: 'finished', exitCode: 0 })));
      expect(clean).toContain('class="state state--finished"');
      expect(clean).not.toContain('Ended with an error');
    }
  });

  it('makes full-size agent and location labels visible', () => {
    const html = view(agent({ name: 'clau\u3164de\u202e', machine: 'lap\u034ftop', project: 'lo\u2066gin', branch: 'fi\ue000x' }));
    expect(html).toContain('clau\\u{3164}de\\u{202e}');
    expect(html).toContain('lap\\u{34f}top');
    expect(html).toContain('lo\\u{2066}gin');
    expect(html).toContain('fi\\u{e000}x');
  });

  it('verifies full-size labels across format, control, and supplementary private-use characters', () => {
    for (const [char, escaped] of [['\u200d', '\\u{200d}'], ['\u0085', '\\u{85}'], ['\u{f0000}', '\\u{f0000}']] as const) {
      const html = view(agent({ name: `co${char}dex`, machine: `ma${char}chine`, project: `pro${char}ject`, branch: `br${char}anch` }));
      for (const [start, end] of [['co', 'dex'], ['ma', 'chine'], ['pro', 'ject'], ['br', 'anch']] as const) expect(html).toContain(`${start}${escaped}${end}`);
    }
  });
});
