// The shell's only screen (ADR-0048): choose a hub, confirm its certificate's fingerprint once, then open the hub's page. All text is
// in the locale tables below until the shell reads locales/{en,tr}/desktop.ftl at build time.
const T = {
  en: {
    title: 'Connect to a hub',
    intro: 'Enter the address of your hub and paste its CA certificate (the file ca.pem in the hub folder). The app will trust this certificate and nothing else for this hub.',
    address: 'Hub address', ca: 'CA certificate',
    confirm: 'Check that this fingerprint matches the one printed by “agora hub fingerprint” on the hub, then connect.',
    connect: 'Connect', failed: 'Could not connect. Check the address and the certificate.', badca: 'That is not a certificate.',
    unreachable: 'The hub did not answer. Check the address and that the hub is running.',
    untrusted: 'The hub at this address is not signed by this certificate. Check that you pasted the CA of this hub.',
    asked: '“agora desktop” filled this in for the hub on this machine. Check the fingerprint against the one it printed, then connect.',
    askedca: '“agora desktop” named a certificate file that is not a certificate (or is larger than 64 KB). Paste the hub’s ca.pem here.',
    askedother: '“agora desktop” asked for another hub: {hub}. The address and certificate above are the hub this app connected to before.',
    useother: 'Use {hub} instead',
    askedca2: '“agora desktop” asked for this hub with another certificate. The certificate above is the one this app trusted before.',
    useca: 'Use this certificate instead',
    edit: 'Edit', cut: 'Cut', copy: 'Copy', paste: 'Paste', selectAll: 'Select all',
  },
  tr: {
    title: 'Bir hub’a bağlan',
    intro: 'Hub adresini girin ve CA sertifikasını (hub klasöründeki ca.pem dosyası) yapıştırın. Uygulama bu hub için yalnızca bu sertifikaya güvenir.',
    address: 'Hub adresi', ca: 'CA sertifikası',
    confirm: 'Bu parmak izinin hub’da “agora hub fingerprint” ile yazdırılanla aynı olduğunu kontrol edin, sonra bağlanın.',
    connect: 'Bağlan', failed: 'Bağlanılamadı. Adresi ve sertifikayı kontrol edin.', badca: 'Bu bir sertifika değil.',
    unreachable: 'Hub yanıt vermedi. Adresi ve hub’ın çalıştığını kontrol edin.',
    untrusted: 'Bu adresteki hub bu sertifikayla imzalanmamış. Bu hub’ın CA sertifikasını yapıştırdığınızı kontrol edin.',
    asked: '“agora desktop” bunu bu makinedeki hub için doldurdu. Parmak izini onun yazdırdığıyla karşılaştırın, sonra bağlanın.',
    askedca: '“agora desktop” sertifika olmayan (ya da 64 KB’tan büyük) bir sertifika dosyası verdi. Hub’ın ca.pem dosyasını buraya yapıştırın.',
    askedother: '“agora desktop” başka bir hub istedi: {hub}. Yukarıdaki adres ve sertifika, bu uygulamanın daha önce bağlandığı hub’ın.',
    useother: 'Bunun yerine {hub} hub’ını kullan',
    askedca2: '“agora desktop” bu hub’ı başka bir sertifikayla istedi. Yukarıdaki sertifika, bu uygulamanın daha önce güvendiği sertifika.',
    useca: 'Bunun yerine bu sertifikayı kullan',
    edit: 'Düzenle', cut: 'Kes', copy: 'Kopyala', paste: 'Yapıştır', selectAll: 'Tümünü seç',
  },
};
const t = T[(navigator.language || 'en').toLowerCase().startsWith('tr') ? 'tr' : 'en'];
for (const el of document.querySelectorAll('[data-t]')) el.textContent = t[el.dataset.t];

