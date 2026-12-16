// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, it, expect, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { BOUND_PREVIEW_FEEDBACK, type PreviewFeedback } from '../net/previewFeedback';
import type { InspectionState } from '../net/previewInspection';
import { PreviewReview } from './PreviewReview';
import { PreviewFeedbackDelivery } from './PreviewFeedbackDelivery';
import { createPreviewReviewSession, type PreviewReviewSession } from './previewReviewSession';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const agent: AgentTileModel = {
  id: 'm/a', name: 'Widget agent', machine: 'Machine', machineId: 'm', kind: 'fake-adapter',
  runId: new Uint8Array(16).fill(1), terminal: false, state: 'working', preview: '', workspace: '', accent: 'blue',
};
const machine = { id: 'm', name: 'Machine', os: '', online: true, agentsRunning: 1, lastSeenMs: 1, capabilities: [BOUND_PREVIEW_FEEDBACK] };
const source = { nodeId: 'preview-source', forwardId: 'forward-1' };
let host: HTMLDivElement;
let root: ReturnType<typeof createRoot>;
let session: PreviewReviewSession;

beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  session = createPreviewReviewSession();
  session.update({ instruction: 'Review note' });
});
afterEach(() => { act(() => root.unmount()); host.remove(); });

const findButton = (text: string) => [...host.querySelectorAll('button')].find((button) => button.textContent?.trim() === text);
const text = 'Review note\n\tExact reviewed context.';
const feedback = () => ({
  isAvailable: vi.fn(() => true),
  send: vi.fn<PreviewFeedback['send']>(async () => ({ state: 'queued' })),
  status: vi.fn<PreviewFeedback['status']>(async () => ({ state: 'delivered' })),
});

const paint = async (api: PreviewFeedback | undefined, target = agent, online = machine, reviewedText = text) => {
  await act(async () => root.render(<PreviewFeedbackDelivery agents={[target]} machines={[online]} feedback={api}
    source={source} text={reviewedText} session={session} stillReviewed={() => true} />));
};

const choose = async () => {
  const select = host.querySelector('select')!;
  await act(async () => {
    select.value = select.options[1]!.value;
    select.dispatchEvent(new Event('change', { bubbles: true }));
  });
};

it('offers Copy only for older connections, missing run identity and a Shell-hosted agent', async () => {
  const api = feedback();
  for (const [available, target] of [
    [undefined, agent], [api, { ...agent, runId: undefined }], [api, { ...agent, hostKind: 'shell' }],
  ] as const) {
    await paint(available, target);
    expect(host.querySelector('select')).toBeNull();
    expect(findButton('Send to agent')).toBeUndefined();
  }
  expect(api.send).not.toHaveBeenCalled();
});

it('freezes the destination run until the person explicitly chooses its replacement', async () => {
  const api = feedback();
  await paint(api);
  await choose();
  expect(findButton('Send to agent')?.disabled).toBe(false);
  const replacement = { ...agent, runId: new Uint8Array(16).fill(2) };
  await paint(api, replacement);
  expect(findButton('Send to agent')?.disabled).toBe(true);
  await act(async () => findButton('Send to agent')?.click());
  expect(api.send).not.toHaveBeenCalled();
  await choose();
  await act(async () => findButton('Send to agent')?.click());
  expect(api.send).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ runId: replacement.runId }), source, text, expect.any(Function));
});

it('holds one queued receipt and reads it only on an explicit refresh', async () => {
  const api = feedback();
  await paint(api);
  await choose();
  const send = findButton('Send to agent');
  await act(async () => { send?.click(); send?.click(); });
  expect(api.send).toHaveBeenCalledOnce();
  expect(api.status).not.toHaveBeenCalled();
  await paint(api, { ...agent, closed: true }, machine, 'Edited feedback');
  expect(host.textContent).toContain('This receipt is for the earlier note.');
  const status = findButton('Check delivery');
  await act(async () => { status?.click(); status?.click(); });
  expect(api.status).toHaveBeenCalledExactlyOnceWith(api.send.mock.calls[0]![0]);
  expect(host.querySelector('[role=status]')?.textContent).toBe('Delivered to the agent.');
});

it('does not apply an earlier clipboard completion to an edited review', async () => {
  const iframe = document.createElement('iframe');
  const review: Extract<InspectionState, { phase: 'review' }> = {
    phase: 'review',
    target: { frame: iframe, origin: 'https://test.invalid', device: 'd', node: 'n', forward: 'p', width: 800, height: 600 },
    element: { tag: 'button', role: null, selector: null, text: `Example\u202e${'x'.repeat(100)}`, textTruncated: false,
      path: '/', pathTruncated: false, rect: { x: 0, y: 0, width: 100, height: 24 } },
  };
  let release!: () => void;
  const writeText = vi.fn(() => new Promise<void>((resolve) => { release = resolve; }));
  const descriptor = Object.getOwnPropertyDescriptor(navigator, 'clipboard');
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
  const render = (instruction: string) => act(async () => {
    session.update({ instruction });
    root.render(<PreviewReview review={review} session={session} machineName="Machine" isCurrent={() => true} cancel={() => {}}
      agents={[]} machines={[]} inline={false} hidden={false} />);
  });
  try {
    await render('First note');
    expect(host.querySelector('.preview-review-selected bdi')?.textContent).toBe(`Example\\u{202E}${'x'.repeat(72)}…`);
    const exact = host.querySelector<HTMLTextAreaElement>('textarea[readonly]')?.value;
    await act(async () => findButton('Copy feedback')?.click());
    expect(writeText).toHaveBeenCalledExactlyOnceWith(exact);
    await render('Edited note');
    await act(async () => release());
    expect(host.textContent).not.toContain('Feedback copied.');
  } finally {
    if (descriptor) Object.defineProperty(navigator, 'clipboard', descriptor);
    else Reflect.deleteProperty(navigator, 'clipboard');
  }
});

it('does not resurrect a cleared delivery when status() resolves late', async () => {
  let resolveStale!: (v: { state: 'delivered' }) => void;
  const status = vi.fn(() => new Promise<{ state: 'delivered' }>((r) => { resolveStale = r; }));
  const feedback = { send: vi.fn(), status } as never;
  const iframe = document.createElement('iframe');
  const review: Extract<InspectionState, { phase: 'review' }> = {
    phase: 'review',
    target: { frame: iframe, origin: 'https://test.invalid', device: 'd', node: 'n1', forward: 'f1', width: 800, height: 600 },
    element: { tag: 'button', role: null, selector: null, text: 'Go', textTruncated: false,
      path: '/', pathTruncated: false, rect: { x: 0, y: 0, width: 100, height: 24 } },
  };
  const delivery = {
    draft: Symbol('d1'),
    input: { node: 'n1', agentId: 'a1', runId: new Uint8Array(16), inputId: new Uint8Array(16) },
    label: 'Agent 1 · Node 1',
    outcome: { state: 'queued' as const },
  };
  session.update({ instruction: 'fix', delivery });
  await act(async () => {
    root.render(<PreviewReview review={review} session={session} machineName="Machine" isCurrent={() => true} cancel={() => {}}
      agents={[]} machines={[]} feedback={feedback} inline={false} hidden={false} />);
  });
  await act(async () => findButton('Check delivery')?.click());
  expect(status).toHaveBeenCalledTimes(1);

  await act(async () => {
    session.update({ delivery: undefined, busy: undefined, statusError: undefined });
  });
  await act(async () => { resolveStale({ state: 'delivered' }); });
  expect(session.getSnapshot().delivery).toBeUndefined();
});
