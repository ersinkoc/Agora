// A plugin's pane body (ADR-0114 decisions 2 and 3; docs/ux/plugins.md): its sandboxed frame and the bridge that answers it. The window's
// pane bar above it (Workspace.tsx) carries the plugin's name and the "plugin" marker; the frame draws only inside the pane body, and
// nothing it does can reach outside that box. The bridge answers only this frame, only the capabilities the person granted, and only
// from the plugin view (projection.ts): never the built-in panels' context, state or actions.
import { useEffect, useRef, useState } from 'react';
import { directionOf, getLanguage, t } from '../i18n';
import { Button } from '../components/kit';
import { mergeLines, type ChatLine } from '../net/chat';
import { themeStore } from '../themes/store';
import { COLOR_TOKENS } from '../themes/tokens';
import type { Capability } from './capabilities';
import { FRAME_SANDBOX, frameUrl } from './frameDoc';
import { type CheckedPlugin, type PluginPanelDecl, typeOf } from './package';
import { type PluginView, type ThemeFacts, project, projectChanges, projectChat } from './projection';
import { ReloadNote } from './ReloadNote';
import { type Inbound, type MessageRouter, type Outbound, MAX_WATCHES, frameFilter, gate, messageRouter } from './protocol';

// One listener for every plugin frame of this window (protocol.ts `messageRouter`): a message is taken only from a frame's own window.
let shared: MessageRouter | undefined;
function router(): MessageRouter {
  if (!shared) {
    const r = messageRouter();
    window.addEventListener('message', (e) => { r.receive(e); });
    shared = r;
  }
  return shared;
}

/** The theme's colours as the window draws them now. */
export function themeFacts(): ThemeFacts {
  const css = getComputedStyle(document.documentElement);
  const tokens: Record<string, string> = {};
  for (const k of COLOR_TOKENS) { const v = css.getPropertyValue(`--${k}`).trim(); if (v) tokens[k] = v; }
  return { scheme: themeStore.scheme(), tokens };
}

const FLUSH_MS = 250;
/** A frame not in use that takes the keyboard this many times within `STEAL_WINDOW_MS` is stopped (a plugin focusing its own input once
 *  after it loads takes it once). */
export const STEALS_STOPPED = 3;
export const STEAL_WINDOW_MS = 10_000;
/** The plugin frames on the page that are not in use, so a frame that takes the keyboard while inert can be named (see the guard). */
const idleFrames = new Set<HTMLIFrameElement>();
/** The frame not in use that holds the keyboard now: the active element when it is one of them, else the only one there is. With
 *  several and the window naming none of them, nobody is blamed (the focus is still sent back). */
export function stealer(active: Element | null, idle: ReadonlySet<HTMLIFrameElement>): HTMLIFrameElement | undefined {
  if (active instanceof HTMLIFrameElement && idle.has(active)) return active;
  return idle.size === 1 ? [...idle][0] : undefined;
}
const READ_TIMEOUT_MS = 5000;

interface Watch { cap: Capability; last?: string; close?: () => void; lines?: ChatLine[]; key?: string; reads?: number; newest?: number }

