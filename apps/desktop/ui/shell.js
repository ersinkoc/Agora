// The shell's only screen (ADR-0048): choose a hub, confirm its certificate's fingerprint once, then open the hub's page. All text is
// in the locale tables below until the shell reads locales/{en,tr}/desktop.ftl at build time.
const T = {
  en: {
    title: 'Connect to a hub',
    intro: 'Enter your hub address and get its certificate.',
    address: 'Hub address', ca: 'CA certificate',
    discover: 'Get it from this address',
    discovering: 'Reading the hub’s certificate…',
    caHelp: 'You can get the default hub certificate by IP address. To paste it, run agora hub ca on the hub machine or copy its ~/.agora/hub/ca.pem file.',
    compareFetched: 'Compare it with the number agora hub fingerprint shows on the hub machine.',
    confirmFetched: 'The fingerprints match',
    certificateChanged: 'This certificate differs from the one already shown or saved for this address. Compare the new fingerprint before connecting.',
    addressError: 'Enter a hub address with its port, for example hub.example.com:7443.',
    certificateUnavailable: 'This address did not provide a usable hub certificate. Check the address or paste the certificate from the hub machine.',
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
    intro: 'Hub adresini girin ve sertifikasını alın.',
    address: 'Hub adresi', ca: 'CA sertifikası',
    discover: 'Bu adresten al',
    discovering: 'Hub sertifikası okunuyor…',
    caHelp: 'Varsayılan hub sertifikasını IP adresinden alabilirsiniz. Elle yapıştırmak için hub makinesinde agora hub ca komutunu çalıştırın veya ~/.agora/hub/ca.pem dosyasını kopyalayın.',
    compareFetched: 'Bu parmak izini hub makinesinde agora hub fingerprint komutunun gösterdiği değerle karşılaştırın.',
    confirmFetched: 'Parmak izleri eşleşiyor',
    certificateChanged: 'Bu sertifika, bu adres için gösterilen veya kaydedilen sertifikadan farklı. Bağlanmadan önce yeni parmak izini karşılaştırın.',
    addressError: 'Hub adresini bağlantı noktasıyla birlikte girin. Örnek adres hub.example.com:7443.',
    certificateUnavailable: 'Bu adresten kullanılabilir bir hub sertifikası alınamadı. Adresi kontrol edin veya hub makinesinden sertifikayı yapıştırın.',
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

let revision = 0;
let fetching = false;
let connecting = false;
let loadingSaved = true;
let savedHub;
let fetched;
let shownPem;

function updateControls() {
  $('discover').disabled = loadingSaved || fetching || connecting || !$('hub').value.trim();
  $('discover-status').hidden = !fetching;
  $('go').disabled = fetching || connecting || Boolean(fetched && (!shownPem || !$('fingerprint-confirmed').checked));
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

function edited(clearPem) {
  fetching = false;
  if (clearPem) clearFetched(true);
  else $('fingerprint-confirmed').checked = false;
  $('error').hidden = true;
  updateControls();
  void showPrint();
}
$('ca').addEventListener('input', () => edited(false));
$('hub').addEventListener('input', () => edited(true));
$('fingerprint-confirmed').addEventListener('change', updateControls);
$('discover').addEventListener('click', async () => {
  if ($('discover').disabled) return;
  const address = $('hub').value.trim();
  const request = ++revision;
  const previous = fetched?.fingerprint;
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
    if (request === revision) fail(t[error === 'address' ? 'addressError' : error === 'unreachable' ? 'unreachable' : 'certificateUnavailable']);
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
  const address = $('hub').value.trim();
  if (!shownPem || shownPem !== $('ca').value || (fetched && fetched.address !== address)) return fail(t.badca);
  connecting = true;
  updateControls();
  try { await open(address, shownPem, null, 'submit'); } catch (err) { fail(reason(err)); }
  finally { connecting = false; updateControls(); }
});

// What `agora desktop` asked for (ADR-0048 Amendment F): `--hub` and `--ca` on the app's command line, or nothing.
const askedFor = invoke('asked').catch(() => null);
const note = (text) => { $('note').textContent = text; $('note').hidden = false; };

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

// A hub chosen before opens again without asking (what `agora desktop` asked for never replaces it by itself). If it cannot be reached
// now, the form is filled in with it (fingerprint shown, so Connect works) and says why. Below the error, apart from the form (its
// fingerprint is the saved hub's), a line names the other hub `agora desktop` asked for, with a button that fills that one in. Another
// hub is another address or another certificate (agent-191, 2026-12-08): after a CA change the same address comes with a new CA, and
// the line says so; two texts of one certificate are one (compared by fingerprint).
// With no hub chosen, the form is filled in with what `agora desktop` asked for.
// Nothing here submits the form: only Connect (or Enter in a field) does, and the only `connect` without it is the saved hub's own.
invoke('saved').then(async (s) => {
  savedHub = s;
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
