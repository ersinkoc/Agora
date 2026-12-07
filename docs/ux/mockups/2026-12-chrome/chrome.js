// t-3977 chrome mockup, docs only. Loaded after ../2026-12-shell/shell.js (its icons, demo data, icon bar, second-area rows and render
// loop); new names only, so the shell kit's pages stay as they are. Icons added here are Lucide (ISC), named as in
// apps/web/src/components/iconSet.ts. Shortcuts shown are the key registry's own (apps/web/src/keys/commands.ts); a row without one has none.
document.body.insertAdjacentHTML('afterbegin', `<svg style="display:none" xmlns="http://www.w3.org/2000/svg">
  <symbol id="map" viewBox="0 0 24 24"><path d="M14.106 5.553a2 2 0 0 0 1.788 0l3.659-1.83A1 1 0 0 1 21 4.619v12.764a1 1 0 0 1-.553.894l-4.553 2.277a2 2 0 0 1-1.788 0l-4.212-2.106a2 2 0 0 0-1.788 0l-3.659 1.83A1 1 0 0 1 3 19.381V6.618a1 1 0 0 1 .553-.894l4.553-2.277a2 2 0 0 1 1.788 0z"/><path d="M15 5.764v15"/><path d="M9 3.236v15"/></symbol>
  <symbol id="layout" viewBox="0 0 24 24"><rect width="7" height="9" x="3" y="3" rx="1"/><rect width="7" height="5" x="14" y="3" rx="1"/><rect width="7" height="9" x="14" y="12" rx="1"/><rect width="7" height="5" x="3" y="16" rx="1"/></symbol>
  <symbol id="panelRight" viewBox="0 0 24 24"><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M15 3v18"/></symbol>
  <symbol id="maximize" viewBox="0 0 24 24"><path d="M15 3h6v6"/><path d="m21 3-7 7"/><path d="m3 21 7-7"/><path d="M9 21H3v-6"/></symbol>
  <symbol id="upload" viewBox="0 0 24 24"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m17 8-5-5-5 5"/><path d="M12 3v12"/></symbol>
  <symbol id="copy" viewBox="0 0 24 24"><rect width="14" height="14" x="8" y="8" rx="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></symbol>
  <symbol id="trash" viewBox="0 0 24 24"><path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/></symbol>
  <symbol id="splitRight" viewBox="0 0 24 24"><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M12 3v18"/></symbol>
  <symbol id="monitor" viewBox="0 0 24 24"><rect width="20" height="14" x="2" y="3" rx="2"/><path d="M8 21h8"/><path d="M12 17v4"/></symbol>
  <symbol id="close" viewBox="0 0 24 24"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></symbol>
  <symbol id="volume" viewBox="0 0 24 24"><path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z"/><path d="M16 9a5 5 0 0 1 0 6"/></symbol>
</svg>`);

// A menu row: [icon, label, {kbd, sub, checked, disabled (the reason), danger, state, end}].
const mi = (icon, label, o = {}) => `<div class="mi ${o.state ?? ''} ${o.danger ? 'danger' : ''}" role="${o.checked !== undefined ? 'menuitemradio' : 'menuitem'}" ${o.checked ? 'aria-checked="true"' : ''} ${o.disabled ? 'aria-disabled="true"' : ''}>
  ${o.checked ? I('check') : icon ? I(icon) : '<span></span>'}<span class="lab">${label}</span><span class="end">${o.end ?? ''}${o.kbd ? `<kbd>${o.kbd}</kbd>` : ''}${o.sub ? I('chevr') : ''}</span>${o.disabled ? `<span class="why">${o.disabled}</span>` : ''}</div>`;
const msep = '<div class="msep" role="separator"></div>';
const mhead = (x) => `<div class="mhead">${x}</div>`;
const menu = (rows, style = '', cls = '') => `<div class="menu ${cls}" role="menu" style="${style}">${rows.join('')}</div>`;

const TOOLS = (focus = '') => [mi('term', 'Open the terminal beside', { state: focus === 'term' ? 'is-focus' : '' }), mi('diff', 'Open Changes beside', { state: focus === 'diff' ? 'is-hover' : '' }), mi('files', 'Open Files beside'), mi('folder', 'Open the File manager beside'),
  msep, mhead('In the right sidebar'), mi('bell', 'Needs you', { kbd: 'Alt Shift 1' }), mi('folder', 'Projects', { kbd: 'Alt Shift 2' }), mi('diff', 'Changes', { kbd: 'Alt Shift 3' }), mi('chat', 'Team chat', { kbd: 'Alt Shift 4' }), mi('gauge', 'Usage', { kbd: 'Alt Shift 5' })];
