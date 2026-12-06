// Shared by the 2026-12 shell mockups (t-3703): icons, demo data, the shell (icon bar, second area, main area), the header,
// the status bar and the render loop. A page loads kit.css and this file, defines FRAMES, and calls boot().
document.body.insertAdjacentHTML('afterbegin', `<svg style="display:none" xmlns="http://www.w3.org/2000/svg">
  <symbol id="home" viewBox="0 0 24 24"><path d="M3 11l9-7 9 7v9a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1z"/></symbol>
  <symbol id="bell" viewBox="0 0 24 24"><path d="M6 16V11a6 6 0 0 1 12 0v5l2 2H4z"/><path d="M10 21h4"/></symbol>
  <symbol id="agents" viewBox="0 0 24 24"><rect x="3" y="4" width="18" height="12" rx="2"/><path d="M7 9l3 2-3 2M12 13h4M8 20h8"/></symbol>
  <symbol id="board" viewBox="0 0 24 24"><rect x="3" y="4" width="5" height="16" rx="1"/><rect x="10" y="4" width="5" height="11" rx="1"/><rect x="17" y="4" width="4" height="7" rx="1"/></symbol>
  <symbol id="chat" viewBox="0 0 24 24"><path d="M4 5h16v11H9l-5 4z"/></symbol>
  <symbol id="diff" viewBox="0 0 24 24"><path d="M7 4v10M2 9h10M14 18h8"/><circle cx="18" cy="7" r="3"/></symbol>
  <symbol id="gauge" viewBox="0 0 24 24"><path d="M4 18a8 8 0 1 1 16 0"/><path d="M12 18l4-6"/></symbol>
  <symbol id="machine" viewBox="0 0 24 24"><rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/></symbol>
  <symbol id="office" viewBox="0 0 24 24"><path d="M3 20h18M5 20V8l7-4 7 4v12M9 20v-5h6v5"/></symbol>
  <symbol id="settings" viewBox="0 0 24 24"><circle cx="12" cy="12" r="3"/><path d="M12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.1 2.1M16.3 16.3l2.1 2.1M5.6 18.4l2.1-2.1M16.3 7.7l2.1-2.1"/></symbol>
  <symbol id="search" viewBox="0 0 24 24"><circle cx="11" cy="11" r="6"/><path d="M20 20l-4.5-4.5"/></symbol>
  <symbol id="chev" viewBox="0 0 24 24"><path d="M7 10l5 5 5-5"/></symbol>
  <symbol id="chevr" viewBox="0 0 24 24"><path d="M10 7l5 5-5 5"/></symbol>
  <symbol id="pencil" viewBox="0 0 24 24"><path d="M4 20h4L20 8l-4-4L4 16z"/></symbol>
  <symbol id="term" viewBox="0 0 24 24"><path d="M5 8l4 4-4 4M12 16h7"/></symbol>
  <symbol id="files" viewBox="0 0 24 24"><path d="M4 5h6l2 2h8v12H4z"/></symbol>
  <symbol id="stop" viewBox="0 0 24 24"><rect x="6" y="6" width="12" height="12" rx="2"/></symbol>
  <symbol id="restart" viewBox="0 0 24 24"><path d="M4 12a8 8 0 1 0 3-6.2M4 4v5h5"/></symbol>
  <symbol id="more" viewBox="0 0 24 24"><path d="M5 12h.01M12 12h.01M19 12h.01"/></symbol>
  <symbol id="lock" viewBox="0 0 24 24"><rect x="5" y="11" width="14" height="9" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/></symbol>
  <symbol id="plus" viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></symbol>
  <symbol id="send" viewBox="0 0 24 24"><path d="M4 12l16-8-6 16-2-6z"/></symbol>
  <symbol id="warn" viewBox="0 0 24 24"><path d="M12 4l9 16H3z"/><path d="M12 10v4M12 17h.01"/></symbol>
  <symbol id="check" viewBox="0 0 24 24"><path d="M5 12l5 5 9-10"/></symbol>
  <symbol id="flag" viewBox="0 0 24 24"><path d="M5 21V4h11l-2 4 2 4H5"/></symbol>
  <symbol id="hand" viewBox="0 0 24 24"><path d="M4 12h12M12 6l6 6-6 6"/></symbol>
  <symbol id="folder" viewBox="0 0 24 24"><path d="M3 6h7l2 2h9v11H3z"/></symbol>
  <symbol id="user" viewBox="0 0 24 24"><circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/></symbol>
</svg>`);
'use strict';
const I = (n) => `<svg class="i"><use href="#${n}"/></svg>`;
const AG = {
  amber: ['claude · amber', 'C', 'amber'], teal: ['codex · teal', 'C', 'teal'], violet: ['claude · violet', 'C', 'violet'],
  rose: ['opencode · rose', 'O', 'rose'], sky: ['claude · sky', 'C', 'sky'], mint: ['codex · mint', 'C', 'mint'],
  slate: ['opencode · slate', 'O', 'slate'], amber2: ['codex · amber', 'C', 'amber'], teal2: ['claude · teal', 'C', 'teal'], violet2: ['codex · violet', 'C', 'violet'],
};
const av = (k) => k === 'you' ? '<span class="av" style="--a:var(--accent)">Y</span>' : `<span class="av" style="--a:var(--agent-${AG[k][2]})">${AG[k][1]}</span>`;
const nm = (k) => k === 'you' ? 'You' : AG[k][0];
const STATE = { working: ['b-working', 'Working'], needs: ['b-needs', 'Needs you'], finished: ['b-finished', 'Finished'], idle: ['b-idle', 'Idle'], failed: ['b-failed', 'Failed'] };
const badge = (s) => `<span class="badge ${STATE[s][0]}"><i></i>${STATE[s][1]}</span>`;
// [agent, state, doing, machine, project]
const FLEET = [
  ['amber', 'needs', 'Wants to change a file', 'laptop', 'shop-api'],
  ['teal', 'working', 'Running 128 tests…', 'build-server', 'shop-api'],
  ['sky', 'working', 'Porting the parser to the new API', 'laptop', 'shop-api'],
  ['rose', 'needs', 'Wants to run a command', 'studio-mac', 'web-app'],
  ['amber2', 'needs', 'Wants to open a web address', 'studio-mac', 'web-app'],
  ['violet2', 'working', 'Profiling the diff view', 'studio-mac', 'web-app'],
  ['violet', 'finished', 'Done. 3 files changed.', 'laptop', 'docs-site'],
  ['mint', 'working', 'Writing the release notes', 'laptop', 'docs-site'],
  ['slate', 'idle', 'Waiting for a task', 'build-server', 'infra'],
  ['teal2', 'failed', 'Ended with an error', 'win-desk', 'infra'],
];
const MACHINES = [['laptop', true], ['build-server', true], ['studio-mac', true], ['win-desk', false]];
const PROJECTS = ['shop-api', 'web-app', 'docs-site', 'infra'];
let VARIANT = 'labels';

