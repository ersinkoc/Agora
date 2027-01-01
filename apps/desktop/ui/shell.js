// The shell's only screen (ADR-0048): choose a hub, confirm its certificate's fingerprint once, then open the hub's page. Its words
// come from the app (`connect_words`, `locales/<lang>/desktop.ftl`, t-11056) and its look from the window's design tokens
// (apps/web/src/design/tokens.css, shell.css).
const { invoke } = window.__TAURI__.core;
// The shell's notification for waiting approvals speaks the system's language (ADR-0048 decision 5).
invoke('use_locale', { tag: navigator.language || 'en' }).catch(() => {});
const $ = (id) => document.getElementById(id);

// What `agora desktop` asked for (ADR-0048 Amendment F): `--hub` and `--ca` on the app's command line, or nothing. The two words
// that name another Agora are rendered with it, so the screen asks for the words once it knows whether there is one to name.
const askedFor = invoke('asked').catch(() => null);
// The words ride in with the language tag (`connect_words`). If the command fails, the English words below stand in, so the screen
// is never blank and its listeners always wire (agent-272's read of t-11056); `enWords` mirrors `locales/en/desktop.ftl`.
const EN = {
  title: 'Connect to your Agora',
  intro: "Enter your Agora's address and get its certificate.",
  address: "Your Agora's address",
  ca: 'CA certificate',
  discover: 'Get it from this address',
  discovering: "Reading your Agora's certificate…",
  caHelp: "Get it from the address above, or run agora hub ca on the machine your Agora runs on and paste what it prints. agora hub ca path says where the file is.",
  compareFetched: 'Compare it with the certificate fingerprint “agora hub fingerprint” prints on the machine your Agora runs on.',
  confirmFetched: 'The fingerprints match',
  certificateChanged: 'This certificate differs from the one already shown or saved for this address. Compare the new fingerprint before connecting.',
  addressError: "Enter your Agora's address with its port, for example hub.example.com:7443.",
  certificateUnavailable: 'This address did not provide a usable certificate. Check the address or paste the certificate from the machine your Agora runs on.',
  confirm: 'Check that this certificate fingerprint matches the one “agora hub fingerprint” prints on the machine your Agora runs on, then connect.',
  connect: 'Connect',
  failed: 'Could not connect. Check the address and the certificate.',
  badca: "Get or paste the certificate for this address, and check its fingerprint before you connect.",
  unreachable: 'Your Agora did not answer. Check the address and that it is running.',
  keptOff: 'macOS kept this app off your local network. If your Agora is running, turn this app on in System Settings > Privacy & Security > Local Network, then try again.',
  untrusted: "The connection could not be verified. Check the address, and compare the certificate fingerprint with the one agora hub fingerprint prints on the machine your Agora runs on.",
  asked: '“agora desktop” filled this in for your Agora on this machine. Check the fingerprint against the one it printed, then connect.',
  askedca: "The certificate file “agora desktop” named could not be read as a certificate of at most 64 KB. Paste your Agora's ca.pem here.",
  askedca2: '“agora desktop” asked for this Agora with another certificate. The certificate above is the one this app trusted before.',
  useca: 'Use this certificate instead',
  busyFallback: "Your Agora's usual local address is busy, so the app opened it on another one for this run. It will ask you to sign in again.",
  cancel: 'Cancel',
  edit: 'Edit',
  cut: 'Cut',
  copy: 'Copy',
  paste: 'Paste',
  selectAll: 'Select all',
  askedother: '“agora desktop” asked for another Agora: {hub}. The address and certificate above are the Agora this app connected to before.',
  useother: 'Use {hub} instead',
};
const enWords = (hub) => {
  const words = { ...EN };
  if (hub) {
    // A function, not a string: a hub name holding `$&` or `$\u2019` must not expand (F2041).
    words.askedother = EN.askedother.replace('{hub}', () => hub);
    words.useother = EN.useother.replace('{hub}', () => hub);
  }
  return words;
};
const words = askedFor.then((a) =>
  invoke('connect_words', { hub: a ? a.hub : null })
    .then((reply) => reply?.words ? { tag: reply.tag || 'en', map: reply.words } : { tag: 'en', map: enWords(a ? a.hub : null) })
    .catch(() => ({ tag: 'en', map: enWords(a ? a.hub : null) })),
);

