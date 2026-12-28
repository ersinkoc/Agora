// t-15766: the focused agent's figures under what waits. Only what is reported, no zero in its place, and no money.
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { AgentFigures } from './AgentFigures';
import { Inspector } from './Inspector';

const NOW = 1_000_000;
const base: AgentTileModel = { id: 'm/a1', name: 'claude · teal', accent: 'var(--agent-teal)', machine: 'laptop', machineId: 'm', workspace: 'proj', project: 'proj', state: 'working', preview: '' };
const session = (contextTokens: number, contextWindow: number) => ({ modes: [], models: [], currentMode: '', currentModel: '', contextTokens, contextWindow, costMicros: 4_120_000, currency: 'USD' });
const resources = { atMs: NOW - 5_000, cpuPermille: 180, memoryBytes: 1_400_000_000, memoryPeakBytes: 0, processes: 1, leftRunning: 0, children: [] } as unknown as AgentTileModel['resources'];
const draw = (a: AgentTileModel) => renderToStaticMarkup(<AgentFigures agent={a} now={NOW} />);

describe('the focused agent\'s figures', () => {
  beforeEach(() => setLanguage('en'));

  it('says the context, the tokens, the processor and the memory, and never a price', () => {
    const html = draw({ ...base, session: session(124_000, 200_000), tokens: 1_800_000, resources });
    expect(html).toContain('62%');
    expect(html).toContain('Tokens used');
    expect(html).toContain('18%');
    expect(html).toMatch(/Memory<\/dt><dd>[^<]*GB/);
    expect(html).not.toMatch(/\$|USD|4\.12/);
  });

  it('leaves out what is not reported, or was read too long ago', () => {
    expect(draw(base)).toBe('');
    const old = draw({ ...base, tokens: 10, resources: { ...resources!, atMs: NOW - 600_000 } });
    expect(old).toContain('Tokens used');
    expect(old).not.toMatch(/Memory|Processor|<svg/);
  });

  it('says under 1% for a context just begun, and marks one nearly full', () => {
    expect(draw({ ...base, session: session(300, 200_000) })).toContain('&lt;1%');
    expect(draw({ ...base, session: session(190_000, 200_000) })).toContain('data-high');
    expect(draw({ ...base, session: session(100_000, 200_000) })).not.toContain('data-high');
  });

  it('says a Turkish count with its word, since "84 B" reads as bytes', () => {
    setLanguage('tr');
    const html = draw({ ...base, session: session(84_000, 200_000), tokens: 1_800_000 });
    expect(html).toMatch(/84\sbin \/ 200\sbin/);
    expect(html).toMatch(/1,8\smilyon/);
    expect(html).not.toMatch(/\d\s?B[^a-zğı]/);
  });

  it('stands after what waits, in that tab only', () => {
    const panel = (tab: 'needs' | 'changes') => renderToStaticMarkup(<Inspector figuresOf={{ ...base, tokens: 10 }} fleet={[]} attention={[{ ...base, id: 'm/a2', name: 'waits here' }]} approvals={[]} changed={[]} boards={[]} messages={[]}
      onOpen={() => {}} open onOpenChange={() => {}} tab={tab} onTab={() => {}} />);
    const html = panel('needs');
    expect(html.indexOf('data-agent-figures')).toBeGreaterThan(html.indexOf('waits here'));
    expect(html.indexOf('waits here')).toBeGreaterThan(-1);
    expect(panel('changes')).not.toContain('data-agent-figures');
  });
});