const ACT = [['home', 'Home', 'Home'], ['bell', 'Needs you', 'Needs you', '3', true], ['agents', 'Agents', 'Agents', '10'], ['board', 'Board', 'Board', '7'],
  ['chat', 'Team chat', 'Team chat', '8'], ['diff', 'Changes', 'Changes', '14'], ['gauge', 'Usage', 'Usage'], ['machine', 'Machines', 'Machines'], ['office', 'Office', 'Office']];
const actbar = (here) => `<nav class="act" aria-label="Places">${ACT.map(([icon, name, short, n, needs]) => `<a title="${name}" ${name === here ? 'aria-current="page"' : ''}>${I(icon)}<em>${short}</em>${n ? `<span class="n ${needs ? 'n--needs' : ''}">${n}</span>` : ''}</a>`).join('')}
  <a class="foot" title="Settings" ${here === 'Settings' ? 'aria-current="page"' : ''}>${I('settings')}<em>Settings</em></a></nav>`;
let FRAME = '';
const CRUMBS = {
  home: ['Home'], needs: ['Needs you', 'claude · amber wants to change a file'], agents: ['Agents', 'shop-api', 'claude · sky'],
  agentsMachines: ['Agents', 'build-server', 'codex · teal'], board: ['Board', 'shop-api', 'Port the parser to the new API'],
  terminal: ['Agents', 'shop-api', 'claude · sky'], chat: ['Team chat', 'Everyone · shop-api'], changes: ['Changes', 'shop-api', 'claude · sky'],
  usage: ['Usage', 'team-max'], office: ['Office', 'laptop'], settings: ['Settings', 'Notifications'], settingsSignin: ['Settings', 'Sign-in and lock'],
  start: ['Agents', 'Start an agent'],
};
const crumbs = (here) => { const c = CRUMBS[FRAME] || [here]; return `<nav class="crumbs" aria-label="Where you are">${c.map((x, i) => i === c.length - 1 ? `<b>${x}</b>` : `<a>${x}</a>${I('chevr')}`).join('')}</nav>`; };
const statusbar = () => `<footer class="status" aria-label="Now"><a>${'<span class="dot"></span>'}3 of 4 machines online</a><a class="warn" style="font-weight:500">${I('warn')}team-max 84 % · resets 12:08</a>${FRAME === 'board' ? '<a>Handing on “Port the parser”… checking studio-mac</a>' : ''}<span class="sep"></span></footer>`;
const topbar = (here) => `<header class="bar"><span class="mark">A</span>${crumbs(here)}<span class="field search">${I('search')}Search agents, tasks, files, or run a command<kbd>Ctrl K</kbd></span><span class="btn btn--ghost muted">${I('lock')}Lock</span></header>`;
const shell = (here, side, main, extra = '') => `<div class="win ${extra}" data-variant="${VARIANT}">${topbar(here)}<div class="body">${actbar(here)}<aside class="side">${side}</aside><main class="main">${main}</main></div>${statusbar()}</div>`;
const sideHead = (title, action = '') => `<header><h3>${title}</h3>${action}</header>`;
const SET_GROUPS = [['This window', ['Appearance', 'Notifications', 'Terminal', 'Keyboard']], ['Agents', ['Agents', 'Helpers', 'Shared with agents', 'Plugins']], ['Security', ['Sign-in and lock', 'Devices and trust']], ['', ['Advanced']]];
const setSide = (here) => sideHead('Settings') + `<div class="list">${SET_GROUPS.map(([g, items]) => (g ? `<div class="sgrp">${g}</div>` : '<div class="sgrp"></div>') + items.map((x) => `<div class="li" ${x === here ? 'aria-current="true"' : ''}><span class="two"><b>${x}</b></span>${x === 'Devices and trust' ? '<span class="warn small">1 waiting</span>' : ''}</div>`).join('')).join('')}</div>`;
const grp = (label, count = '', dot = '') => `<div class="grp">${dot}${label}<span class="c">${count}</span></div>`;
const sd = (s) => `<span class="sd sd--${s}"></span>`;
const agentLi = ([k, s, doing, m, p], cur, sub) => `<div class="li" ${cur ? 'aria-current="true"' : ''}>${av(k)}<span class="two"><b>${nm(k)}</b><span>${sub ?? doing}</span></span>${sd(s)}</div>`;