(async () => {
  const { tag, map: t } = await words;
  document.documentElement.lang = tag;
  for (const el of document.querySelectorAll('[data-t]')) el.textContent = t[el.dataset.t];

  const fail = (msg) => { $('error').textContent = msg; $('error').hidden = false; };
  const note = (text) => { $('note').textContent = text; $('note').hidden = false; };
  // The shell's `connect` answers with a stable code; anything else is the general message.
  const reason = (e) => t[e === 'kept-off' ? 'keptOff' : e === 'unreachable' || e === 'untrusted' ? e : 'failed'];

  // `cause` says which caller connects (`submit`, `saved`, `cancel`): the shell writes it to its connect log with its process id
  // (t-4542). Nothing connects here by itself.
  async function open(hub, ca, port, cause) {
    return invoke('connect', { hub, caPem: ca, port, cause });
  }

  let revision = 0;
  let fetching = false;
  let connecting = false;
  let loadingSaved = true;
  let savedHub;
  let fetched;
  let shownPem;
  // The hub's page, held back after a busy-port fallback (t-11056): the saved hub's usual local address can be held by another
  // program, and the tunnel then opens on another port for this run — another origin, so the page's storage does not carry over and
  // the hub asks for a new sign-in. Instead of jumping there unexplained, the screen fills the form in with the saved hub, says so,
  // and Connect opens the page that is already open.
  let pendingPage;

  function updateControls() {
    $('discover').disabled = loadingSaved || fetching || connecting || !$('hub').value.trim();
    $('discover-status').hidden = !fetching;
    // While the saved hub is still being connected (up to 20 s) a second connect would race it: whichever ended last would be the
    // tunnel and the saved hub, under the other one's page (F517451).
    $('go').disabled = loadingSaved || fetching || connecting || Boolean(fetched && (!shownPem || !$('fingerprint-confirmed').checked));
    // A way back (t-11056): with a saved hub, a form that is not it — the hub `agora desktop` asked for, or an edit — can be undone.
    // In the busy-port note the form already is the saved hub: Connect opens the page that is open, and there is nothing to undo.
    $('cancel').hidden = !savedHub || loadingSaved || fetching || connecting ||
      ($('hub').value === savedHub.hub && $('ca').value === savedHub.ca_pem);
  }

  function displayFingerprint(fingerprint, pem) {
    shownPem = fingerprint ? pem : undefined;
    const bytes = fingerprint?.match(/[^:]+:?/g) ?? [];
    $('print-value').replaceChildren(...bytes.map((byte) => {
      const span = document.createElement('span');
      span.textContent = byte;
      return span;
    }));
    $('print').hidden = !fingerprint;
    $('confirm').textContent = fetched ? t.compareFetched : t.confirm;
    $('confirm').hidden = !fingerprint;
  }

  function clearFetched(clearPem) {
    if (fetched && clearPem) $('ca').value = '';
    fetched = undefined;
    $('fingerprint-confirmed').checked = false;
    $('confirm-fetched').hidden = $('certificate-changed').hidden = true;
  }

  async function showPrint() {
    const request = ++revision;
    const pem = $('ca').value;
    displayFingerprint();
    if (!pem) return;
    try {
      const fingerprint = await invoke('ca_fingerprint', { caPem: pem });
      if (request !== revision || pem !== $('ca').value) return;
      if (fetched && fingerprint !== fetched.fingerprint) clearFetched(false);
      displayFingerprint(fingerprint, pem);
      updateControls();
    } catch { /* The empty fingerprint keeps the form unconfirmed. */ }
  }

  // The held page belonged to the form as it was; an edit or another certificate leaves it.
  function dropPendingPage() {
    if (!pendingPage) return;
    pendingPage = undefined;
    $('note').hidden = true;
  }

  // The saved hub's own port, so the page keeps its origin, where its sign-in and device key are (F517450); null for another hub or
  // another certificate, which gets an origin of its own. Two texts of one certificate are one (compared by fingerprint).
  async function savedPort(address, pem) {
    if (savedHub?.hub !== address) return null;
    const print = (caPem) => invoke('ca_fingerprint', { caPem });
    try { return (await print(savedHub.ca_pem)) === (await print(pem)) ? savedHub.port : null; } catch { return null; }
  }

  function edited(clearPem) {
    fetching = false;
    dropPendingPage();
    if (clearPem) clearFetched(true);
    else $('fingerprint-confirmed').checked = false;
    $('error').hidden = true;
    updateControls();
    void showPrint();
  }

  // Where the tunnel's page goes: straight there, except when the saved hub's port fell back — then the screen says so and waits.
  function arrived(url, port) {
    if (!port || new URL(url).port === String(port)) {
      window.location.href = url;
      return;
    }
    pendingPage = url;
    $('error').hidden = true;
    if (savedHub) {
      $('hub').value = savedHub.hub;
      $('ca').value = savedHub.ca_pem;
      void showPrint();
    }
    note(t.busyFallback);
    updateControls();
  }

  $('ca').addEventListener('input', () => edited(false));
  $('hub').addEventListener('input', () => edited(true));
  $('fingerprint-confirmed').addEventListener('change', updateControls);
  $('discover').addEventListener('click', async () => {
    if ($('discover').disabled) return;
    const address = $('hub').value.trim();
    const request = ++revision;
    const previous = fetched?.fingerprint;
    dropPendingPage();
    fetching = true;
    $('fingerprint-confirmed').checked = false;
    $('error').hidden = true;
    updateControls();
    try {
      const result = await invoke('discover_hub_certificate', { hub: address });
      const savedFingerprint = savedHub?.hub.trim().toLowerCase() === address.toLowerCase()
        ? await invoke('ca_fingerprint', { caPem: savedHub.ca_pem }).catch(() => undefined)
        : undefined;
      if (request !== revision || address !== $('hub').value.trim()) return;
      fetched = { address, fingerprint: result.fingerprint };
      $('ca').value = result.ca_pem;
      $('certificate-changed').hidden = ![previous, savedFingerprint].some((value) => value && value !== result.fingerprint);
      $('confirm-fetched').hidden = false;
      displayFingerprint(result.fingerprint, result.ca_pem);
    } catch (error) {
      if (request === revision) fail(t[error === 'address' ? 'addressError' : error === 'unreachable' ? 'unreachable' : error === 'kept-off' ? 'keptOff' : 'certificateUnavailable']);
    } finally {
      if (request === revision) {
        fetching = false;
        updateControls();
      }
    }
  });

  $('form').addEventListener('submit', async (e) => {
    e.preventDefault();
    if ($('go').disabled) return;
    if (pendingPage) {
      const page = pendingPage;
      pendingPage = undefined;
      window.location.href = page;
      return;
    }
    const address = $('hub').value.trim();
    const pem = shownPem;
    if (!pem || pem !== $('ca').value || (fetched && fetched.address !== address)) return fail(t.badca);
    connecting = true;
    updateControls();
    try {
      const port = await savedPort(address, pem);
      arrived(await open(address, pem, port, 'submit'), port);
    }
    catch (err) { fail(reason(err)); }
    finally { connecting = false; updateControls(); }
  });

  // Back to the saved hub (t-11056): the form shows the hub this app connected to before again, and connects with it.
  $('cancel').addEventListener('click', async () => {
    if (!savedHub || loadingSaved || fetching || connecting) return;
    pendingPage = undefined;
    $('other').hidden = $('use-other').hidden = $('error').hidden = $('note').hidden = true;
    $('hub').value = savedHub.hub;
    $('ca').value = savedHub.ca_pem;
    clearFetched(false);
    await showPrint();
    connecting = true;
    updateControls();
    try { arrived(await open(savedHub.hub, savedHub.ca_pem, savedHub.port, 'cancel'), savedHub.port); }
    catch (err) { fail(reason(err)); }
    finally { connecting = false; updateControls(); }
  });

  // Fills the form in with what `agora desktop` asked for: the person checks the fingerprint and connects. Nothing connects here.
  async function fillAsked(a) {
    fetching = false;
    clearFetched(false);
    $('hub').value = a.hub;
    $('ca').value = a.ca_pem || '';
    await showPrint();
    updateControls();
    note(a.ca_pem ? t.asked : t.askedca);
  }

  updateControls();

  // A hub chosen before opens again without asking (what `agora desktop` asked for never replaces it by itself). If it cannot be
  // reached now, the form is filled in with it (fingerprint shown, so Connect works) and says why. Below the error, apart from the
  // form (its fingerprint is the saved hub's), a line names the other hub `agora desktop` asked for, with a button that fills that
  // one in, and Cancel (t-11056) undoes it. Another hub is another address or another certificate (agent-191, 2026-12-08): after a
  // CA change the same address comes with a new CA, and the line says so; two texts of one certificate are one (compared by
  // fingerprint). With no hub chosen, the form is filled in with what `agora desktop` asked for.
  // Nothing here submits the form: only Connect (or Enter in a field) does, and the only `connect` without it is the saved hub's own.
  invoke('saved').then(async (s) => {
    savedHub = s;
    const a = await askedFor;
    if (s) return open(s.hub, s.ca_pem, s.port, 'saved').then((url) => arrived(url, s.port)).catch(async (err) => {
      $('hub').value = s.hub; $('ca').value = s.ca_pem;
      await showPrint();
      fail(reason(err));
      if (!a) return;
      const print = (pem) => (pem ? invoke('ca_fingerprint', { caPem: pem }).catch(() => null) : Promise.resolve(null));
      const sameHub = a.hub === s.hub;
      if (sameHub && (!a.ca_pem || (await print(a.ca_pem)) === (await print(s.ca_pem)))) return;
      // The words arrive with the hub already in them (`connect_words`), so the name is data, never a replacement pattern (F2041).
      $('other').textContent = sameHub ? t.askedca2 : t.askedother;
      $('use-other').textContent = sameHub ? t.useca : t.useother;
      $('other').hidden = $('use-other').hidden = false;
      $('use-other').addEventListener('click', async () => {
        $('other').hidden = $('use-other').hidden = $('error').hidden = true;
        await fillAsked(a);
      }, { once: true });
    });
    if (a) await fillAsked(a);
  }).finally(() => { loadingSaved = false; updateControls(); });

  // The connection screen is shipped by itself, before there is a hub to provide the window's menu.
  let fieldMenu;
  let menuField;
  function closeFieldMenu(refocus = false) {
    if (!fieldMenu) return;
    fieldMenu.remove();
    fieldMenu = undefined;
    if (refocus) menuField.focus({ preventScroll: true });
    menuField = undefined;
  }
  function editField(field, x, y) {
    closeFieldMenu();
    menuField = field;
    const start = field.selectionStart;
    const end = field.selectionEnd;
    const original = field.value;
    const restore = () => field.setSelectionRange(start, end);
    const replaceSelection = (value) => {
      field.setRangeText(value, start, end, 'end');
      field.dispatchEvent(new Event('input', { bubbles: true }));
    };
    const exec = (command, value) => {
      try { return document.execCommand(command, false, value); } catch { return false; }
    };
    const sameField = () => document.activeElement === field && field.value === original;
    const copy = async (cut) => {
      restore();
      if (exec(cut ? 'cut' : 'copy')) return;
      if (typeof navigator.clipboard?.writeText !== 'function') return;
      try {
        await navigator.clipboard.writeText(original.slice(start, end));
        if (cut && sameField()) replaceSelection('');
      } catch { /* the system declined the clipboard write */ }
    };
    const items = [
      [t.cut, start === end, () => copy(true)],
      [t.copy, start === end, () => copy(false)],
    ];
    if (typeof navigator.clipboard?.readText === 'function') {
      items.push([t.paste, false, async () => {
        try {
          const text = await navigator.clipboard.readText();
          if (!text || !sameField()) return;
          restore();
          if (!exec('insertText', text)) replaceSelection(text);
        } catch { /* the system declined the clipboard read */ }
      }]);
    }
    items.push([t.selectAll, false, () => field.select()]);

    const menu = document.createElement('div');
    menu.className = 'field-menu';
    menu.setAttribute('role', 'menu');
    menu.setAttribute('aria-label', t.edit);
    for (const [label, disabled, run] of items) {
      const item = document.createElement('button');
      item.type = 'button';
      item.setAttribute('role', 'menuitem');
      item.textContent = label;
      item.disabled = disabled;
      item.tabIndex = -1;
      item.addEventListener('click', () => { closeFieldMenu(true); run(); });
      menu.append(item);
    }
    fieldMenu = menu;
    document.body.append(menu);
    menu.style.left = `${Math.max(0, Math.min(x, innerWidth - menu.offsetWidth))}px`;
    menu.style.top = `${Math.max(0, Math.min(y, innerHeight - menu.offsetHeight))}px`;
    menu.querySelector('button:not(:disabled)').focus();
    menu.addEventListener('keydown', (event) => {
      if (event.key === 'Escape') { event.preventDefault(); closeFieldMenu(true); return; }
      if (event.key === 'Tab') { closeFieldMenu(true); return; }
      const items = [...menu.querySelectorAll('button:not(:disabled)')];
      const current = items.indexOf(document.activeElement);
      const last = items.length - 1;
      const next = event.key === 'ArrowDown' ? (current + 1) % items.length
        : event.key === 'ArrowUp' ? (current + last) % items.length
        : event.key === 'Home' ? 0 : event.key === 'End' ? last : undefined;
      if (next !== undefined) { event.preventDefault(); items[next].focus(); }
    });
  }
  const connectionField = (target) => target === $('hub') || target === $('ca');
  document.addEventListener('pointerdown', (event) => { if (!fieldMenu?.contains(event.target)) closeFieldMenu(); });
  document.addEventListener('contextmenu', (event) => {
    event.preventDefault();
    if (connectionField(event.target)) editField(event.target, event.clientX, event.clientY);
    else closeFieldMenu();
  });
  document.addEventListener('keydown', (event) => {
    if (!connectionField(event.target) || event.altKey || event.ctrlKey || event.metaKey ||
        !(event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10'))) return;
    event.preventDefault();
    const bounds = event.target.getBoundingClientRect();
    editField(event.target, bounds.left, bounds.bottom);
  });
})();
