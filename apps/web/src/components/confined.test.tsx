// @vitest-environment jsdom
// t-577 (ADR-0047): an agent's confinement in the window's words, and the quiet note when its machine now confines its kind more.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { applyEvent, confinementOf, confinesMoreOnRestart, fromSnapshot, leavesOpenOf, tiles } from '../net/view';
import { ConfinedChip } from './Confined';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let host: HTMLDivElement;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });
const draw = (agent: Parameters<typeof ConfinedChip>[0]['agent']) => act(() => root.render(<ConfinedChip agent={agent} />));

describe('an agent\'s confinement', () => {
  it('keeps only the words a node may say, and compares them in order', () => {
    expect(confinementOf('worktree')).toBe('worktree');
    expect(confinementOf('worktree-offline')).toBe('worktree-offline');
    expect(confinementOf('sandboxed!')).toBeUndefined();
    expect(confinementOf('')).toBeUndefined();
    expect(confinesMoreOnRestart('off', 'worktree')).toBe(true);
    expect(confinesMoreOnRestart('worktree', 'worktree-offline')).toBe(true);
    expect(confinesMoreOnRestart('worktree-offline', 'worktree')).toBe(false);
    expect(confinesMoreOnRestart(undefined, 'worktree')).toBe(false);
  });

  it('says how the run is confined in the window\'s words', () => {
    draw({ confinement: 'worktree', kind: 'claude-code', state: 'idle' });
    expect(host.textContent).toBe('Confined to its folder');
    draw({ confinement: 'worktree-offline', kind: 'claude-code', state: 'idle' });
    expect(host.textContent).toBe('Confined to its folder, no network');
  });

  it('takes away from the label what its machine leaves open, and never adds (t-10728)', () => {
    const chip = () => host.querySelector('[data-confined]') as HTMLElement;
    const mistakes = 'On this machine this protects against mistakes, not against an agent that tries to get out.';
    const at = (confinement: 'off' | 'worktree' | 'worktree-offline', sockets: string, offline: string) =>
      draw({ confinement, leavesOpen: leavesOpenOf(sockets, offline), kind: 'claude-code', state: 'idle' });
    at('worktree-offline', 'abstract_only', 'no_ip');
    expect(chip().textContent).toBe('Confined to its folder, no internet');
    expect(chip().getAttribute('aria-label')).toBe(`Confined to its folder, no internet. ${mistakes}`);
    at('worktree', 'none', 'no_ip');
    expect(chip().textContent).toBe('Confined to its folder');
    expect(chip().getAttribute('aria-label')).toBe(`Confined to its folder. ${mistakes}`);
    at('worktree-offline', 'full', 'no_ip');
    expect(chip().getAttribute('aria-label')).toBe('Confined to its folder, no internet');
    // All closed, not known, or a word from later: today's label.
    for (const word of ['full', '', 'mostly']) {
      at('worktree-offline', word, word);
      expect(chip().getAttribute('aria-label'), word).toBe('Confined to its folder, no network');
    }
    at('off', 'none', 'no_ip');
    expect(host.innerHTML).toBe('');
  });

  it('takes the words of its machine from the snapshot, and each start of the machine replaces them', () => {
    const view = fromSnapshot({ nodes: [{ nodeId: 'n', hostname: 'box', online: true, confinementSockets: 'abstract_only', confinementOffline: 'no_ip' }],
      agents: ['worktree', 'off'].map((confinement) => ({ agentId: `n/${confinement}`, nodeId: 'n', kind: 'claude-code', running: true, confinement })) } as never);
    const said = () => Object.fromEntries(tiles(view).map((a) => [a.id, a.leavesOpen]));
    expect(said()).toEqual({ 'n/worktree': { localSockets: true, offlineSockets: true }, 'n/off': undefined });
    let pos = 5;
    const starts = (more: object) => applyEvent(view, pos++, { producerId: 'n', body: 'nodeOnline', nodeOnline: { nodeId: 'n', hostname: 'box', ...more } } as never);
    starts({ confinementSockets: 'full', confinementOffline: 'no_ip' });
    expect(said()['n/worktree']).toEqual({ offlineSockets: true });
    starts({});
    expect(said()['n/worktree']).toBeUndefined();
  });

  it('says nothing for an unconfined run its machine would start the same way', () => {
    draw({ confinement: 'off', kind: 'claude-code', state: 'idle' });
    expect(host.innerHTML).toBe('');
    draw({ kind: 'claude-code', state: 'idle' });
    expect(host.innerHTML).toBe('');
  });

  it('notes that a new start applies a stricter level, and restarts nothing', () => {
    draw({ confinement: 'off', confinementOnRestart: 'worktree', kind: 'claude-code', state: 'working' });
    const chip = host.querySelector('[data-confines-more]') as HTMLElement;
    expect(chip.textContent).toBe('Not confined · restart to apply');
    expect(chip.getAttribute('aria-label')).toBe('Not confined. This machine now confines Claude Code agents more. Start it again to apply.');
    expect(host.querySelector('button')).toBeNull();
    // A looser level for a new start is not a note.
    draw({ confinement: 'worktree-offline', confinementOnRestart: 'worktree', kind: 'claude-code', state: 'idle' });
    expect(host.querySelector('[data-confines-more]')).toBeNull();
    expect(host.textContent).toBe('Confined to its folder, no network');
  });
});