const LAYOUT = (o = {}) => [mhead('Presets'), mi('', 'One pane with tabs', { checked: false }), mi('', 'Two side by side', { checked: true }), mi('', 'Four (2 × 2)', { checked: false }), mi('', 'One large, three small', { checked: false }),
  msep, o.noFocus ? mi('maximize', 'Maximize', { disabled: 'Click a pane first: no pane has the focus' }) : mi('maximize', 'Maximize', { state: o.focus === 'max' ? 'is-focus' : '' }), msep,
  mi('download', 'Save layout as…'), mi('', 'Saved layouts…', { sub: true, end: '3' }), mi('upload', 'Import…'), mi('download', 'Export'), msep, mi('restart', 'Reset layout', { danger: true })];
const MORE = (focus = '') => [mi('eye', 'Preview', { end: 'localhost:5173' }), mi('term', 'Tools', { sub: true }), mi('layout', 'Layout', { sub: true, state: focus === 'layout' ? 'is-focus' : '' }), msep,
  mi('palette', 'Choose theme…'), mi('map', 'Map and 3D Office'), mi('settings', 'Settings'), mi('stack', 'Machines')];

// The top bar: the mark and where you are; the search centred on the window; the old title bar's right side, or More below 1360 px.
function ctop(crumb, o = {}) {
  const st = (k) => (o.state?.[k] ?? '');
  const right = o.folded
    ? `<span class="ib ${st('more')}" title="More">${I('more')}</span>`
    : `${o.preview === false ? '' : `<span class="pchip ${st('preview')}" title="Show the preview: localhost:5173">${I('eye')}<i></i>Preview</span>`}
       <span class="tb ${st('tools')}" aria-haspopup="menu">${I('term')}Tools${I('chev')}</span>
       <span class="tb ${st('layout')}" aria-haspopup="menu">${I('layout')}Layout${I('chev')}</span><span class="vsep"></span>
       <span class="ib ${st('theme')}" title="Choose theme">${I('palette')}</span><span class="ib ${st('map')}" title="Map and 3D Office" ${o.here === 'office' ? 'aria-current="page"' : ''}>${I('map')}</span>
       <span class="ib ${st('settings')}" title="Settings">${I('settings')}</span><span class="ib ${st('machines')}" title="Machines">${I('stack')}</span>`;
  return `<header class="ctop"><div class="start"><span class="mark">A</span><nav class="crumbs" aria-label="Where you are">${crumb.map((x, i) => i === crumb.length - 1 ? `<b>${x}</b>` : `<a>${x}</a>${I('chevr')}`).join('')}</nav></div>
    <span class="field search">${I('search')}Search agents, tasks, files, or run a command<kbd>Ctrl K</kbd></span>
    <div class="end">${o.offline ? `<span class="chip-off" role="status"><span class="dot" style="width:6px;height:6px;border-radius:50%;background:var(--state-idle)"></span>Connecting…</span><span class="btn btn--sm" style="margin-inline:4px 8px">Retry</span>` : ''}${right}
      <span class="vsep"></span><span class="ib ${st('side')}" title="Right sidebar" ${o.side === 'closed' ? '' : 'aria-current="true"'}>${I('panelRight')}</span><span class="ib" title="Lock">${I('lock')}</span></div></header>`;
}

// The status bar: what the whole fleet is doing now, each part a way in; the plan warning and the version at the end.
function cstatus(o = {}) {
  if (o.offline) return `<footer class="cstatus" aria-label="Now"><a><span class="dot" style="background:var(--state-idle)"></span>Reconnecting… since 12:04 · what you see is as of then</a><span class="grow"></span><a>Agora 0.3.59</a></footer>`;
  const h = (k) => (o.hover === k ? 'is-hover' : '');
  return `<footer class="cstatus" aria-label="Now"><a class="${h('machines')}"><span class="dot"></span>3 of 4 machines</a><a class="work ${h('work')}"><span class="dot"></span>4 working</a>
    <a class="needs ${h('needs')}">${I('bell')}3 need you</a><a class="${h('chat')}">${I('chat')}8 unread</a>${o.activity ? `<a>${I('sync')}${o.activity}</a>` : ''}
    <span class="grow"></span><a class="warnc ${h('plan')}">${I('warn')}team-max 84 % · resets 12:08</a><a>Agora 0.3.59</a></footer>`;
}

