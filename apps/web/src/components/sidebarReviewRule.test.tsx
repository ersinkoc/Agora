// @vitest-environment jsdom
// t-4475 (R6-1, agent-191's decision on the round 5 close audit): the side panel's request card follows Home's rule (t-4419). Allow only
// beside a request that can be read whole here (`decidableInline`); anything else has Review, which leads where the change is drawn (Needs
// you's page in the shell, else the agent), and Deny, which needs no reading. The answers keep their guard (T44): Deny waits out the dwell.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { ATTENTION_DWELL_MS } from '../net/attention';
import type { ApprovalModel } from '../net/view';
import { OfficeAsk } from '../office/OfficeAsk';
import { Details } from './Inspector';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const agent: AgentTileModel = { id: 'n1/a', name: 'claude · amber', accent: 'var(--agent-amber)', kind: 'claude', machine: 'Laptop', machineId: 'n1',
  workspace: 'login-fix', project: 'login-fix', state: 'needs-you', preview: '' } as AgentTileModel;
const edit = JSON.stringify({ file_path: 'src/auth.rs', old_string: 'let a = 1;', new_string: 'let a = 2;' });
const ask = (over: Partial<ApprovalModel> = {}): ApprovalModel =>
  ({ id: 'n1/1', node: 'n1', localId: '1', agentId: 'n1/a', agentName: 'claude · amber', machineName: 'Laptop', action: 'Edit', detail: edit, expiresAtMs: 0, ...over });

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); vi.useFakeTimers(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); });

const buttons = () => [...host.querySelectorAll<HTMLButtonElement>('section.approval-req button')].map((b) => b.textContent?.trim() ?? '');
const named = (name: string) => [...host.querySelectorAll<HTMLButtonElement>('section.approval-req button')].find((b) => b.textContent?.trim() === name);
const side = (approval: ApprovalModel, o: { onResolve?: (a: ApprovalModel, ok: boolean) => unknown; onOpen?: (id: string) => void; onRequest?: (id: string) => void } = {}) =>
  act(() => root.render(<Details tab="needs" fleet={[agent]} attention={[agent]} approvals={[approval]} changed={[]} boards={[]} messages={[]}
    onOpen={o.onOpen ?? (() => {})} onResolve={(o.onResolve ?? (() => undefined)) as never} {...(o.onRequest ? { onRequest: o.onRequest } : {})} />));

describe("the side panel's request card follows Home's rule (t-4475)", () => {
  it('offers Review and Deny, not Allow, beside an edit it does not draw', () => {
    side(ask());
    expect(buttons()).toContain(t('attention-review'));
    expect(buttons()).toContain(t('approval-deny'));
    expect(buttons()).not.toContain(t('approval-allow'));
  });

  it("Review opens Needs you's page on this request where the window has it, else the agent", () => {
    const onRequest = vi.fn();
    const onOpen = vi.fn();
    side(ask(), { onRequest, onOpen });
    act(() => named(t('attention-review'))?.click());
    expect(onRequest).toHaveBeenCalledWith('n1/1');
    expect(onOpen).not.toHaveBeenCalled();
    side(ask({ id: 'n1/2', localId: '2' }), { onOpen });
    act(() => named(t('attention-review'))?.click());
    expect(onOpen).toHaveBeenCalledWith('n1/a');
  });

  it('keeps Deny under the guard: nothing during the dwell, then one answer', () => {
    const onResolve = vi.fn(() => undefined);
    side(ask(), { onResolve });
    act(() => named(t('approval-deny'))?.click());
    expect(onResolve).not.toHaveBeenCalled();
    act(() => { vi.advanceTimersByTime(ATTENTION_DWELL_MS); });
    act(() => named(t('approval-deny'))?.click());
    expect(onResolve).toHaveBeenCalledTimes(1);
    expect(onResolve).toHaveBeenCalledWith(expect.objectContaining({ id: 'n1/1' }), false, undefined, undefined);
  });

  it('keeps Deny and Allow beside a request read whole here', () => {
    side(ask({ action: 'Run', detail: 'npm test' }));
    expect(buttons()).toEqual(expect.arrayContaining([t('approval-deny'), t('approval-allow')]));
    expect(buttons()).not.toContain(t('attention-review'));
  });

  it('sends a request that offers only an answer the agent remembers to Review too (ADR-0101)', () => {
    side(ask({ action: 'write_file', detail: 'src/main.rs', always: { label: 'Allow edits this session', optionId: 'edits', only: true } }));
    expect(buttons()).toContain(t('attention-review'));
    expect(buttons().some((b) => b.startsWith('Allow'))).toBe(false);
  });

  it('draws the request read-only, with no answers, in a viewer\'s window (ADR-0106)', () => {
    act(() => root.render(<Details tab="needs" fleet={[agent]} attention={[agent]} approvals={[ask()]} changed={[]} boards={[]} messages={[]} onOpen={() => {}} />));
    expect(buttons()).not.toContain(t('approval-deny'));
    expect(buttons()).not.toContain(t('approval-allow'));
  });

  it("the Office's card, the same card, opens the agent from Review", () => {
    const onOpen = vi.fn();
    act(() => root.render(<OfficeAsk approval={ask()} onResolve={() => undefined} onOpen={onOpen} />));
    expect(buttons()).not.toContain(t('approval-allow'));
    act(() => named(t('attention-review'))?.click());
    expect(onOpen).toHaveBeenCalled();
  });
});
