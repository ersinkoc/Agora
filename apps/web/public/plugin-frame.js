// The window's loader inside a plugin's sandboxed frame (ADR-0114 and its Amendment A; docs/ux/plugins.md, "The frame"). It is the
// window's own code, the one script of the frame page the hub serves (`plugin-frame.html`, under its own header policy); the plugin's
// files arrive from the window by message and run from blobs made here, inside the frame's opaque origin (a blob the window made is not
// loadable in an opaque frame).
//
// It runs only in an opaque frame inside another page, takes only the window's one `load` message, and then gives the plugin `agora`:
//   agora.read(cap)                 a Promise of the answer; rejected with an Error whose message is the code ("not-granted", …)
//   agora.watch(cap, onData, onErr) answers now and on every change; returns a function that stops it
//   agora.file(name)                a blob: address, made in the frame, of one of the plugin's own images or fonts, or undefined
//   agora.open(panel, agentId?)     (`pane.open`) a Promise: the window opened one of the plugin's panels beside its pane (Amendment B)
//   agora.focus(agentId)            (`agent.focus`) a Promise: the window brought an agent to the front
//   agora.prepare(agentId, text)    (`prompt.prepare`) a Promise: the text waits in a chat agent's box for the person to read and send
//   agora.onCommand(fn)             (`commands.add`) the one handler for the plugin's own commands the person runs: fn(commandId)
//   agora.granted, agora.plugin, agora.panel, agora.scheme
(function () {
  'use strict';
  // WebRTC is the one way out a page policy does not close in every engine (`connect-src` does not cover it, and `webrtc 'block'` is
  // not enforced everywhere): its constructors are taken away for good before anything of the plugin's runs, in this frame and in any
  // frame the plugin makes that runs this loader too. A frame the plugin makes without it has an opaque origin of its own (the
  // sandbox), so this one cannot reach into it, and no plugin script can run there (`script-src` allows no inline code, and a blob
  // made here does not load there).
  Object.getOwnPropertyNames(window).forEach(function (k) {
    if (!/^(webkit|moz)?RTC/.test(k)) return;
    try { Object.defineProperty(window, k, { value: undefined, writable: false, configurable: false, enumerable: false }); } catch (e) { /* already fixed */ }
  });
  if (self.origin !== 'null' || window.parent === window) return;
  var host = window.parent;
  // The safe-mode key (Ctrl or ⌘ + Alt + Shift + S, by the key's place; plugins/safe.ts) pressed while this frame has the keyboard: a
  // key that goes to a frame never reaches the window, so the loader tells it (t-2922). It is the first listener of all, in the capture
  // phase on this window, set before any of the plugin's code runs, and it reads the key through the getters as they were then, so a
  // plugin can neither stop nor bend it. The window acts only with the person's own key press behind it (`safeKeyFromFrame`).
  // Only a key the person pressed (`isTrusted`): an event the plugin dispatches itself is not the person's (agent-192's review).
  // `isTrusted` is the event's own property and cannot be redefined ([LegacyUnforgeable]), so it is read as it is.
  var keyGet = function (name) { return Object.getOwnPropertyDescriptor(KeyboardEvent.prototype, name).get; };
  var apply = Reflect.apply;
  var code = keyGet('code'), alt = keyGet('altKey'), shift = keyGet('shiftKey'), ctrl = keyGet('ctrlKey'), meta = keyGet('metaKey');
  addEventListener('keydown', function (e) {
    if (e.isTrusted === true && apply(code, e, []) === 'KeyS' && apply(alt, e, []) && apply(shift, e, []) && (apply(ctrl, e, []) || apply(meta, e, []))) host.postMessage({ agora: 1, type: 'safe-key' }, '*');
  }, true);
  var loaded = false;
  var next = 1;
  var pending = new Map();
  var watches = new Map();
  var files = new Map();
  var onCommand = null;
  function send(m) { m.agora = 1; host.postMessage(m, '*'); }
  function text(bytes) { return new TextDecoder().decode(bytes); }
  // An action's ids over their bounds (the window's MAX_PANEL and MAX_AGENT) are refused here with "too-long", so the window, which stops
  // a frame for an oversized message, never sees one from a plugin that uses these calls; a value that is not a string is "unavailable".
  function ask(m) {
    var id = next++;
    m.id = id;
    return new Promise(function (resolve, reject) {
      pending.set(id, { resolve: resolve, reject: function (code) { reject(new Error(code)); } });
      send(m);
    });
  }
  function refuse(code) { return Promise.reject(new Error(code)); }

  function presentation(message, options, limit) {
    if (typeof message.text !== 'string' && (message.type !== 'status' || message.text !== null)) return refuse('bad-text');
    if (message.text !== null && message.text.length > limit) return refuse('too-long');
    if (options != null && options.icon !== undefined) {
      if (typeof options.icon !== 'string') return refuse('bad-icon');
      if (options.icon.length > 32) return refuse('too-long');
      message.icon = options.icon;
    }
    if (message.type === 'status' && options != null && options.tone !== undefined) {
      if (typeof options.tone !== 'string') return refuse('bad-text');
      if (options.tone.length > 32) return refuse('too-long');
      message.tone = options.tone;
    }
    return ask(message);
  }
  var urls = new Map();
  function blobUrl(f) {
    if (!urls.has(f.name)) urls.set(f.name, URL.createObjectURL(new Blob([f.bytes], { type: f.type })));
    return urls.get(f.name);
  }
  function start(m) {
    for (var i = 0; i < m.files.length; i++) files.set(m.files[i].name, m.files[i]);
    document.documentElement.style.colorScheme = m.scheme === 'light' ? 'light' : 'dark';
    if (typeof m.lang === 'string' && /^[A-Za-z]{2,3}(-[A-Za-z0-9]{1,8})*$/.test(m.lang)) document.documentElement.lang = m.lang;
    document.documentElement.dir = m.dir === 'rtl' ? 'rtl' : 'ltr';
    m.files.forEach(function (f) {
      if (f.type !== 'text/css') return;
      var s = document.createElement('style');
      s.textContent = text(f.bytes);
      document.head.appendChild(s);
    });
    var api = {
      version: 1,
      plugin: Object.freeze({ id: m.plugin.id, name: m.plugin.name, version: m.plugin.version }),
      panel: m.panel,
      scheme: m.scheme,
      granted: Object.freeze(m.granted.slice()),
      read: function (cap) {
        var id = next++;
        return new Promise(function (resolve, reject) {
          pending.set(id, { resolve: resolve, reject: function (code) { reject(new Error(code)); } });
          send({ type: 'read', id: id, cap: cap });
        });
      },
      watch: function (cap, onData, onError) {
        var id = next++;
        watches.set(id, { data: onData, error: onError || function () {} });
        send({ type: 'watch', id: id, cap: cap });
        return function () { if (watches.delete(id)) send({ type: 'unwatch', id: id }); };
      },
      open: function (panel, agentId) {
        var agent = agentId === undefined ? null : agentId;
        if (typeof panel !== 'string' || (agent !== null && typeof agent !== 'string')) return refuse('unavailable');
        if (panel.length > 40 || (agent !== null && agent.length > 128)) return refuse('too-long');
        return ask({ type: 'open', panel: panel, agent: agent });
      },
      focus: function (agentId) {
        if (typeof agentId !== 'string') return refuse('unavailable');
        if (agentId.length > 128) return refuse('too-long');
        return ask({ type: 'focus', agent: agentId });
      },
      prepare: function (agentId, text) {
        if (typeof agentId !== 'string' || typeof text !== 'string') return refuse('unavailable');
        if (agentId.length > 128 || text.length > 4096) return refuse('too-long');
        return ask({ type: 'prepare', agent: agentId, text: text });
      },
      status: function (text, options) {
        return presentation({ type: 'status', text: text }, options, 32);
      },
      notice: function (text, options) {
        return presentation({ type: 'notice', text: text }, options, 120);
      },
      onCommand: function (fn) { onCommand = typeof fn === 'function' ? fn : null; },
      file: function (name) {
        var f = files.get(name);
        return f && /^(image|font)\//.test(f.type) ? blobUrl(f) : undefined;
      },
    };
    Object.defineProperty(window, 'agora', { value: Object.freeze(api), enumerable: true });
    var entry = files.get(m.entry);
    if (!entry) return;
    var s = document.createElement('script');
    s.src = URL.createObjectURL(new Blob([entry.bytes], { type: 'text/javascript' }));
    document.head.appendChild(s);
  }
  addEventListener('message', function (e) {
    if (e.source !== host) return;
    var m = e.data;
    if (!m || typeof m !== 'object' || m.agora !== 1) return;
    if (m.type === 'load') { if (!loaded) { loaded = true; start(m); } return; }
    if (m.type === 'result') {
      var p = pending.get(m.id);
      if (p) { pending.delete(m.id); if (m.ok) p.resolve(m.data); else p.reject(m.error); return; }
      var w = watches.get(m.id);
      if (w) { if (m.ok) w.data(m.data); else { watches.delete(m.id); w.error(new Error(m.error)); } }
      return;
    }
    if (m.type === 'update') { var u = watches.get(m.id); if (u) u.data(m.data); return; }
    if (m.type === 'command') { if (onCommand && typeof m.command === 'string') onCommand(m.command); }
  });
  send({ type: 'boot' });
})();