// The second area of Agents: one row for the filter and the project, group tabs that never cut a word, flat rows.
function cAgentsSide(cur, o = {}) {
  const tabs = `<div class="utabs" role="tablist">${['Machine', 'Project', 'Agent', 'State'].map((x) => `<span ${x === (o.tab ?? 'Project') ? 'aria-current="true"' : ''}>${x}</span>`).join('')}</div>`;
  const list = PROJECTS.slice(0, 3).map((p) => { const a = FLEET.filter((x) => x[4] === p); return grp(`${I('folder')}${p}`, a.length) + a.map((x) => agentLi(x, x[0] === cur, `${x[2]} · ${x[3]}`)).join(''); }).join('');
  return `<div class="row" style="padding:var(--space-3) var(--space-3) 0;justify-content:space-between"><b style="font-size:var(--text-14)">Agents</b><span class="btn btn--primary btn--sm">${I('plus')}Start</span></div>
    <div class="frow"><span class="field">${I('search')}Filter</span><span class="tb ${o.projOpen ? 'is-open' : ''}">${I('folder')}<span>All projects</span>${I('chev')}</span></div>${tabs}<div class="flist">${list}</div>`;
}

// The right sidebar: the old rail's five places as tabs (Alt Shift 1…5), collapsible to a rail of the same icons, remembered.
const RTABS = [['bell', 'Needs you', '3', true], ['folder', 'Projects'], ['diff', 'Changes', '14'], ['chat', 'Team chat', '8'], ['gauge', 'Usage']];
function rside(tab = 'Needs you') {
  const body = tab === 'Needs you'
    ? [['amber', 'wants to change a file', 'Edit src/auth.rs · +12 −3', '8 min'], ['rose', 'wants to run a command', 'npm run e2e', '3 min'], ['amber2', 'wants to open a web address', 'https://registry.example.com', '1 min']]
      .map(([k, w, c, ago]) => `<div class="rcard"><div class="row">${av(k)}<b class="grow trunc">${nm(k)}</b><span class="muted small">${ago}</span></div><div class="small">${w}</div><code class="codechip">${c}</code><div class="acts"><span class="btn btn--sm">Deny</span><span class="btn btn--sm btn--primary">Allow</span></div></div>`).join('')
    : '';
  return `<aside class="rside" aria-label="Right sidebar"><header><h3>${tab}</h3><span class="ib" title="Close the sidebar">${I('x')}</span></header>
    <div class="rtabs" role="tablist">${RTABS.map(([i, n, c, needs]) => `<span class="ib" title="${n}" ${n === tab ? 'aria-current="true"' : ''}>${I(i)}${c ? `<span class="cnt ${needs ? 'cnt--needs' : ''}">${c}</span>` : ''}</span>`).join('')}</div><div class="rlist">${body}</div></aside>`;
}
const rrail = () => `<aside class="rrail" aria-label="Right sidebar, closed"><span class="ib" title="Open the sidebar">${I('panelRight')}</span><span class="vsep"></span>${RTABS.map(([i, n, c, needs]) => `<span class="ib" title="${n}">${I(i)}${c ? `<span class="cnt ${needs ? 'cnt--needs' : ''}">${c}</span>` : ''}</span>`).join('')}</aside>`;

const cwin = (o, inner) => `<div class="cwin ${o.narrow ? 'cwin--narrow' : ''}" data-variant="labels">${ctop(o.crumb ?? ['Agents', 'shop-api', 'claude · sky'], o)}<div class="cbody">${actbar(o.place ?? 'Agents')}<aside class="side">${o.sideHtml ?? cAgentsSide('sky', o)}</aside>
  <main class="main">${inner ?? `${agentHead('sky', 'laptop · shop-api')}<div class="term">${TERM}</div>`}</main>${o.side === 'closed' ? rrail() : o.side === 'none' ? '' : rside(o.rtab)}</div>${cstatus(o)}${o.over ?? ''}</div>`;
