import {
  BOOTSTRAP_MS, BRIDGE, SELECTION_MS, VERSION, closeInspectionPorts, inspectionNonce, inspectionRateGate, isPreviewInspectionWindowMessage,
  validatePreviewInspectionMessage, type InspectionDocument, type InspectionElement, type InspectionIdentity,
  type InspectionReason,
} from '../../../../packages/preview-inspector/protocol.mjs';
import { hasHidden } from './hidden';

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
  | { phase: 'ended'; reason: InspectionReason };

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

  constructor(
    private readonly target: () => InspectionTarget | undefined,
    private readonly update: (state: InspectionState) => void,
  ) {}

  start(): void {
    this.stop();
    const target = this.target();
    const source = target?.frame.contentWindow;
    if (!target || !source || target.origin === window.origin) return;
    const session: Session = {
      target, source,
      identity: { bridge: BRIDGE, version: VERSION, generation: this.generation, session: inspectionNonce() },
      phase: 'ready', allowMessage: inspectionRateGate(),
    };
    this.session = session;
    window.addEventListener('message', this.onWindow);
    session.timer = setTimeout(() => this.finish(session, 'unsupported'), BOOTSTRAP_MS);
    this.update({ phase: 'connecting' });
    source.postMessage({ ...session.identity, type: 'hello' }, target.origin);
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
  }

  cancel(): void {
    this.stop();
    this.update({ phase: 'idle' });
  }

  stop(): void {
    const session = this.session;
    if (!session) return;
    this.session = undefined;
    window.removeEventListener('message', this.onWindow);
    clearTimeout(session.timer);
    if (session.port && session.document) {
      session.port.onmessage = null;
      session.port.onmessageerror = null;
      session.port.postMessage({ ...session.document, type: 'cancel' });
      session.port.close();
    }
  }

  private finish(session: Session, reason: InspectionReason): void {
    if (session !== this.session) return;
    this.stop();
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
