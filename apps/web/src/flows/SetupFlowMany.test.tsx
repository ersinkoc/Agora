// @vitest-environment jsdom
// ADR-0169 Amendment D (t-11088 c3): Set up beside the flows in force, or in the place of one, where the board takes several; the overlap
// and the limit of eight said before signing; and, where it does not, today's statement naming every flow it ends.
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { SetupFlowDialog } from './SetupFlow';
import { DEMO_FLOW_SHA, DEMO_TEAM, fixedFlowSource } from './flowDemo';
import { LEAD_DEV_REVIEW_TOML } from './flowTemplate';
import type { FlowEnableRequest, FlowSource, ProjectFlow } from './flowSource';

const AT = new Date(2026, 11, 11, 14, 0).getTime();
const team = { ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) };
let host: HTMLDivElement;
const q = <E extends Element = HTMLElement>(s: string) => document.querySelector<E>(s);
const setText = (el: HTMLTextAreaElement, value: string) => {
  const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!;
  act(() => { set.call(el, value); el.dispatchEvent(new Event('input', { bubbles: true })); });
};
const withLabel = (label: string) => {
  act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
  setText(q<HTMLTextAreaElement>('[data-flow-text]')!, LEAD_DEV_REVIEW_TOML.replace('label = "flow"', `label = "${label}"`));
  act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
};
const sign = async () => {
  await act(async () => { q<HTMLButtonElement>('[data-flow-start]')!.click(); await new Promise((r) => setTimeout(r, 15)); });
  await act(async () => { q<HTMLButtonElement>('[data-flow-sign-go]')!.click(); await new Promise((r) => setTimeout(r, 0)); });
};
const setup = (o: { flows?: (base: ProjectFlow) => ProjectFlow[]; many?: boolean; current?: 'demo' } = {}) => {
  const base = fixedFlowSource('p', AT);
  const demo = base.flow('p')!;
  const enable = vi.fn(async (_k: string, _r: FlowEnableRequest) => {});
  const flows = o.flows ? o.flows(demo) : [demo];
  const source: FlowSource = { ...base, team: () => team, enable, flows: () => flows, manyOffered: () => o.many ?? true };
  host = document.createElement('div'); document.body.append(host);
  act(() => createRoot(host).render(<SetupFlowDialog source={source} flowKey="p" current={o.current ? demo : undefined} onClose={() => {}} />));
  return { enable, demo };
};
afterEach(() => { host?.remove(); document.body.innerHTML = ''; });

describe('Set up beside the flows in force (ADR-0169 Amendment D, t-11088 c3)', () => {
  it('adds beside by default, says the overlap before signing, and replaces the flow chosen instead', async () => {
    const { enable } = setup();
    const place = q('[data-flow-place]')!;
    expect(place.textContent).toContain('Add it beside the flow in force');
    expect(place.textContent).toContain('Replace lead-dev-review');
    expect(q<HTMLInputElement>('[data-flow-place] input[value="add"]')!.checked).toBe(true);
    // The template takes the cards labelled "flow" from To do, as the flow in force does.
    expect(q('[data-flow-setup-reason]')?.textContent).toBe('This flow could take the same tasks as lead-dev-review, which already runs (step: Take the next task labelled “flow” from To do). Give the two flows different labels.');
    expect(q<HTMLButtonElement>('[data-flow-start]')!.disabled).toBe(true);
    act(() => q<HTMLInputElement>(`[data-flow-place] input[value="${DEMO_FLOW_SHA}"]`)!.click());
    expect(q('[data-flow-setup-reason]')).toBeNull();
    expect(q('[data-flow-replace]')?.textContent).toContain('This replaces lead-dev-review');
    await sign();
    expect(enable).toHaveBeenCalledTimes(1);
    expect(enable.mock.calls[0]![1].replaces).toBe(DEMO_FLOW_SHA);
  });

  it('adds a flow of its own label beside the others, and the confirmation says it runs beside them', async () => {
    const { enable } = setup();
    withLabel('bug');
    expect(q('[data-flow-setup-reason]')).toBeNull();
    await act(async () => { q<HTMLButtonElement>('[data-flow-start]')!.click(); await new Promise((r) => setTimeout(r, 15)); });
    expect(q('[data-flow-sign-beside]')?.textContent).toBe('Runs beside lead-dev-review.');
    expect(q('[data-flow-sign-stop]')?.textContent).toContain('from the Flow page');
    expect(q('[data-flow-sign-stop]')?.textContent).not.toContain('flow bar');
    await act(async () => { q<HTMLButtonElement>('[data-flow-sign-go]')!.click(); await new Promise((r) => setTimeout(r, 0)); });
    expect(enable.mock.calls[0]![1].replaces).toBe('');
  });

  it('changing a flow in force starts on replacing it', () => {
    setup({ current: 'demo' });
    expect(q<HTMLInputElement>(`[data-flow-place] input[value="${DEMO_FLOW_SHA}"]`)!.checked).toBe(true);
  });

  it('refuses a ninth flow beside eight, and leaves replacing one open', () => {
    setup({ flows: (demo) => Array.from({ length: 8 }, (_, i) => ({ ...demo, name: `flow-${i}`, sha: String(i).repeat(64), flow: undefined })) });
    withLabel('bug');
    expect(q('[data-flow-setup-reason]')?.textContent).toBe('This project already runs 8 flows. Stop one, or replace one with this flow.');
    act(() => q<HTMLInputElement>(`[data-flow-place] input[value="${'3'.repeat(64)}"]`)!.click());
    expect(q('[data-flow-setup-reason]')).toBeNull();
  });

  it('where the board takes one flow, says the statement ends every flow in force, and signs as before', async () => {
    const { enable } = setup({ many: false, flows: (demo) => [{ ...demo, name: 'bugs', sha: 'cd'.repeat(32) }, demo] });
    expect(q('[data-flow-place]')).toBeNull();
    expect(q('[data-flow-replace="all"]')?.textContent).toBe('This replaces every flow in force: bugs, lead-dev-review. Tasks they already gave stay with their agents.');
    await act(async () => { q<HTMLButtonElement>('[data-flow-start]')!.click(); await new Promise((r) => setTimeout(r, 15)); });
    expect(q('[data-flow-sign-replaces="all"]')?.textContent).toContain('Replaces every flow in force: bugs, lead-dev-review.');
    await act(async () => { q<HTMLButtonElement>('[data-flow-sign-go]')!.click(); await new Promise((r) => setTimeout(r, 0)); });
    expect(enable.mock.calls[0]![1].replaces).toBeUndefined();
  });
});
