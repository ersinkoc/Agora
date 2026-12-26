import {
  BOOTSTRAP_MS, BRIDGE, MAX_MESSAGES_PER_SECOND, SELECTION_MS, VERSION, closeInspectionPorts, inspectionNonce, inspectionRateGate, isPreviewInspectionWindowMessage,
  validatePreviewInspectionMessage, type InspectionDocument, type InspectionElement, type InspectionIdentity,
  type InspectionReason,
} from '../../../../packages/preview-inspector/protocol.mjs';
import { hasHidden } from './hidden';

/** The second hello of a probe, for a page that installs the inspector a moment after it loads. */
const PROBE_RETRY_MS = 1_000;

export interface InspectionTarget {
  frame: HTMLIFrameElement;
  origin: string;
  node: string;
  forward: string;
  device: string;
  width: number;
  height: number;
}

export type InspectionState = { phase: 'idle' | 'connecting' | 'picking' }
  | { phase: 'review'; element: InspectionElement; target: InspectionTarget }
  /** `too_fast`: this window's own word, never the page's. */
  | { phase: 'ended'; reason: InspectionReason | 'too_fast' };

interface Session {
  target: InspectionTarget;
  source: Window;
  identity: InspectionIdentity;
  document?: InspectionDocument;
  port?: MessagePort;
  timer?: ReturnType<typeof setTimeout>;
  phase: 'ready' | 'armed' | 'selected' | 'review';
  allowMessage: () => boolean;
}

export class PreviewInspection {
  private session?: Session;
  private generation = 0;

  private probing?: { stop: () => void };
  private ended = false;
  /** When this window wrote to the page, the last second or so. */
  private sent: number[] = [];

  /** `supported` hears whether the framed page answered a probe (true), did not (false), or is not known yet (undefined: a new page). */
  constructor(
    private readonly target: () => InspectionTarget | undefined,
    private readonly update: (state: InspectionState) => void,
    private readonly supported: (answer: boolean | undefined) => void = () => {},
  ) {}

  /**
   * Asks the framed page, without any click, whether it carries the inspector: a hello that only a page with it answers with `ready`.
   * Nothing is armed and no port is made; the page's own bootstrap timer ends its side. A page that does not answer in time is
   * "not supported": the pane keeps Select element, quiet, and pressing it leads to the note and "How to enable". Never while a selection is on, because a hello ends the page's own.
   */
  probe(): void {
    this.stopProbe();
    this.supported(undefined);
    const target = this.target();
    const source = target?.frame.contentWindow;
    if (!target || !source || target.origin === window.origin || this.session) return;
    const identity: InspectionIdentity = { bridge: BRIDGE, version: VERSION, generation: this.generation, session: inspectionNonce() };
    const hello = () => { this.count(); source.postMessage({ ...identity, type: 'hello' }, target.origin); };
    const done = (answer: boolean) => { this.stopProbe(); this.supported(answer); };
    const onMessage = (event: MessageEvent) => {
      if (event.source !== source || event.origin !== target.origin || !isPreviewInspectionWindowMessage(event.data)) return;
      const message: unknown = event.data;
      if (validatePreviewInspectionMessage(message) && message.type === 'ready' && message.session === identity.session
        && message.generation === identity.generation) done(true);
    };
    window.addEventListener('message', onMessage);
    // A page that installs the inspector after it loads gets a second hello; none of them answering within the window is "no".
    const again = setTimeout(hello, PROBE_RETRY_MS);
    const none = setTimeout(() => done(false), BOOTSTRAP_MS + PROBE_RETRY_MS);
    this.probing = { stop: () => { window.removeEventListener('message', onMessage); clearTimeout(again); clearTimeout(none); } };
    hello();
  }

  private stopProbe(): void {
    this.probing?.stop();
    this.probing = undefined;
  }

  start(): void {
    this.stopProbe();
    this.stop();
    this.ended = false;
    const target = this.target();
    const source = target?.frame.contentWindow;
    if (!target || !source || target.origin === window.origin) return;
    if (!this.hasRoom()) {
      this.ended = true;
      this.update({ phase: 'ended', reason: 'too_fast' });
      return;
    }
    const session: Session = {
      target, source,
      identity: { bridge: BRIDGE, version: VERSION, generation: this.generation, session: inspectionNonce() },
      phase: 'ready', allowMessage: inspectionRateGate(),
    };
    this.session = session;
    window.addEventListener('message', this.onWindow);
    session.timer = setTimeout(() => this.finish(session, 'unsupported'), BOOTSTRAP_MS);
    this.update({ phase: 'connecting' });
    this.count();
    source.postMessage({ ...session.identity, type: 'hello' }, target.origin);
  }

  private count(): void { this.sent.push(performance.now()); }

