// A plugin's pane body (ADR-0114 decisions 2 and 3; docs/ux/plugins.md): its sandboxed frame and the bridge that answers it. The window's
// pane bar above it (Workspace.tsx) carries the plugin's name and the "plugin" marker; the frame draws only inside the pane body, and
// nothing it does can reach outside that box. The bridge answers only this frame, only the capabilities the person granted, and only
// from the plugin view (projection.ts): never the built-in panels' context, state or actions.
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { directionOf, getLanguage, t } from '../i18n';
import { Button } from '../components/kit';
import { mergeLines, type ChatLine } from '../net/chat';
import { themeStore } from '../themes/store';
import { COLOR_TOKENS } from '../themes/tokens';
import type { Capability, ReadCapability } from './capabilities';
import { FRAME_SANDBOX, frameUrl } from './frameDoc';
import { type CheckedPlugin, type PluginPanelDecl, typeOf } from './package';
import { type PluginView, type ThemeFacts, knownAgents, project, projectChanges, projectChat } from './projection';
import type { PluginHost } from '../layout/panels';
import { pluginPanelId } from './package';
import { pluginCommandId } from '../keys/commands';
import { registerCommand } from '../keys/registry';
import { ReloadNote } from './ReloadNote';
import { safeKeyFromFrame } from './safe';
import { type ActionError, type ActionMessage, type Inbound, type MessageRouter, type Outbound, ACTION_BURST, ACTION_RATE, COMMAND_RATE, COMMAND_TURN_MS, MAX_WATCHES, actionCapability, actionGranted, badText, checkedPresentation, frameFilter, gate, messageRouter, presentationCapability, rateLimiter } from './protocol';
import { pluginPresentation } from './presentation';
import { linkFrameStopped, pluginLinkDelivery, stopFrameLinks } from './linkDelivery';
import { pluginStore } from './store';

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

/** Whether the window is busy with a decision (ADR-0114 Amendment B, B4): a dialog of the window is open (a Review, the attention dialog,
 *  a confirmation, the Plugins dialog), or a request that asks in a dialog's role (a machine or a device asking to join). Every action
 *  then answers `busy` and nothing moves. */
export const WINDOW_DIALOG = '[role="dialog"], [role="alertdialog"], dialog[open], [aria-modal="true"]';
export function windowBusy(doc: Document): boolean {
  for (const el of doc.querySelectorAll(WINDOW_DIALOG)) {
    if (el.getClientRects().length > 0) return true;
  }
  return false;
}

/** Whether the window itself has the person's transient activation now (B3). An engine without `navigator.userActivation` never has
 *  it, so there no in-use action is taken (it fails closed). */
const windowActivated = (): boolean => (navigator as Navigator & { userActivation?: { isActive: boolean } }).userActivation?.isActive === true;

interface Watch { cap: ReadCapability; last?: string; close?: () => void; lines?: ChatLine[]; key?: string; reads?: number; newest?: number }

