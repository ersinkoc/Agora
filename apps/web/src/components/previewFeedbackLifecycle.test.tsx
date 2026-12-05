// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import type { InspectionState } from '../net/previewInspection';
import type { PreviewActions, PreviewState } from '../layout/panels';
import type { AgentTileModel } from '../model';
import { BOUND_PREVIEW_FEEDBACK, type PreviewFeedback } from '../net/previewFeedback';
import { setLanguage } from '../i18n';
import { PreviewPane } from './PreviewPane';
import { createPreviewReviewSession } from './previewReviewSession';

vi.mock('../net/previewInspection', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../net/previewInspection')>();
  return {
    ...actual,
    PreviewInspection: class {
      constructor(_: unknown, private readonly update: (state: InspectionState) => void) {}
      start() {
        this.update({
          phase: 'review',
          target: { frame: document.querySelector('iframe')!, origin: 'https://test.invalid', device: 'd', node: 'n', forward: 'p', width: 800, height: 600 },
          element: { tag: 'button', role: null, selector: null, text: 'Example', textTruncated: false,
            path: '/', pathTruncated: false, rect: { x: 0, y: 0, width: 100, height: 24 } },
        });
      }
      reviewIsCurrent() { return true; }
      invalidate() { this.update({ phase: 'ended', reason: 'navigation' }); }
      cancel() { this.update({ phase: 'idle' }); }
      check() {}
      stop() {}
    },
  };
});

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

it.each(['switch apps', 'remount the pane'])('preserves the pending receipt when the user has to %s', async (transition) => {
  setLanguage('en');
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  const state: PreviewState = {
    device: 'd', hostname: 'test.invalid', suggestions: [],
    forwards: [{ node: 'n', id: 'p', creator: 'd', port: 5173, openedMs: 1, endsMs: 0 }],
  };
  const nodes = [{ id: 'n', name: 'Machine', os: '', online: true, agentsRunning: 1, lastSeenMs: 1, capabilities: [BOUND_PREVIEW_FEEDBACK] }];
  const fleet: AgentTileModel[] = [{ id: 'n/a', name: 'Fixture agent', machine: 'Machine', machineId: 'n', kind: 'fixture-adapter',
    runId: new Uint8Array(16), state: 'idle', preview: '', workspace: '', accent: '' }];
  let queued!: () => void;
  const send = vi.fn<PreviewFeedback['send']>(() => new Promise((resolve) => { queued = () => resolve({ state: 'queued' }); }));
  const status = vi.fn<PreviewFeedback['status']>(async () => ({ state: 'delivered' }));
  const actions: PreviewActions = {
    open: vi.fn(), close: vi.fn(), enter: vi.fn<PreviewActions['enter']>(async () => ({ ok: true, port: 7444, ticket: 'fixture' })),
    feedback: { send, status, isAvailable: () => true },
    reviewSession: createPreviewReviewSession(),
  };
  const render = () => root.render(<PreviewPane state={state} actions={actions} machines={nodes} fleet={fleet} />);
  const button = (label: string) => [...host.querySelectorAll('button')].find((item) => item.textContent?.trim() === label);
  const click = async (label: string) => {
    const control = button(label);
    expect(control, label).toBeDefined();
    await act(async () => control?.click());
  };
  try {
    await act(async () => render());
    await click('View');
    await click('Select an element');
    const note = host.querySelector('textarea:not([readonly])')!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(note, 'Change this widget.');
      note.dispatchEvent(new Event('input', { bubbles: true }));
      const select = host.querySelector('.preview-delivery select') as HTMLSelectElement;
      select.value = select.options[1]!.value;
      select.dispatchEvent(new Event('change', { bubbles: true }));
    });
    await click('Send to agent');
    expect(send).toHaveBeenCalledOnce();
    if (transition === 'remount the pane') {
      await act(async () => root.render(null));
      await act(async () => render());
    } else {
      await click('Switch app');
    }
    expect(host.querySelector<HTMLTextAreaElement>('textarea:not([readonly])')?.value).toBe('Change this widget.');
    expect(host.querySelector('textarea[readonly]')).toBeNull();
    expect(host.querySelector('.preview-delivery select')).toBeNull();
    await act(async () => queued());
    expect(host.textContent).toContain('The feedback is queued.');
    await click('View');
    await click('Select an element');
    expect(host.textContent).toContain('This receipt is for the earlier note.');
    expect(button('Send to agent')).toBeUndefined();
    await click('Check delivery');
    expect(status).toHaveBeenCalledExactlyOnceWith(send.mock.calls[0]![0]);
    expect(host.textContent).toContain('Delivered to the agent.');
    if (transition === 'remount the pane') {
      await act(async () => root.render(null));
      await act(async () => render());
      expect(host.textContent).toContain('Delivered to the agent.');
      expect(host.querySelector('textarea[readonly]')).toBeNull();
    }
    expect(send).toHaveBeenCalledOnce();
  } finally {
    await act(async () => root.unmount());
    host.remove();
  }
});
