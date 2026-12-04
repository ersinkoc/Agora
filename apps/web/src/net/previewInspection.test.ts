// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PreviewInspection, escapePreviewHint, type InspectionState, type InspectionTarget } from './previewInspection';

class Port {
  onmessage: ((event: Pick<MessageEvent, 'data' | 'ports'>) => void) | null = null;
  onmessageerror: (() => void) | null = null;
  postMessage = vi.fn();
  close = vi.fn();
}

let port: Port;
class Channel {
  port1 = port = new Port();
  port2 = new Port();
}

const element = {
  tag: 'button', role: null, selector: null, text: 'Example', textTruncated: false, path: '/',
  pathTruncated: false, rect: { x: 0, y: 0, width: 100, height: 24 },
};
const documentNonce = 'a'.repeat(32);
let target: InspectionTarget;
let frameWindow: Window;
const post = vi.fn();
let inspection: PreviewInspection;
let state: InspectionState;

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('MessageChannel', Channel);
  const frame = document.createElement('iframe');
  document.body.append(frame);
  target = { frame, origin: 'https://preview.example:8444', node: 'n', forward: 'p', device: 'd', width: 800, height: 600 };
  frameWindow = frame.contentWindow!;
  post.mockReset();
  vi.spyOn(frameWindow, 'postMessage').mockImplementation(post);
  inspection = new PreviewInspection(() => target, (current) => { state = current; });
  inspection.start();
});

afterEach(() => {
  inspection.stop();
  target.frame.remove();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

function windowMessage(data: object, origin = target.origin, source: Window = frameWindow, ports: MessagePort[] = []) {
  window.dispatchEvent(new MessageEvent('message', { source, origin, data, ports }));
}

function reply(type: string) {
  return { ...post.mock.calls[0]?.[0], type, document: documentNonce };
}

function arm() {
  windowMessage(reply('ready'));
  port.onmessage?.({ data: reply('armed'), ports: [] });
  expect(state).toEqual({ phase: 'picking' });
}

describe('Preview inspection parent', () => {
  it('starts on the exact origin and ignores wrong-origin and wrong-window messages', () => {
    expect(post).toHaveBeenCalledOnce();
    expect(post.mock.calls[0]?.[1]).toBe(target.origin);
    windowMessage(reply('ready'), 'https://elsewhere.example');
    windowMessage(reply('ready'), target.origin, window);
    for (let i = 0; i < 12; i++) windowMessage({ type: 'dev:hot-update', id: i });
    expect(post).toHaveBeenCalledOnce();
    expect(state).toEqual({ phase: 'connecting' });
    arm();
  });

  it('binds one reviewed result and clears it on a duplicate', () => {
    arm();
    const data = { ...reply('selected'), element };
    port.onmessage?.({ data, ports: [] });
    expect(state).toEqual({ phase: 'review', element, target });
    expect(inspection.reviewIsCurrent(target)).toBe(true);
    port.onmessage?.({ data, ports: [] });
    expect(state).toEqual({ phase: 'ended', reason: 'invalid' });
    expect(inspection.reviewIsCurrent(target)).toBe(false);
    expect(port.close).toHaveBeenCalledOnce();
  });

  it('drops a queued result synchronously when the frame dimensions change', () => {
    arm();
    const old = target;
    target = { ...old, width: 500 };
    port.onmessage?.({ data: { ...reply('selected'), element }, ports: [] });
    expect(state).toEqual({ phase: 'ended', reason: 'navigation' });
    expect(inspection.reviewIsCurrent(old)).toBe(false);
  });

  it('discards obsolete callbacks after an on-load invalidation even with the same WindowProxy', () => {
    arm();
    const pending = port.onmessage;
    inspection.invalidate();
    const data = { ...reply('selected'), element };
    inspection.start();
    pending?.({ data, ports: [] });
    expect(state).toEqual({ phase: 'connecting' });
    expect(post.mock.calls[2]?.[0].generation).toBe(1);
    expect(post.mock.calls[2]?.[0].session).not.toBe(data.session);
  });

  it('closes unexpected transferred ports and rejects mismatched documents', () => {
    arm();
    const unwanted = new Port();
    port.onmessage?.({ data: { ...reply('selected'), document: 'f'.repeat(32), element }, ports: [unwanted as unknown as MessagePort] });
    expect(unwanted.close).toHaveBeenCalledOnce();
    expect(state).toEqual({ phase: 'ended', reason: 'invalid' });
  });

  it('times out a frame without a cooperating inspector', () => {
    vi.advanceTimersByTime(2_000);
    expect(state).toEqual({ phase: 'ended', reason: 'unsupported' });
  });
});

it('shows controls, bidi characters and unpaired surrogates as escapes', () => {
  expect(escapePreviewHint('a\u202Eb\u2060c\uD800\n')).toBe('a\\u{202E}b\\u{2060}c\\u{D800}\\u{A}');
});