const ask = (k, what, code, where, ago, primary = true) => `<div class="ask"><span class="chip tone-needs">${I('pencil')}</span>
  <div style="min-width:0"><b>${nm(k)} ${what}</b><div class="muted small">${where} · asked ${ago}</div><div style="margin-top:4px"><code>${code}</code></div></div>
  <div class="row acts"><span class="btn">Review</span><span class="btn">Deny</span><span class="btn ${primary ? 'btn--primary' : ''}">Allow</span></div></div>`;
const agentCard = ([k, s, line, m, p]) => `<div class="card"><div class="row">${av(k)}<b class="grow trunc">${nm(k)}</b>${badge(s)}</div>
  <div class="muted trunc">${line}</div><div class="row" style="flex-wrap:wrap;gap:6px"><span class="tag">${m}</span><span class="tag">${p}</span></div></div>`;

function agentsSide(tab, cur) {
  const tabs = `<div class="stabs" role="tablist">${['Machines', 'Projects', 'Agents', 'States'].map((x) => `<span ${x === tab ? 'aria-current="true"' : ''}>${x}</span>`).join('')}</div>`;
  let list = '';
  if (tab === 'Projects') list = PROJECTS.map((p) => { const a = FLEET.filter((x) => x[4] === p); return grp(`${I('folder')}${p}`, a.length) + a.map((x) => agentLi(x, x[0] === cur, `${x[2]} · ${x[3]}`)).join(''); }).join('');
  if (tab === 'Machines') list = MACHINES.map(([m, on]) => { const a = FLEET.filter((x) => x[3] === m); return grp(m + (on ? '' : ' · offline'), a.length, `<span class="dot" style="background:${on ? 'var(--state-finished)' : 'var(--state-idle)'}"></span>`) + a.map((x) => agentLi(on ? x : [x[0], 'off', 'Offline since 9:10', x[3], x[4]], x[0] === cur, `${on ? x[2] : 'Offline since 9:10'} · ${x[4]}`)).join(''); }).join('');
  return sideHead('Agents', `<span class="btn btn--primary btn--sm">${I('plus')}Start</span>`) + tabs + `<span class="field filter">${I('search')}Filter</span><div class="list">${list}</div>`;
}
const agentHead = (k, place) => `<div class="head">${av(k)}<div><b>${nm(k)}</b><div class="muted small">${place}</div></div>${badge('working')}
  <div class="acts"><span class="btn btn--ghost" aria-current="true">${I('term')}Terminal</span><span class="btn btn--ghost">${I('chat')}Conversation</span><span class="btn btn--ghost">${I('files')}Files</span><span class="btn btn--ghost">${I('diff')}Changes</span><span class="btn btn--ghost">${I('restart')}Restart</span><span class="btn btn--ghost btn--danger">${I('stop')}Stop</span><span class="btn btn--ghost">${I('more')}</span></div></div>`;