  /** Whether the page would still answer a new selection's hello and connect: it leaves the eleventh message of a second unanswered, which
   *  looks like a page without the inspector. A little over a second, because the page counts from when it receives them. */
  private hasRoom(): boolean {
    const since = performance.now() - 1_200;
    this.sent = this.sent.filter((at) => at > since);
    return this.sent.length + 2 <= MAX_MESSAGES_PER_SECOND;
  }

  private onWindow = (event: MessageEvent): void => {
    const session = this.session;
    if (!session || event.source !== session.source || event.origin !== session.target.origin
      || !isPreviewInspectionWindowMessage(event.data)) return;
    const allowed = this.allow(session, event);
    if (!allowed) return;
    const message: unknown = event.data;
    if (session.phase !== 'ready' || event.ports.length || !validatePreviewInspectionMessage(message)
      || message.type !== 'ready' || message.session !== session.identity.session || message.generation !== session.identity.generation) {
      this.reject(session, event);
      return;
    }
    const identity = { ...session.identity, document: message.document };
    const { port1, port2 } = new MessageChannel();
    session.document = identity;
    session.port = port1;
    session.phase = 'armed';
    port1.onmessage = (reply) => this.onPort(session, reply);
    port1.onmessageerror = () => this.finish(session, 'invalid');
    this.count();
    session.source.postMessage({ ...identity, type: 'connect' }, session.target.origin, [port2]);
  };

  private onPort(session: Session, event: MessageEvent): void {
    if (!this.allow(session, event)) return;
    const message: unknown = event.data;
    const identity = session.document;
    if (event.ports.length || !identity || !validatePreviewInspectionMessage(message) || !('document' in message)
      || message.session !== identity.session || message.generation !== identity.generation || message.document !== identity.document) {
      this.reject(session, event);
      return;
    }
    if (message.type === 'ended') {
      this.finish(session, message.reason);
    } else if (session.phase === 'armed' && message.type === 'armed') {
      clearTimeout(session.timer);
      session.phase = 'selected';
      session.timer = setTimeout(() => this.finish(session, 'timeout'), SELECTION_MS);
      this.update({ phase: 'picking' });
    } else if (session.phase === 'selected' && message.type === 'selected') {
      clearTimeout(session.timer);
      session.phase = 'review';
      this.update({ phase: 'review', element: message.element, target: session.target });
    } else {
      this.reject(session, event);
    }
  }

  private allow(session: Session, event: MessageEvent): boolean {
    if (session !== this.session) {
      closeInspectionPorts(event.ports);
      return false;
    }
    if (!this.isCurrent(session.target)) {
      closeInspectionPorts(event.ports);
      this.invalidate();
      return false;
    }
    if (session.allowMessage()) return true;
    closeInspectionPorts(event.ports);
    this.finish(session, 'rate_limited');
    return false;
  }

  private reject(session: Session, event: MessageEvent): void {
    closeInspectionPorts(event.ports);
    this.finish(session, 'invalid');
  }

  // The WindowProxy can survive a reload. The pane also invalidates on load and before parent-initiated changes.
  isCurrent(expected: InspectionTarget): boolean {
    const current = this.target();
    return !!current && current.frame === expected.frame && current.origin === expected.origin
      && current.device === expected.device && current.node === expected.node && current.forward === expected.forward
      && current.width === expected.width && current.height === expected.height;
  }

  reviewIsCurrent(expected: InspectionTarget): boolean {
    return this.session?.phase === 'review' && this.session.target === expected && this.isCurrent(expected);
  }

  check(): void {
    if (this.session && !this.isCurrent(this.session.target)) this.invalidate();
  }

  invalidate(): void {
    this.generation++;
    if (this.session) this.finish(this.session, 'navigation');
    // A note that a selection ended (the page does not support it) is about the page that was there: a reload or a new page clears it.
    else if (this.ended) this.cancel();
  }

  cancel(): void {
    this.stop();
    this.ended = false;
    this.update({ phase: 'idle' });
  }

  stop(): void {
    this.stopProbe();
    const session = this.session;
    if (!session) return;
    this.session = undefined;
    window.removeEventListener('message', this.onWindow);
    clearTimeout(session.timer);
    if (session.port && session.document) {
      session.port.onmessage = null;
      session.port.onmessageerror = null;
      this.count();
      session.port.postMessage({ ...session.document, type: 'cancel' });
      session.port.close();
    }
  }

  private finish(session: Session, reason: InspectionReason): void {
    if (session !== this.session) return;
    this.stop();
    this.ended = true;
    this.update({ phase: 'ended', reason });
  }
}

// Escape code points the window normally filters out so the exact reviewed text stays legible, including bidi controls.
export function escapePreviewHint(value: string): string {
  return Array.from(value, (character) => {
    if (/[^\p{Cc}\p{Cf}\p{Cs}\p{Zl}\p{Zp}]/u.test(character) && !hasHidden(character)) return character;
    return `\\u{${character.codePointAt(0)?.toString(16).toUpperCase()}}`;
  }).join('');
}