export function PluginFrame({ plugin, panel, granted: grantedNow, view, dev, host }: { plugin: CheckedPlugin; panel: PluginPanelDecl; granted: readonly Capability[]; view: PluginView; dev: boolean; host?: PluginHost }) {
  // F518900: the same grants in a new array (the store rebuilt its entry: a grant saved unchanged) are the same frame (registry.tsx keys it
  // by their words), whose loader says `boot` only once: its bridge is not set up again, or it would never answer the frame again.
  const granted = useMemo(() => grantedNow, [grantedNow.join(',')]);
  const frame = useRef<HTMLIFrameElement>(null);
  const latest = useRef(view);
  latest.current = view;
  const hostRef = useRef(host);
  hostRef.current = host;
  // Whether the frame is in use (the person clicked into it), read by the action check at once: `away` and a taken action set it
  // before React renders again.
  const activeRef = useRef(false);
  const [active, setActiveState] = useState(false);
  const setActive = useCallback((on: boolean) => { activeRef.current = on; setActiveState(on); if (on) setUsed((n) => n + 1); }, []);
  // B6: until when a command the person ran lets this frame take one action (a command's turn), and how the window hands a command to
  // the frame (set while its messages are read). `used` counts the person's turns with the frame, so the frame used last takes its
  // plugin's commands (its handlers registered again, last).
  const commandTurn = useRef(0);
  const deliver = useRef<(command: string) => void>(() => {});
  const [used, setUsed] = useState(0);
  const [dropped, setDropped] = useState(0);
  // A frame that sends a malformed or oversized message, or floods the window, is taken away (reading a message costs the window as
  // much as the frame put in it); the person can start it again.
  // `focus`: it kept taking the keyboard while not in use (ADR-0114 decision 4: the focus is the person's).
  const [stopped, setStopped] = useState<false | 'messages' | 'unreadable' | 'focus'>(false);
  const steals = useRef<number[]>([]);
  const flushNow = useRef<() => void>(() => {});
  const m = plugin.manifest;
  const pane = view.pane.id;
  useEffect(() => {
    if (!stopped) return;
    pluginPresentation.forgetOutput(m.id);
    return stopFrameLinks(plugin, pane);
  }, [stopped, m.id, pane, plugin]);
  // The loader sends boot once. Register its window during commit, before the browser
  // can deliver that message while passive effects are still pending.
  useLayoutEffect(() => {
    const win = frame.current?.contentWindow;
    if (!win) return;
    const filter = frameFilter(undefined, (why) => { alive = false; setStopped(why === 'rate' ? 'messages' : 'unreadable'); });
    const watches = new Map<number, Watch>();
    const pendingReads = new Set<() => void>();
    let booted = false;
    let closeLinks: (() => void) | undefined;
    const allowLink = rateLimiter();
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
    const allowAction = rateLimiter(ACTION_RATE, ACTION_BURST);
    // The person's turn with this frame (B3), judged from what the window observes, never from the frame's word: the frame is in use,
    // has the window's focus, is on screen, and the window has the person's transient activation (which a click or key inside the frame
    // gives it, and a timer never does: scripts/e2e-plugin-gesture.mjs).
    const inTurn = () => {
      const f = frame.current;
      if (!f || !activeRef.current || f.inert || !document.hasFocus() || document.activeElement !== f) return false;
      const r = f.getBoundingClientRect();
      return r.width > 0 && r.height > 0 && windowActivated();
    };
    // B3: a command the person ran (palette or key) gives the frame one action within COMMAND_TURN_MS, without putting it in use.
    const inCommandTurn = () => Date.now() < commandTurn.current;
    const allowCommand = rateLimiter(COMMAND_RATE, COMMAND_RATE);
    deliver.current = (command: string) => {
      if (!allowCommand(Date.now())) return;
      commandTurn.current = Date.now() + COMMAND_TURN_MS;
      post({ agora: 1, type: 'command', command });
    };
    // An action (Amendment B): granted, in the person's turn, within its rate, the window not busy, a panel of its own or an agent its
    // view holds; then the window acts, and the turn is over (the frame is inert again, the focus is on the pane the window showed).
    const act = (msg: ActionMessage) => {
      const fail = (error: ActionError) => post({ agora: 1, type: 'result', id: msg.id, ok: false, error });
      if (!actionGranted(actionCapability(msg), granted)) return fail('not-granted');
      // Outside the person's turn nothing is counted, so a plugin's own timer cannot use up the rate its person's clicks need.
      if (!inTurn() && !inCommandTurn()) return fail('no-gesture');
      if (!allowAction(Date.now())) return fail('too-fast');
      if (windowBusy(document)) return fail('busy');
      const h = hostRef.current;
      if (!h) return fail('unavailable');
      const known = knownAgents(latest.current, granted);
      let out: ActionError | undefined;
      if (msg.type === 'open') {
        const decl = m.panels.find((d) => d.id === msg.panel);
        const tool = decl?.kind === 'tool';
        if (!decl || (tool ? msg.agent === null || !known.has(msg.agent) : msg.agent !== null)) return fail('unavailable');
        out = h.open(pluginPanelId(m.id, decl.id), tool && msg.agent !== null ? { agent: msg.agent } : undefined);
      } else if (msg.type === 'focus') {
        if (!known.has(msg.agent)) return fail('unavailable');
        out = h.focus(msg.agent);
      } else {
        if (!known.has(msg.agent)) return fail('unavailable');
        if (badText(msg.text)) return fail('bad-text');
        out = h.prepare(msg.agent, msg.text, { name: m.name, dev });
      }
      if (out) return fail(out);
      // One gesture, one action; a command's turn allows one too.
      commandTurn.current = 0;
      setActive(false);
      post({ agora: 1, type: 'result', id: msg.id, ok: true, data: null });
    };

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
      let sync = true;
      const conn = v.chat.connect((batch, replace) => {
        lines = replace ? [...batch] : mergeLines(lines, batch);
        if (!w) {
          if (first) {
            clearTimeout(timeout);
            if (!sync && cancel) pendingReads.delete(cancel);
            give();
            queueMicrotask(() => conn.close());
          }
          return;
        }
        clearTimeout(timeout);
        give();
      });
      sync = false;
      if (w) w.close = () => { clearTimeout(timeout); conn.close(); };
      else if (first) { cancel = () => { clearTimeout(timeout); conn.close(); }; pendingReads.add(cancel); }
    };

    const on = (msg: Inbound) => {
      // t-2922: the safe-mode key, heard by the frame's loader while the frame had the keyboard. The window's own act, never the plugin's:
      // only with the person's activation, and only while the keyboard is in this frame or on the page itself (`safeKeyFromFrame`).
      if (msg.type === 'safe-key') {
        const held = document.activeElement;
        safeKeyFromFrame(held === frame.current || held === document.body || held === null);
        return;
      }
      if (msg.type === 'boot') {
        if (booted) return;
        booted = true;
        const files = [...plugin.files].map(([name, bytes]) => ({ name, type: typeOf(name) ?? 'application/octet-stream', bytes }));
        post({ agora: 1, type: 'load', plugin: { id: m.id, name: m.name, version: m.version }, panel: panel.id, granted: [...granted], entry: m.entry, scheme: themeStore.scheme(), lang: getLanguage(), dir: directionOf(getLanguage()), files });
        if (granted.includes('links.handle')) closeLinks = pluginLinkDelivery.connect({ plugin, panel: panel.id, pane }, (payload) => {
          const state = pluginStore.state();
          if (!alive || !state.ready || state.safe || linkFrameStopped(plugin) || !state.plugins.some((p) => p.plugin === plugin && p.state === 'ready' && p.granted.includes('links.handle'))) return;
          if (!allowLink(Date.now())) return;
          commandTurn.current = 0;
          setActive(false);
          post({ agora: 1, type: 'link', text: payload.text, pattern_id: payload.pattern_id });
        });
        return;
      }
      if (msg.type === 'unwatch') { watches.get(msg.id)?.close?.(); watches.delete(msg.id); return; }
      if (msg.type === 'open' || msg.type === 'focus' || msg.type === 'prepare') { act(msg); return; }
      if (msg.type === 'status' || msg.type === 'notice') {
        if (!booted) return;
        if (!granted.includes(presentationCapability(msg))) {
          post({ agora: 1, type: 'result', id: msg.id, ok: false, error: 'not-granted' });
          return;
        }
        const checked = checkedPresentation(msg);
        const result = typeof checked === 'string' ? { error: checked }
          : checked.type === 'status' ? { error: pluginPresentation.acceptStatus(m.id, checked.segment) }
          : pluginPresentation.acceptNotice(m.id, checked.notice);
        if (result.error) post({ agora: 1, type: 'result', id: msg.id, ok: false, error: result.error });
        else answer(msg.id, null, true);
        if ('stop' in result && result.stop) { alive = false; setStopped('messages'); }
        return;
      }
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
      closeLinks?.();
      theme();
      clearInterval(counter);
      if (timer) clearTimeout(timer);
      for (const close of pendingReads) close();
      pendingReads.clear();
      for (const w of watches.values()) w.close?.();
      watches.clear();
      flushNow.current = () => {};
      deliver.current = () => {};
      commandTurn.current = 0;
    };
  }, [plugin, panel, granted, m, stopped, dev, pane, setActive]);

  // B6: while this panel is drawn, the plugin's commands that go to it act here (registered again each time the person uses this frame,
  // so the frame used last takes them). A command does not put the frame in use or focus it; the frame only hears it.
  useEffect(() => {
    if (stopped || !granted.includes('commands.add')) return;
    const offs = m.commands.filter((c) => c.panel === panel.id).map((c) => registerCommand(pluginCommandId(m.id, c.id), { run: () => deliver.current(c.id) }));
    return () => { for (const off of offs) off(); };
  }, [m, panel.id, granted, stopped, used]);

  // Every new view (the window's state moved) is compared with what each watch last sent.
  useEffect(() => { flushNow.current(); });

  // The focus is the person's (ADR-0114 decision 4): the frame is inert, so nothing in it can take the keyboard, until the person clicks
  // into it (or presses Enter on it); it is inert again as soon as they click or move the focus anywhere else in the window. So a
  // plugin can never hold the focus against them, and the safe-mode key always reaches the window once they have clicked outside.
  const box = useRef<HTMLDivElement>(null);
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
    let blurTimer: ReturnType<typeof setTimeout> | undefined;
    let live = true;
    const blur = () => {
      clearTimeout(blurTimer);
      blurTimer = setTimeout(() => {
        blurTimer = undefined;
        if (!live || activeRef.current || !document.hasFocus()) return;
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
    };
    window.addEventListener('pointerdown', away, true);
    window.addEventListener('focusin', away, true);
    window.addEventListener('blur', blur);
    return () => { live = false; clearTimeout(blurTimer); clearTimeout(into); if (own) idleFrames.delete(own); window.removeEventListener('pointerdown', away, true); window.removeEventListener('focusin', away, true); window.removeEventListener('blur', blur); };
  }, [active, stopped]);

  if (stopped) {
    return (
      <div className="grid min-h-0 flex-1 place-items-center p-4 text-center" data-plugin-stopped="">
        <div className="grid justify-items-center gap-2">
          <p className="m-0 text-muted">{t(stopped === 'focus' ? 'plugin-stopped-focus' : stopped === 'unreadable' ? 'plugin-stopped-unreadable' : 'plugin-stopped', { name: panel.name ?? m.name })}</p>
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
