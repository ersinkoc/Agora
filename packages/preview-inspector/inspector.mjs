import { BRIDGE, VERSION, BOOTSTRAP_MS, SELECTION_MS, closeInspectionPorts, inspectionNonce, inspectionRateGate, isPreviewInspectionWindowMessage,
  validatePreviewInspectionMessage } from './protocol.mjs';
import { describePreviewElement, previewOutline } from './element.mjs';

function canonicalOrigin(value) {
  if (typeof value !== 'string' || value.length > 2_048) return null;
  try {
    const url = new URL(value);
    if ((url.protocol === 'http:' || url.protocol === 'https:') && (value === url.origin || value === url.origin + '/')) {
      return url.origin;
    }
  } catch {
    // Invalid configuration leaves the inspector inert.
  }
  return null;
}

const installations = new WeakMap();

// The app explicitly calls this from its development entry point before installing normal interaction handlers.
export function installPreviewInspector({ parentOrigin } = {}) {
  const origin = canonicalOrigin(parentOrigin);
  if (!origin || typeof window === 'undefined' || window.parent === window) return () => {};
  installations.get(window)?.();

  const parent = window.parent;
  const doc = inspectionNonce();
  const allowMessage = inspectionRateGate();
  let current;
  let disposed = false;

  function end(reason) {
    const session = current;
    if (!session) return;
    current = undefined;
    clearTimeout(session.timer);
    session.stopSelection?.();
    session.stopNavigation();
    if (session.port) {
      session.port.onmessage = null;
      session.port.onmessageerror = null;
      session.port.postMessage({ ...session.identity, type: 'ended', reason });
      session.port.close();
    }
  }

  function watchNavigation() {
    const navigation = () => end('navigation');
    const events = ['pagehide', 'popstate', 'hashchange'];
    for (const event of events) window.addEventListener(event, navigation);
    let watching = true;
    const methods = ['pushState', 'replaceState'].map((key) => {
      const original = history[key];
      const wrapped = function (...args) {
        const result = Reflect.apply(original, this, args);
        if (watching) navigation();
        return result;
      };
      history[key] = wrapped;
      return { key, original, wrapped };
    });
    return () => {
      watching = false;
      for (const event of events) window.removeEventListener(event, navigation);
      for (const { key, original, wrapped } of methods) {
        if (history[key] === wrapped) history[key] = original;
      }
    };
  }

  function select(session) {
    let hoverTarget;
    let frame = 0;
    const overlay = document.createElement('div');
    overlay.setAttribute('aria-hidden', 'true');
    Object.assign(overlay.style, {
      position: 'fixed', pointerEvents: 'none', zIndex: '2147483647', boxSizing: 'border-box',
      outline: '2px solid Highlight', outlineOffset: '-2px', display: 'none',
    });
    document.documentElement.append(overlay);

    const suppress = (event) => {
      event.preventDefault();
      event.stopImmediatePropagation();
    };
    const pick = (target) => {
      if (current !== session) return;
      const element = describePreviewElement(target);
      if (!element) {
        end('unsupported');
        return;
      }
      const result = { ...session.identity, type: 'selected', element };
      if (!validatePreviewInspectionMessage(result)) {
        end('invalid');
        return;
      }
      clearTimeout(session.timer);
      session.stopSelection();
      session.stopSelection = undefined;
      session.port.postMessage(result);
    };
    const onClick = (event) => {
      suppress(event);
      pick(event.target);
    };
    const onKey = (event) => {
      if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
      if (event.key === 'Escape') {
        suppress(event);
        end('cancelled');
      } else if (event.key === 'Enter' || event.key === ' ') {
        // Leave typing and other native field interactions alone.
        const target = document.activeElement;
        if (target?.isContentEditable || target?.matches('input, textarea, select')) return;
        suppress(event);
        pick(target);
      }
    };
    const updateOutline = () => {
      frame = 0;
      const rect = previewOutline(hoverTarget);
      if (!rect) {
        overlay.style.display = 'none';
        return;
      }
      Object.assign(overlay.style, {
        display: 'block', left: `${rect.x}px`, top: `${rect.y}px`, width: `${rect.width}px`, height: `${rect.height}px`,
      });
    };
    const onMove = (event) => {
      hoverTarget = event.target;
      if (!frame) frame = requestAnimationFrame(updateOutline);
    };
    const onLeave = () => {
      hoverTarget = undefined;
      if (!frame) frame = requestAnimationFrame(updateOutline);
    };

    window.addEventListener('click', onClick, true);
    window.addEventListener('keydown', onKey, true);
    window.addEventListener('pointermove', onMove, true);
    document.addEventListener('pointerleave', onLeave);
    return () => {
      window.removeEventListener('click', onClick, true);
      window.removeEventListener('keydown', onKey, true);
      window.removeEventListener('pointermove', onMove, true);
      document.removeEventListener('pointerleave', onLeave);
      if (frame) cancelAnimationFrame(frame);
      overlay.remove();
    };
  }

  function onWindow(event) {
    if (disposed || event.source !== parent || event.origin !== origin || !isPreviewInspectionWindowMessage(event.data)) return;
    if (!allowMessage()) {
      end('rate_limited');
      closeInspectionPorts(event.ports);
      return;
    }
    const message = event.data;
    if (!validatePreviewInspectionMessage(message)
      || (message.type !== 'hello' && message.type !== 'connect')
      || event.ports.length !== (message.type === 'connect' ? 1 : 0)) {
      closeInspectionPorts(event.ports);
      end('invalid');
      return;
    }

    if (message.type === 'hello') {
      end('cancelled');
      const identity = { bridge: BRIDGE, version: VERSION, session: message.session, generation: message.generation, document: doc };
      current = { identity, stopNavigation: watchNavigation(), timer: setTimeout(() => end('timeout'), BOOTSTRAP_MS) };
      parent.postMessage({ ...identity, type: 'ready' }, origin);
      return;
    }

    const session = current;
    if (!session || session.port || !matches(session, message)) {
      closeInspectionPorts(event.ports);
      end('invalid');
      return;
    }
    clearTimeout(session.timer);
    session.port = event.ports[0];
    session.port.onmessage = (reply) => {
      if (current !== session) {
        closeInspectionPorts(reply.ports);
        return;
      }
      const allowed = allowMessage();
      const payload = reply.data;
      if (allowed && !reply.ports.length && validatePreviewInspectionMessage(payload) && payload.type === 'cancel'
        && matches(session, payload)) {
        end('cancelled');
      } else {
        closeInspectionPorts(reply.ports);
        end(allowed ? 'invalid' : 'rate_limited');
      }
    };
    session.port.onmessageerror = () => { if (current === session) end('invalid'); };
    session.stopSelection = select(session);
    session.timer = setTimeout(() => end('timeout'), SELECTION_MS);
    session.port.postMessage({ ...session.identity, type: 'armed' });
  }

  function matches(session, message) {
    const id = session.identity;
    return message.session === id.session && message.document === id.document && message.generation === id.generation;
  }

  function dispose() {
    if (disposed) return;
    disposed = true;
    end('disposed');
    window.removeEventListener('message', onWindow);
    if (installations.get(window) === dispose) installations.delete(window);
  }

  installations.set(window, dispose);
  window.addEventListener('message', onWindow);
  return dispose;
}
