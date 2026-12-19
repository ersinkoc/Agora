// @vitest-environment jsdom
// t-11462 (ADR-0167 Amendment C): a closed agent its machine keeps for mail (reach `resume`) says so in its pane, with Remove beside the
// words, so a person who closed it can keep it closed; Remove is then not offered a second time below. Any other closed agent keeps
// Remove in its row of buttons, and has no such words.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { ClosedSummary } from './ClosedSummary';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const closed = (over: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id: 'n/agent-1', name: 'claude · amber', accent: '', machine: 'laptop', machineId: 'n', workspace: 'w', project: 'shop', state: 'finished', preview: '', closed: true, ...over }) as AgentTileModel;
const removes = () => [...host.querySelectorAll('button')].filter((b) => b.textContent === t('closed-forget'));

describe("a closed agent's pane", () => {
  it('says the agent waits for mail, with Remove beside the words, once', () => {
    const onForget = vi.fn();
    act(() => root.render(<ClosedSummary agent={closed({ meshReach: { reach: 'resume', reason: '' } })} now={1} onDismiss={() => undefined} onForget={onForget} />));
    const box = host.querySelector('[data-closed-wakes]') as HTMLElement;
    expect(box.textContent).toContain(t('closed-wakes-on-mail'));
    expect(removes()).toHaveLength(1);
    expect(box.contains(removes()[0] ?? null)).toBe(true);
    act(() => { removes()[0]?.click(); });
    expect(onForget).toHaveBeenCalledTimes(1);
  });

  it('keeps Remove in its row and says nothing of mail for an agent not kept for it', () => {
    act(() => root.render(<ClosedSummary agent={closed()} now={1} onDismiss={() => undefined} onForget={() => undefined} />));
    expect(host.querySelector('[data-closed-wakes]')).toBeNull();
    expect(removes()).toHaveLength(1);
  });
});