const { invoke } = window.__TAURI__.core;
// The shell's notification for waiting approvals speaks the system's language (ADR-0048 decision 5).
invoke('use_locale', { tag: navigator.language || 'en' }).catch(() => {});
const $ = (id) => document.getElementById(id);
const fail = (msg) => { $('error').textContent = msg; $('error').hidden = false; };
// The shell's `connect` answers with a stable code; anything else is the general message.
const reason = (e) => t[e === 'unreachable' || e === 'untrusted' ? e : 'failed'];

// `cause` says which caller connects (`submit`, `saved`): the shell writes it to its connect log with its process id (t-4542).
async function open(hub, ca, port, cause) {
  const url = await invoke('connect', { hub, caPem: ca, port, cause });
  window.location.href = url;
}

// What the user has typed so far decides whether the fingerprint is shown; it is shown before anything connects.
let shown = false;
async function showPrint() {
  try {
    $('print').textContent = await invoke('ca_fingerprint', { caPem: $('ca').value });
    $('print').hidden = $('confirm').hidden = false;
    $('error').hidden = true;
  } catch { $('print').hidden = $('confirm').hidden = true; }
}
$('ca').addEventListener('input', showPrint);

$('form').addEventListener('submit', async (e) => {
  e.preventDefault();
  shown = !$('print').hidden;
  if (!shown) return fail(t.badca);
  try { await open($('hub').value.trim(), $('ca').value, null, 'submit'); } catch (err) { fail(reason(err)); }
});

// What `agora desktop` asked for (ADR-0048 Amendment F): `--hub` and `--ca` on the app's command line, or nothing.
const askedFor = invoke('asked').catch(() => null);
const note = (text) => { $('note').textContent = text; $('note').hidden = false; };

// Fills the form in with what `agora desktop` asked for: the person checks the fingerprint and connects. Nothing connects here.
async function fillAsked(a) {
  $('hub').value = a.hub;
  $('ca').value = a.ca_pem || '';
  if (a.ca_pem) { await showPrint(); note(t.asked); }
  else { $('print').hidden = $('confirm').hidden = true; note(t.askedca); }
}

// A hub chosen before opens again without asking (what `agora desktop` asked for never replaces it by itself). If it cannot be reached
// now, the form is filled in with it (fingerprint shown, so Connect works) and says why. Below the error, apart from the form (its
// fingerprint is the saved hub's), a line names the other hub `agora desktop` asked for, with a button that fills that one in. Another
// hub is another address or another certificate (agent-191, 2026-12-08): after a CA change the same address comes with a new CA, and
// the line says so; two texts of one certificate are one (compared by fingerprint).
// With no hub chosen, the form is filled in with what `agora desktop` asked for.
// Nothing here submits the form: only Connect (or Enter in a field) does, and the only `connect` without it is the saved hub's own.
invoke('saved').then(async (s) => {
  const a = await askedFor;
  if (s) return open(s.hub, s.ca_pem, s.port, 'saved').catch(async (err) => {
    $('hub').value = s.hub; $('ca').value = s.ca_pem;
    await showPrint();
    fail(reason(err));
    if (!a) return;
    const print = (pem) => (pem ? invoke('ca_fingerprint', { caPem: pem }).catch(() => null) : Promise.resolve(null));
    const sameHub = a.hub === s.hub;
    if (sameHub && (!a.ca_pem || (await print(a.ca_pem)) === (await print(s.ca_pem)))) return;
    // The hub as given: a function's result is never read as a replacement pattern (`$'`, `$&`), a string's is (F2041).
    $('other').textContent = sameHub ? t.askedca2 : t.askedother.replace('{hub}', () => a.hub);
    $('use-other').textContent = sameHub ? t.useca : t.useother.replace('{hub}', () => a.hub);
    $('other').hidden = $('use-other').hidden = false;
    $('use-other').addEventListener('click', async () => {
      $('other').hidden = $('use-other').hidden = $('error').hidden = true;
      await fillAsked(a);
    }, { once: true });
  });
  if (a) await fillAsked(a);
});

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