export function PluginFrame({ plugin, panel, granted, view, dev }: { plugin: CheckedPlugin; panel: PluginPanelDecl; granted: readonly Capability[]; view: PluginView; dev: boolean }) {
  const frame = useRef<HTMLIFrameElement>(null);
  const latest = useRef(view);
  latest.current = view;
  const [dropped, setDropped] = useState(0);
  // A frame that sends a malformed or oversized message, or floods the window, is taken away (reading a message costs the window as
  // much as the frame put in it); the person can start it again.
  // `focus`: it kept taking the keyboard while not in use (ADR-0114 decision 4: the focus is the person's).
  const [stopped, setStopped] = useState<false | 'messages' | 'focus'>(false);
  const steals = useRef<number[]>([]);
  const flushNow = useRef<() => void>(() => {});
  const m = plugin.manifest;
  useEffect(() => {
    const win = frame.current?.contentWindow;
    if (!win) return;
    const filter = frameFilter(undefined, () => { alive = false; setStopped('messages'); });
    const watches = new Map<number, Watch>();
    const pendingReads = new Set<() => void>();
    let booted = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let alive = true;
    const post = (msg: Outbound) => { if (alive) frame.current?.contentWindow?.postMessage(msg, '*'); };
    const answer = (id: number, data: unknown, first: boolean) => post(first ? { agora: 1, type: 'result', id, ok: true, data } : { agora: 1, type: 'update', id, data });
    // A watch refused at its first answer is not running: the frame's loader forgets it without `unwatch`, so it keeps no slot (F1822).
    const refuse = (id: number, w: Watch | undefined) => {
      if (w && watches.get(id) === w) watches.delete(id);
      post({ agora: 1, type: 'result', id, ok: false, error: 'unavailable' });
    };
    const count = () => { const c = filter.counts; setDropped(c.type + c.size + c.rate); };

    // Sends what changed since the last answer of each watch. Changes come from the window's state (every render) and the theme.
    const flush = () => {
      timer = undefined;
      const v = latest.current;
      for (const [id, w] of watches) {
        if (w.cap === 'chat.read') continue;
        if (w.cap === 'changes.read') { if (v.changesKey !== w.key) void readChanges(id, w, false); continue; }
        const data = project(w.cap, v, themeFacts);
        const s = JSON.stringify(data);
        if (s !== w.last) { w.last = s; answer(id, data, false); }
      }
    };
    flushNow.current = () => { if (!timer && watches.size > 0) timer = setTimeout(flush, FLUSH_MS); };

    const readChanges = async (id: number, w: Watch | undefined, first: boolean) => {
      const v = latest.current;
      const agent = v.pane.agent;
      if (w) w.key = v.changesKey;
      // F1823: a watch's reads can finish out of order; one that finishes after a newer one is dropped, so the last answer is the
      // changes as they are (and a watch whose changes keep moving still gets every read that is not overtaken).
      const read = w ? (w.reads = (w.reads ?? 0) + 1) : 0;
      const stale = () => !!w && (!watches.has(id) || read < (w.newest ?? 0));
      const answered = () => !!w && (w.newest ?? 0) > 0;
      if (!v.diff || !agent) { if (first) refuse(id, w); return; }
      try {
        const data = projectChanges(agent.id, await v.diff());
        if (stale()) return;
        const result = first || (!!w && !answered());
        if (w) w.newest = read;
        const s = JSON.stringify(data);
        if (w) { if (s === w.last) return; w.last = s; }
        answer(id, data, result);
      } catch { if ((first || !answered()) && !stale()) refuse(id, w); }
    };
    // The bound agent's conversation: a read takes the first batch and closes; a watch keeps the stream and sends each change.
    const readChat = (id: number, w: Watch | undefined) => {
      const v = latest.current;
      const agent = v.pane.agent;
      if (!v.chat || !agent) { refuse(id, w); return; }
      let first = true;
      let lines: ChatLine[] = [];
      const give = () => { const data = projectChat(agent.id, lines); answer(id, data, first); first = false; };
      let cancel: (() => void) | undefined;
      const timeout = setTimeout(() => { if (first) { if (cancel) pendingReads.delete(cancel); conn.close(); refuse(id, w); first = false; } }, READ_TIMEOUT_MS);
      const conn = v.chat.connect((batch, replace) => {
        lines = replace ? [...batch] : mergeLines(lines, batch);
        if (!w) { if (first) { clearTimeout(timeout); if (cancel) pendingReads.delete(cancel); give(); queueMicrotask(() => conn.close()); } return; }
        clearTimeout(timeout);
        give();
      });
      if (w) w.close = () => { clearTimeout(timeout); conn.close(); };
      else { cancel = () => { clearTimeout(timeout); conn.close(); }; pendingReads.add(cancel); }
    };

    const on = (msg: Inbound) => {
      if (msg.type === 'boot') {
        if (booted) return;
        booted = true;
        const files = [...plugin.files].map(([name, bytes]) => ({ name, type: typeOf(name) ?? 'application/octet-stream', bytes }));
        post({ agora: 1, type: 'load', plugin: { id: m.id, name: m.name, version: m.version }, panel: panel.id, granted: [...granted], entry: m.entry, scheme: themeStore.scheme(), lang: getLanguage(), dir: directionOf(getLanguage()), files });
        return;
      }
      if (msg.type === 'unwatch') { watches.get(msg.id)?.close?.(); watches.delete(msg.id); return; }
      const g = gate(msg.cap, granted);
      if (!g.ok) { post({ agora: 1, type: 'result', id: msg.id, ok: false, error: g.error }); return; }
      if (msg.type === 'watch' && (watches.size >= MAX_WATCHES || watches.has(msg.id))) { post({ agora: 1, type: 'result', id: msg.id, ok: false, error: 'too-many' }); return; }
      const w: Watch | undefined = msg.type === 'watch' ? { cap: g.cap } : undefined;
      if (w) watches.set(msg.id, w);
      if (g.cap === 'chat.read') { readChat(msg.id, w); return; }
      if (g.cap === 'changes.read') { void readChanges(msg.id, w, true); return; }
      const data = project(g.cap, latest.current, themeFacts);
      if (w) w.last = JSON.stringify(data);
      answer(msg.id, data, true);
    };
    const off = router().add(win, filter, (msg) => on(msg));
    const counter = setInterval(count, 1000);
    const theme = themeStore.subscribe(() => flushNow.current());
    return () => {
      alive = false;
      off();
      theme();
      clearInterval(counter);
      if (timer) clearTimeout(timer);
      for (const close of pendingReads) close();
      pendingReads.clear();
      for (const w of watches.values()) w.close?.();
      watches.clear();
      flushNow.current = () => {};
    };
  }, [plugin, panel, granted, m, stopped]);

  // Every new view (the window's state moved) is compared with what each watch last sent.
  useEffect(() => { flushNow.current(); });

  // The focus is the person's (ADR-0114 decision 4): the frame is inert, so nothing in it can take the keyboard, until the person clicks
  // into it (or presses Enter on it); it is inert again as soon as they click or move the focus anywhere else in the window. So a
  // plugin can never hold the focus against them, and the safe-mode key always reaches the window once they have clicked outside.
  const box = useRef<HTMLDivElement>(null);
  const [active, setActive] = useState(false);
  const activeRef = useRef(active);
  activeRef.current = active;
  useEffect(() => {
    // After the click's own default focus (on the box, the click's target while the frame was inert), or the frame would lose it at once
    // and the person's first keys would go to the box instead of the plugin.
    const into = active ? setTimeout(() => { if (activeRef.current) frame.current?.focus(); }, 0) : undefined;
    const own = frame.current;
    if (own && !active) idleFrames.add(own);
    const away = (e: Event) => { if (activeRef.current && !(e.target instanceof Node && box.current?.contains(e.target))) setActive(false); };
    // Focus that reaches a frame not in use goes back to the window. Inert does not stop a frame's own `window.focus()` from taking the
    // keyboard, and the window then still names its body (or the inert frame) as the active element, so the guard looks at where the
    // focus went: the window lost it (`blur`) yet the page still has it, and no frame in use holds it. Shown by the e2e's stealer under a
    // slowed CPU: every key went to the inert frame until this took the focus back each time (CI flake of 2026-11-27/28).
    // A frame that does it again and again is stopped: taking the focus back is a race a frame asking every few milliseconds wins (keys
    // pressed in between still went to it), and the stopped frame is gone, so the keys reach the window.
    const blur = () => setTimeout(() => {
      if (activeRef.current || !document.hasFocus()) return;
      const held = document.activeElement;
      if (held instanceof HTMLIFrameElement && !held.inert) return; // a frame in use (this window's or another pane's) keeps it
      if (own && stealer(held, idleFrames) === own) {
        const now = Date.now();
        steals.current = [...steals.current.filter((at) => now - at < STEAL_WINDOW_MS), now];
        if (steals.current.length >= STEALS_STOPPED) { steals.current = []; setStopped('focus'); }
      }
      frame.current?.blur();
      window.focus();
    }, 0);
    window.addEventListener('pointerdown', away, true);
    window.addEventListener('focusin', away, true);
    window.addEventListener('blur', blur);
    return () => { clearTimeout(into); if (own) idleFrames.delete(own); window.removeEventListener('pointerdown', away, true); window.removeEventListener('focusin', away, true); window.removeEventListener('blur', blur); };
  }, [active, stopped]);

  if (stopped) {
    return (
      <div className="grid min-h-0 flex-1 place-items-center p-4 text-center" data-plugin-stopped="">
        <div className="grid justify-items-center gap-2">
          <p className="m-0 text-muted">{t(stopped === 'focus' ? 'plugin-stopped-focus' : 'plugin-stopped', { name: panel.name ?? m.name })}</p>
          <Button size="sm" onClick={() => { setDropped(0); setStopped(false); }}>{t('plugin-restart')}</Button>
        </div>
      </div>
    );
  }
  // A development plugin's pane says, above the frame's box and in the window's words, when its changed file was not loaded.
  return (<>
    {dev && <ReloadNote plugin={m.id} name={m.name} />}
    <div ref={box} className="flex min-h-0 w-full flex-1 flex-col outline-none" data-plugin-box="" data-active={active ? '' : undefined}
      tabIndex={active ? -1 : 0} aria-label={active ? undefined : t('plugin-frame-use', { name: panel.name ?? m.name })}
      onPointerDown={() => { if (!active) setActive(true); }}
      onKeyDown={(e) => { if (!active && e.target === e.currentTarget && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); setActive(true); } }}>
      <iframe ref={frame} src={frameUrl(import.meta.env.BASE_URL)} sandbox={FRAME_SANDBOX} referrerPolicy="no-referrer" title={t('plugin-frame-title', { name: panel.name ?? m.name })}
        inert={!active} className="block min-h-0 w-full flex-1 border-0 bg-transparent" data-plugin-frame={m.id} data-plugin-dev={dev ? '' : undefined} data-dropped={dropped} />
    </div>
  </>);
}