const TERM = `<b>$</b> cargo test -p parser
   Compiling parser v0.4.0 (/work/shop-api/parser)
    Finished test profile in 6.21s
     Running unittests src/lib.rs
running 42 tests
test lex::tests::numbers ... ok
test lex::tests::strings ... ok
test parse::tests::calls ... ok
test parse::tests::errors_point_at_the_token ... <i>FAILED</i>

failures:
    parse::tests::errors_point_at_the_token

<b>●</b> Reading src/lex.rs to place the error at the token's start
<b>●</b> Editing src/lex.rs: the span now starts at the token, not the line
`;

let THEME = 'dark';
function render() {
  const themes = THEME === 'both' ? ['dark', 'light'] : [THEME];
  document.body.dataset.theme = THEME === 'both' ? 'dark' : THEME;
  for (const slot of document.querySelectorAll('[data-frame]')) {
    const make = () => { FRAME = slot.dataset.frame; return FRAMES[slot.dataset.frame](); };
    const list = slot.dataset.frame === 'phone' ? ['dark', 'light'] : themes;
    const ba = slot.classList.contains('ba');
    slot.style.gridTemplateColumns = ba ? '1fr' : '';
    slot.innerHTML = list.map((t) => `<div data-theme="${t}" style="background:transparent;display:grid;gap:var(--space-3);${ba ? 'grid-template-columns:1fr 1fr;align-items:start' : ''}">${list.length > 1 ? `<p class="flabel" style="grid-column:1/-1">${t === 'dark' ? 'Dark' : 'Light'}</p>` : ''}${make()}</div>`).join('');
  }
  for (const b of document.querySelectorAll('[data-theme-set]')) b.setAttribute('aria-pressed', String(b.dataset.themeSet === THEME));
  for (const b of document.querySelectorAll('[data-variant-set]')) b.setAttribute('aria-pressed', String(b.dataset.variantSet === VARIANT));
}
function boot() {
for (const b of document.querySelectorAll('[data-theme-set]')) b.addEventListener('click', () => { THEME = b.dataset.themeSet; render(); });
for (const b of document.querySelectorAll('[data-variant-set]')) b.addEventListener('click', () => { VARIANT = b.dataset.variantSet; render(); });
const q = new URLSearchParams(location.search);
THEME = q.get('theme') ?? 'dark'; VARIANT = q.get('variant') ?? 'labels';
render();
}
