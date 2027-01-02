import { useContext, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { binaryBytes, inputBytes, replayTail, snapshotAfterSize } from './frames';
import { historyCapLine, reconnectLine } from './reconnectLine';
import { TerminalFloat } from './TerminalFloat';
import { ClipboardShare, fitsClipboardText } from '../components/clipboardShare';
import { FindBar } from './FindBar';
import { OfferGate } from './clipboard';
import { writeClipboardText } from '../net/clipboard';
import { type TerminalRenderer, XtermRenderer } from './renderer';
import type { TerminalSession, TerminalSource } from './source';
import { terminalPrefs, terminalSize } from './prefs';
import { KeyBar, useTouch } from './KeyBar';
import { keyBytes, withCtrl, type BarKey } from './keys';
import { TerminalSizing } from './sizing';
import { isTerminalReply } from './replies';
import { pasteLines } from './paste';
import { PasteConfirm } from './PasteConfirm';
import { TypingBar } from './TypingBar';
import { TypingLost, useTypingLost } from './TypingLost';
import type { TypingPlaces } from './typingChoice';
import { t } from '../i18n';
import { TerminalPluginLinkContext, type TerminalPluginLink } from './pluginLinks';
import { pluginStore } from '../plugins/store';
import { registerClipboardTarget } from '../net/clipboardTarget';
import { openContextMenu } from '../layout/ContextMenu';
import { pasteRefused } from '../net/pasteRefused';
import { DROP_NOTE_MS, dropNoteKey, registerDropPane, type DropNote, type DropRefusal } from '../net/desktopDrop';
import { inDesktopApp } from '../net/desktopShell';
import type { AgentTileModel } from '../model';
import { PaneImagesContext, onGivenImages } from './paneImages';
import { droppedFiles, useImagePaste } from './useImagePaste';

const noChange = () => () => {};

interface PendingPaste {
  id: number;
  text: string;
  renderer: TerminalRenderer;
  source: TerminalSource;
  touch: boolean;
  decide: (paste: boolean) => void;
}

// How long a freshly opened terminal waits before it says that the machine did not answer (t-19445).
const FIRST_DRAW_WAIT_MS = 5000;

// Binds a renderer to a source. Input goes straight to the source (it outranks output, ADR-0022); output is
// written as it arrives; the renderer is torn down with the component. On a touch screen the key bar sits under it (ADR-0067).
// `dropMachine`, an agent's machine: inside the desktop app a file dropped on the terminal is pasted when the agent runs on this
// machine (net/desktopDrop.ts), through the same paste as ⌘V.
// `agent`: whose terminal it is, and `places` its project and machine, for the bar that asks the owner's OK to type into it
// (TypingBar.tsx).
/** `away` (t-10820): the agent's machine's name while it is not connected. A terminal that has drawn nothing yet says when it will
 *  ("Shown when <machine> is back") instead of standing empty; one that has drawn keeps its last screen. It draws once the machine is
 *  back, as the source's snapshot arrives. */
export function TerminalView({ source, label, dropMachine, agent, places, away, imageAgent, watching }: {
  source: TerminalSource; label: string; dropMachine?: string; agent?: string; places?: TypingPlaces; away?: string; imageAgent?: AgentTileModel;
  // t-19136 F3: a viewer's window (ADR-0106): keys go nowhere, so the first one the person types shows one quiet line saying so, once.
  watching?: boolean;
}) {
  // `away` is the agent's machine as the window shows it (already made visible); it is isolated here by hand, since importing the
  // shared helper would add a chunk to the window's first load (check-web-size).
  const host = useRef<HTMLDivElement>(null);
  // t-6188: how the Clipboard tab names this terminal, read when it is asked (the agent's name can change while the pane stays).
  const named = useRef({ label: agent ?? label, machine: places?.machine });
  named.current = { label: agent ?? label, machine: places?.machine };
  const touch = useTouch();
  const openPluginLink = useContext(TerminalPluginLinkContext);
  const pluginLinks = !touch && openPluginLink !== undefined;
  const openLinkNow = useRef(openPluginLink);
  openLinkNow.current = openPluginLink;
  const renderer = useRef<TerminalRenderer | undefined>(undefined);
  const session = useRef<TerminalSession | undefined>(undefined);
  const sourceNow = useRef(source);
  sourceNow.current = source;
  const touchNow = useRef(touch);
  touchNow.current = touch;
  const pasteId = useRef(0);
  const pendingPaste = useRef<PendingPaste | undefined>(undefined);
  const [pasteQuestion, setPasteQuestion] = useState<PendingPaste | undefined>(undefined);
  const decidePaste = (paste: boolean, id?: number) => {
    const pending = pendingPaste.current;
    if (!pending || (id !== undefined && pending.id !== id)) return;
    pendingPaste.current = undefined;
    setPasteQuestion(undefined);
    // A reply belongs to the source and renderer that requested it, including the frame that a touch-mode change remounts.
    pending.decide(paste && renderer.current === pending.renderer && sourceNow.current === pending.source && touchNow.current === pending.touch);
  };
  // Ctrl from the key bar applies to the next key typed, then lets go (like a phone's shift key).
  const [ctrl, setCtrl] = useState(false);
  const ctrlRef = useRef(false);
  const setCtrlBoth = (v: boolean) => { ctrlRef.current = v; setCtrl(v); };
  // Scrolled up: new output is below the view, so a button takes you back. A program offered clipboard text (it needs your say-so).
  const [atBottom, setAtBottom] = useState(true);
  const [pendingCopy, setPendingCopy] = useState<{ text: string; source: TerminalSource; agent?: string }>();
  const offer = pendingCopy?.source === source ? pendingCopy : undefined;
  const share = useContext(ClipboardShare);
  const canShare = useMemo(() => !!share && !!offer && fitsClipboardText(offer.text), [share, offer]);
  const offerAgent = useRef(agent);
  offerAgent.current = agent;
  const [offerCopyFailed, setOfferCopyFailed] = useState(false);
  const offerVersion = useRef(0);
  const [finding, setFinding] = useState(false);
  const bell = useRef<number | undefined>(undefined);
  const gate = useRef(new OfferGate());
  const pendingOffer = useRef(false);
  const [link, setLink] = useState<string | undefined>(undefined);
  const [pluginHint, setPluginHint] = useState<string | undefined>();
  const [pluginNote, setPluginNote] = useState<string | undefined>();
  const [gapNote, setGapNote] = useState(false);
  const [watchNote, setWatchNote] = useState(false);
  const watchingRef = useRef(watching);
  watchingRef.current = watching;
  // ADR-0100 Amendment B: a reconnect whose replay would replace the pane's oldest lines offers to load it, with what it holds.
  const [loadNote, setLoadNote] = useState<{ given: number; own: number } | undefined>(undefined);
  // ADR-0100 Amendment B: "Load what was missed" draws the pane anew, as a first open: a new terminal and a new subscription that asks
  // for the window's own history (the node gives what it keeps).
  const [reloads, setReloads] = useState(0);
  const [drawn, setDrawn] = useState(false);
  const [slow, setSlow] = useState(false);
  const waiting = !drawn && away === undefined;
  useEffect(() => {
    setSlow(false);
    if (!waiting) return;
    const timer = window.setTimeout(() => setSlow(true), FIRST_DRAW_WAIT_MS);
    return () => window.clearTimeout(timer);
  }, [source, waiting]);
  useEffect(() => {
    if (!pluginNote) return;
    const timer = window.setTimeout(() => setPluginNote(undefined), 3_000);
    return () => window.clearTimeout(timer);
  }, [pluginNote]);
  const offerRef = (v: string | undefined) => {
    offerVersion.current++;
    pendingOffer.current = v !== undefined;
    setPendingCopy(v === undefined ? undefined : { text: v, source, agent: offerAgent.current });
    setOfferCopyFailed(false);
  };
  const [dropNote, setDropNote] = useState<DropNote | undefined>(undefined);
  // ADR-0199 (t-11708): an image pasted or dropped on an agent's pane goes to its machine, and the file's path there is typed.
  const paneImages = useContext(PaneImagesContext);
  const images = imageAgent && paneImages ? paneImages(imageAgent) : undefined;
  const image = useImagePaste(images, renderer);
  const takeImages = useRef(image.take);
  takeImages.current = image.take;
  // The phone's Send an image hands its picked files to this pane (step 2).
  const imageAgentId = imageAgent?.id;
  useEffect(() => (imageAgentId ? onGivenImages(imageAgentId, (files) => takeImages.current(files)) : undefined), [imageAgentId]);
  const imagesOn = typeof images === 'object';
  const imagesOnNow = useRef(imagesOn);
  imagesOnNow.current = imagesOn;
  useEffect(() => {
    const el = host.current;
    // A browser hands the page the dropped files themselves; the desktop app hands their paths to `__agoraDrop` instead (below).
    if (!el || images === undefined || inDesktopApp()) return;
    const files = (e: DragEvent) => !!e.dataTransfer && Array.from(e.dataTransfer.types).includes('Files');
    const over = (e: DragEvent) => { if (!files(e)) return; e.preventDefault(); if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy'; };
    const drop = (e: DragEvent) => { if (!files(e)) return; e.preventDefault(); takeImages.current(droppedFiles(e.dataTransfer)); };
    el.addEventListener('dragover', over);
    el.addEventListener('drop', drop);
    return () => { el.removeEventListener('dragover', over); el.removeEventListener('drop', drop); };
  }, [images === undefined, source, touch]); // eslint-disable-line react-hooks/exhaustive-deps -- only whether it takes images
  // t-3728: the session's hold of keys its machine refused for want of the owner's OK (TypingBar.tsx shows it).
  const [typing, setTyping] = useState<TerminalSession['typing']>(undefined);
  // F518222: what was typed and never answered (TypingLost.tsx shows it).
  const [lost, setLost] = useState<TerminalSession['lost']>(undefined);
  // Chosen each time the line shows or changes, so it does not jump while it is read.
  const lostState = useTypingLost(lost);
  const lostLow = useMemo(() => lostState !== 'none' && !!renderer.current?.cursorHigh?.(), [lostState]);
  const asking = useSyncExternalStore(typing ? typing.subscribe : noChange, () => !!typing?.state().holding);
  useEffect(() => {
    const el = host.current;
    if (!el || dropMachine === undefined) return;
    let timer: number | undefined;
    const off = registerDropPane(el, {
      machine: dropMachine,
      take: (text) => { const r = renderer.current; if (!r) return; r.paste(text); r.focus(); },
      ...(imagesOn ? { takeImages: (files: File[], refused: readonly DropRefusal[]) => takeImages.current(files, refused) } : {}),
      note: (n) => { setDropNote(n); window.clearTimeout(timer); timer = window.setTimeout(() => setDropNote(undefined), DROP_NOTE_MS); },
    });
    return () => { off(); window.clearTimeout(timer); setDropNote(undefined); };
  }, [dropMachine, source, touch, imagesOn]);

  useEffect(() => {
    const el = host.current;
    if (!el) return;
    // A new renderer starts empty until its source's snapshot (t-10820: what an away machine's terminal says meanwhile).
    setDrawn(false);
    const pluginMount = pluginLinks ? {
      state: pluginStore.state,
      show: (target: TerminalPluginLink | undefined) => {
        if (renderer.current === r) setPluginHint(target ? t('plugin-link-open', { name: target.pluginName, label: target.label }) : undefined);
      },
      open: (target: TerminalPluginLink) => {
        if (renderer.current !== r || sourceNow.current !== source || touchNow.current) return;
        const failure = openLinkNow.current?.(target);
        setPluginNote(failure ? t(`plugin-link-${failure}`) : undefined);
      },
    } : undefined;
    // A renderer change or a new display scale can change the cell without resizing the pane.
    let fitFrame: number | undefined;
    const fitNextFrame = () => {
      if (fitFrame !== undefined) return;
      fitFrame = requestAnimationFrame(() => { fitFrame = undefined; sizing.viewportChanged(); });
    };
    const r: TerminalRenderer = new XtermRenderer(pluginMount, fitNextFrame);
    renderer.current = r;
    r.onPasteConfirm((text, decide) => {
      if (renderer.current !== r || sourceNow.current !== source || touchNow.current !== touch || pendingPaste.current) { decide(false); return; }
      const question = { id: ++pasteId.current, text, renderer: r, source, touch, decide };
      pendingPaste.current = question;
      setPasteQuestion(question);
    });
    r.onImagePaste?.((files, refused) => { if (renderer.current === r && sourceNow.current === source) takeImages.current(files, refused); },
      () => imagesOnNow.current && renderer.current === r && sourceNow.current === source);
    r.setPrefs(terminalPrefs());
    r.mount(el);
    r.onScrollState(setAtBottom);
    r.onClipboardOffer((text) => {
      if (renderer.current === r && sourceNow.current === source && touchNow.current === touch &&
          gate.current.accept(Date.now(), pendingOffer.current)) offerRef(text);
    });
    r.onLinkHover(setLink);
    r.onFindRequest(() => setFinding(true));
    // t-5511: the terminal's own right-click menu. Paste goes through the same cleaning and line-break question as any paste, and reads
    // the clipboard only on its press (the browser may ask first); where it cannot be read, Paste is not offered.
    r.onMenuRequest((x, y, selected, opener) => {
      if (renderer.current !== r) return;
      const mine = () => renderer.current === r && sourceNow.current === source && touchNow.current === touch;
      openContextMenu(t('terminal-menu'), [
        { label: t('ctx-copy'), disabled: !selected, run: () => { r.copySelection(); r.focus(); } },
        ...(typeof navigator.clipboard?.readText === 'function' ? [{ label: t('ctx-paste'), run: () => {
          const pressed = document.activeElement;
          void navigator.clipboard.readText().then((text) => { if (text && mine()) { r.paste(text); r.focus(); } },
            () => { if (mine()) pasteRefused.back(touch ? 'touch' : 'terminal', el, pressed, () => r.focus()); });
        } }] : []),
        { label: t('ctx-select-all'), run: () => { r.selectAll(); r.focus(); } },
        { label: t('ctx-find'), divider: true, run: () => setFinding(true) },
      ], x, y, opener);
    });
    // The bell is a brief ring round the terminal (and nothing else: no sound, no title change).
    r.onBell(() => {
      el.dataset.bell = '';
      window.clearTimeout(bell.current);
      bell.current = window.setTimeout(() => delete el.dataset.bell, 300);
    });
    // The window reports what fits it; the terminal is shown at the size the node reports, which is the smallest of the windows
    // watching it (sizing.ts). The element says which, for a bigger window's edge and for tests.
    let s: TerminalSession | undefined;
    const sizing = new TerminalSizing({
      measure: () => r.measure(),
      show: (z) => {
        r.resize(z.cols, z.rows);
        el.dataset.cols = String(z.cols);
        el.dataset.rows = String(z.rows);
        el.toggleAttribute('data-smaller', sizing.smaller());
      },
      report: (z) => {
        s?.resize(z.cols, z.rows);
        el.toggleAttribute('data-smaller', sizing.smaller());
      },
    });
    let gapTimer: number | undefined;
    const ordered = snapshotAfterSize((e) => {
      if (e.type === 'data') r.write(e.bytes, e.done);
      else if (e.type === 'snapshot') {
        setDrawn(true);
        // ADR-0100 Amendment B, option (c): after a reconnect of the window's own connection the node's replay comes with the screen. It
        // rebuilds the pane when it holds at least as many lines as the pane's own scrollback (nothing is lost), and is offered
        // otherwise: the pane keeps its lines and shows the reconnect, and "Load what was missed" reloads the pane from the node. No
        // line is dropped without the person's click. A first open's history (not a reconnect) fills a new, empty pane.
        window.clearTimeout(gapTimer);
        if (e.reconnected && e.history) {
          const own = r.historyLines();
          const given = s?.historyGiven?.() ?? { lines: 0, capped: false };
          // Nothing missed: the replay ends with the lines the pane's scrollback already ends with (the program wrote nothing that
          // scrolled while the window was away). The screen is repainted and nothing is offered (t-8862 fix: else every pane of a
          // window offered after a hub restart).
          const tail = replayTail(e.history, 3);
          const same = tail.length > 0 && tail.join('\n') === r.historyTail(tail.length).join('\n');
          if (same && given.lines < own) {
            // As a plain reconnect: the line where it can be written, the note where it cannot (the alternate screen).
            const line = reconnectLine(e.bytes, t('terminal-reconnected'));
            r.reset(e.bytes, line);
            setGapNote(!line);
            if (!line) gapTimer = window.setTimeout(() => setGapNote(false), 6000);
            setLoadNote(undefined);
          } else if (given.lines >= own) {
            r.rebuild(e.bytes, e.history);
            // The cap line goes last, above the live prompt: written before the screen, the screen's own clear would erase it.
            if (given.capped) r.write(historyCapLine(t('terminal-history-may-be-missing')));
            setGapNote(false);
            setLoadNote(undefined);
          } else {
            // The pane's own lines stay; its load note says "Reconnected", so no gap note beside it.
            r.reset(e.bytes, reconnectLine(e.bytes, t('terminal-reconnected')));
            setGapNote(false);
            setLoadNote({ given: given.lines, own });
          }
        } else if (e.reconnected) {
          const line = reconnectLine(e.bytes, t('terminal-reconnected'));
          setGapNote(!line);
          if (!line) gapTimer = window.setTimeout(() => setGapNote(false), 6000);
          r.reset(e.bytes, line);
        } else {
          setGapNote(false);
          r.reset(e.bytes, e.history);
        }
      }
      else if (e.type === 'resize') sizing.resized({ cols: e.cols, rows: e.rows });
    });
    // A new renderer has no history of its own: it asks for as much as it keeps (ADR-0100; the node caps it at what it keeps).
    s = source.connect(ordered.push, { historyLines: terminalPrefs().scrollback });
    const live = s;
    session.current = live;
    setTyping(live.typing);
    setLost(live.lost);
    const unregisterClipboard = registerClipboardTarget(el, (text, refused) => {
      const current = () => renderer.current === r && sourceNow.current === source && touchNow.current === touch && session.current === live;
      const send = live.pasteShared;
      if (!current() || !send || live.typing?.state().holding || pendingPaste.current) return false;
      r.paste(text, (data) => {
        if (!current()) { refused(); return; }
        void send(inputBytes(data)).then((accepted) => { if (!accepted) refused(); });
      });
      return true;
    }, { get label() { return named.current.label; }, get machine() { return named.current.machine; }, kind: 'terminal' });
    r.onInput((d, binary) => {
      if (binary) { live.sendInput(binaryBytes(d)); return; }
      // The terminal answering the program (focus, cursor position, device attributes): not the person typing (t-679).
      if (isTerminalReply(d)) { live.sendInput(inputBytes(d), { automatic: true }); return; }
      // Escape while keys wait for the owner's OK is Not now: they are dropped, and Escape itself is not typed (t-3728). While the OK is
      // being given it does nothing (the hold ignores a drop then): what Allow is sending is not taken back under it.
      if (d === '\x1b' && live.typing?.state().holding) { live.typing.drop(); return; }
      if (ctrlRef.current) { ctrlRef.current = false; setCtrl(false); d = withCtrl(d); }
      // A mouse report (a click or the wheel in a program that reads the mouse) is not typing.
      if (watchingRef.current && !d.startsWith('\x1b[<') && !d.startsWith('\x1b[M')) setWatchNote(true);
      live.sendInput(inputBytes(d));
    });
    sizing.viewportChanged();
    const observer = new ResizeObserver(() => { if (fitFrame === undefined) sizing.viewportChanged(); });
    observer.observe(el);
    const onSize = () => { r.setFontSize(terminalSize()); sizing.viewportChanged(); };
    window.addEventListener('agora-terminal-size', onSize);
    // A theme can change the terminal's font: the renderer has repainted by now (it listens first), so measure again.
    window.addEventListener('agora-theme', onSize);
    // Watch the current resolution again after every move. Some browsers only send a window resize.
    let scale = window.devicePixelRatio;
    const resolution = () => window.matchMedia?.(`(resolution: ${scale}dppx)`);
    let screen = resolution();
    const onScale = () => {
      if (scale === window.devicePixelRatio) return;
      scale = window.devicePixelRatio;
      screen?.removeEventListener('change', onScale);
      screen = resolution();
      screen?.addEventListener('change', onScale);
      fitNextFrame();
    };
    screen?.addEventListener('change', onScale);
    window.addEventListener('resize', onScale);
    const onPrefs = () => { r.setPrefs(terminalPrefs()); fitNextFrame(); };
    window.addEventListener('agora-terminal-prefs', onPrefs);
    return () => {
      window.removeEventListener('agora-terminal-prefs', onPrefs);
      screen?.removeEventListener('change', onScale);
      window.removeEventListener('resize', onScale);
      if (fitFrame !== undefined) cancelAnimationFrame(fitFrame);
      window.clearTimeout(bell.current);
      window.clearTimeout(gapTimer);
      setGapNote(false);
      setLoadNote(undefined);
      delete el.dataset.bell;
      window.removeEventListener('agora-terminal-size', onSize);
      window.removeEventListener('agora-theme', onSize);
      observer.disconnect();
      unregisterClipboard();
      live.close();
      ordered.dispose();
      if (pendingPaste.current?.renderer === r) decidePaste(false);
      r.dispose();
      renderer.current = undefined;
      session.current = undefined;
      setTyping(undefined);
      setLost(undefined);
      ctrlRef.current = false; setCtrl(false);
      setAtBottom(true); offerRef(undefined); setFinding(false); setLink(undefined); setPluginHint(undefined); setPluginNote(undefined);
    };
  // The translated ARIA label can change without disposing the renderer or reconnecting the terminal. A change of touch screen (a
  // tablet's keyboard attached) moves the terminal into or out of the key bar's frame, so it is mounted again.
  }, [source, touch, pluginLinks, reloads]);

  const closeFind = () => { setFinding(false); renderer.current?.clearFind(); renderer.current?.focus(); };
  const copyOffer = () => {
    if (offer === undefined) return;
    const version = offerVersion.current;
    setOfferCopyFailed(false);
    // The card is beside the terminal's own area, not in it: the copy is named after this terminal in the Clipboard tab (t-6197).
    void writeClipboardText(offer.text, { from: { source: named.current.label, machine: named.current.machine } }).then(() => {
      if (offerVersion.current !== version) return;
      offerRef(undefined);
      renderer.current?.focus();
    }, () => { if (offerVersion.current === version) setOfferCopyFailed(true); });
  };
  const lostLine = <TypingLost gate={lost} asking={asking} onClosed={() => renderer.current?.focus()} />;
  const view = (
    <div className="terminal-frame">
      <div ref={host} className="terminal-host" role="region" aria-label={label} title={!link ? pluginHint : undefined} dir="ltr" />
      {!drawn && away !== undefined && <p role="status" className="terminal-away" data-terminal-away="">{t('terminal-past-away', { name: `\u2068${away}\u2069` })}</p>}
      {!drawn && away === undefined && slow && places?.machine && <p role="status" className="terminal-away" data-terminal-away="">{t('last-reply-timeout')}</p>}
      <TypingBar gate={typing} agent={agent} places={places} onAnswered={() => renderer.current?.focus()} />
      {!lostLow && lostLine}
      {finding && <FindBar find={(q, back) => renderer.current?.find(q, back) ?? false} onClose={closeFind} />}
      {pasteQuestion && pasteQuestion.source === source && pasteQuestion.touch === touch && <PasteConfirm key={pasteQuestion.id}
        lines={pasteLines(pasteQuestion.text)} onPaste={() => decidePaste(true, pasteQuestion.id)} onCancel={() => decidePaste(false, pasteQuestion.id)}
        onClose={() => {
          // A dismissed question returns typing to its terminal, unless a newer question or a different terminal owns focus now.
          if (!pendingPaste.current && renderer.current === pasteQuestion.renderer && sourceNow.current === pasteQuestion.source && touchNow.current === pasteQuestion.touch) pasteQuestion.renderer.focus();
        }} />}
      <TerminalFloat first={lostLow && lostLine} atBottom={atBottom} onJump={() => renderer.current?.scrollToBottom()} link={link ?? pluginHint} offer={offer?.text}
        onShare={canShare && offer ? () => {
          if (sourceNow.current === offer.source) share?.({ text: offer.text, source: offer.agent ? { agent: offer.agent } : undefined });
        } : undefined}
        onCopy={copyOffer} offerCopyFailed={offerCopyFailed}
        onIgnore={() => { offerRef(undefined); renderer.current?.focus(); }} note={image.note ?? pluginNote ?? (dropNote && t(dropNoteKey(dropNote))) ?? (gapNote ? t('terminal-reconnected') : undefined) ?? (watchNote && watching ? t('terminal-watch-only') : undefined)}
        load={loadNote ? { given: loadNote.given, own: loadNote.own, text: t('terminal-load-missed', { given: loadNote.given, own: loadNote.own }) }
          : undefined}
        onLoad={() => {
          // The person asked: the pane's own older lines are replaced by what the node keeps (ADR-0100 Amendment B).
          setLoadNote(undefined);
          setReloads((n) => n + 1);
        }} />
    </div>
  );
  if (!touch) return view;
  const press = (k: BarKey) => {
    const bytes = keyBytes(k, { ctrl: ctrlRef.current, appCursor: renderer.current?.applicationCursor() });
    setCtrlBoth(false);
    // Touch Esc means Not now just as a physical Esc in the terminal does. The hold ignores a drop during Allow.
    const live = session.current;
    if (k === 'esc' && live?.typing?.state().holding) { live.typing.drop(); return; }
    if (watchingRef.current) setWatchNote(true);
    live?.sendInput(inputBytes(bytes));
  };
  // Paste reads the clipboard only when the user presses it (the browser may ask first); where it cannot, the button is not shown and
  // the touch keyboard's own paste still works in the terminal.
  const canPaste = typeof navigator !== 'undefined' && !!navigator.clipboard?.readText;
  const paste = () => {
    setCtrlBoth(false);
    const r = renderer.current;
    const el = host.current;
    if (!r || !el) return;
    const pressed = document.activeElement;
    void navigator.clipboard.readText().then((text) => { if (text && renderer.current === r && sourceNow.current === source && touchNow.current === touch) r.paste(text); },
      () => { if (renderer.current === r) pasteRefused.back('touch', el, pressed, () => r.focus()); });
  };
  return (
    <div className="terminal-touch">
      {view}
      <KeyBar ctrl={ctrl} onKey={press} onCtrl={() => setCtrlBoth(!ctrlRef.current)} onPaste={canPaste ? paste : undefined} />
    </div>
  );
}
