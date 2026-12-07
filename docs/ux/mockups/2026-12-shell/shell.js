// Shared by the 2026-12 shell mockups (t-3703): icons, demo data, the shell (icon bar, second area, main area), the header,
// the status bar and the render loop. A page loads kit.css and this file, defines FRAMES, and calls boot().
// Icons: Lucide (https://lucide.dev, ISC licence), the same set and names the window vendors in apps/web/src/components/iconSet.ts;
// a few for these mockups only come straight from Lucide. Each symbol names its Lucide icon.
document.body.insertAdjacentHTML('afterbegin', `<svg style="display:none" xmlns="http://www.w3.org/2000/svg">
  <symbol id="home" viewBox="0 0 24 24"><!-- house --><path d="M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8"/><path d="M3 10a2 2 0 0 1 .709-1.528l7-6a2 2 0 0 1 2.582 0l7 6A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></symbol>
  <symbol id="bell" viewBox="0 0 24 24"><!-- bell --><path d="M10.268 21a2 2 0 0 0 3.464 0"/><path d="M3.262 15.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673C19.41 13.956 18 12.499 18 8A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326"/></symbol>
  <symbol id="agents" viewBox="0 0 24 24"><!-- bot --><path d="M12 8V4H8"/><rect width="16" height="12" x="4" y="8" rx="2"/><path d="M2 14h2"/><path d="M20 14h2"/><path d="M15 13v2"/><path d="M9 13v2"/></symbol>
  <symbol id="board" viewBox="0 0 24 24"><!-- square-kanban --><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M8 7v7"/><path d="M12 7v4"/><path d="M16 7v9"/></symbol>
  <symbol id="chat" viewBox="0 0 24 24"><!-- message-square --><path d="M22 17a2 2 0 0 1-2 2H6.828a2 2 0 0 0-1.414.586l-2.202 2.202A.71.71 0 0 1 2 21.286V5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2z"/></symbol>
  <symbol id="diff" viewBox="0 0 24 24"><!-- file-diff --><path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M9 10h6"/><path d="M12 13V7"/><path d="M9 17h6"/></symbol>
  <symbol id="gauge" viewBox="0 0 24 24"><!-- chart-column --><path d="M3 3v16a2 2 0 0 0 2 2h16"/><path d="M18 17V9"/><path d="M13 17V5"/><path d="M8 17v-3"/></symbol>
  <symbol id="machine" viewBox="0 0 24 24"><!-- monitor --><rect width="20" height="14" x="2" y="3" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/><line x1="12" x2="12" y1="17" y2="21"/></symbol>
  <symbol id="office" viewBox="0 0 24 24"><!-- building-2 --><path d="M10 12h4"/><path d="M10 8h4"/><path d="M14 21v-3a2 2 0 0 0-4 0v3"/><path d="M6 10H4a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2h-2"/><path d="M6 21V5a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v16"/></symbol>
  <symbol id="settings" viewBox="0 0 24 24"><!-- settings --><path d="M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915"/><circle cx="12" cy="12" r="3"/></symbol>
  <symbol id="search" viewBox="0 0 24 24"><!-- search --><path d="m21 21-4.34-4.34"/><circle cx="11" cy="11" r="8"/></symbol>
  <symbol id="chev" viewBox="0 0 24 24"><!-- chevron-down --><path d="m6 9 6 6 6-6"/></symbol>
  <symbol id="chevr" viewBox="0 0 24 24"><!-- chevron-right --><path d="m9 18 6-6-6-6"/></symbol>
  <symbol id="chevl" viewBox="0 0 24 24"><!-- chevron-left --><path d="m15 18-6-6 6-6"/></symbol>
  <symbol id="pencil" viewBox="0 0 24 24"><!-- pencil --><path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z"/><path d="m15 5 4 4"/></symbol>
  <symbol id="term" viewBox="0 0 24 24"><!-- square-terminal --><path d="m7 11 2-2-2-2"/><path d="M11 13h4"/><rect width="18" height="18" x="3" y="3" rx="2" ry="2"/></symbol>
  <symbol id="files" viewBox="0 0 24 24"><!-- file-text --><path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/><path d="M10 9H8"/><path d="M16 13H8"/><path d="M16 17H8"/></symbol>
  <symbol id="stop" viewBox="0 0 24 24"><!-- square --><rect width="18" height="18" x="3" y="3" rx="2"/></symbol>
  <symbol id="more" viewBox="0 0 24 24"><!-- ellipsis --><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/></symbol>
  <symbol id="lock" viewBox="0 0 24 24"><!-- lock --><rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/></symbol>
  <symbol id="plus" viewBox="0 0 24 24"><!-- plus --><path d="M5 12h14"/><path d="M12 5v14"/></symbol>
  <symbol id="warn" viewBox="0 0 24 24"><!-- triangle-alert --><path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/></symbol>
  <symbol id="check" viewBox="0 0 24 24"><!-- check --><path d="M20 6 9 17l-5-5"/></symbol>
  <symbol id="folder" viewBox="0 0 24 24"><!-- folder --><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></symbol>
  <symbol id="hand" viewBox="0 0 24 24"><!-- arrow-right --><path d="M5 12h14"/><path d="m12 5 7 7-7 7"/></symbol>
  <symbol id="key" viewBox="0 0 24 24"><!-- key-round --><path d="M2.586 17.414A2 2 0 0 0 2 18.828V21a1 1 0 0 0 1 1h3a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h1a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h.172a2 2 0 0 0 1.414-.586l.814-.814a6.5 6.5 0 1 0-4-4z"/><circle cx="16.5" cy="7.5" r=".5" fill="currentColor"/></symbol>
  <symbol id="keyboard" viewBox="0 0 24 24"><!-- keyboard --><path d="M10 8h.01"/><path d="M12 12h.01"/><path d="M14 8h.01"/><path d="M16 12h.01"/><path d="M18 8h.01"/><path d="M6 8h.01"/><path d="M7 16h10"/><path d="M8 12h.01"/><rect width="20" height="16" x="2" y="4" rx="2"/></symbol>
  <symbol id="palette" viewBox="0 0 24 24"><!-- palette --><path d="M12 22a1 1 0 0 1 0-20 10 9 0 0 1 10 9 5 5 0 0 1-5 5h-2.25a1.75 1.75 0 0 0-1.4 2.8l.3.4a1.75 1.75 0 0 1-1.4 2.8z"/><circle cx="13.5" cy="6.5" r=".5" fill="currentColor"/><circle cx="17.5" cy="10.5" r=".5" fill="currentColor"/><circle cx="6.5" cy="12.5" r=".5" fill="currentColor"/><circle cx="8.5" cy="7.5" r=".5" fill="currentColor"/></symbol>
  <symbol id="puzzle" viewBox="0 0 24 24"><!-- puzzle --><path d="M15.39 4.39a1 1 0 0 0 1.68-.474 2.5 2.5 0 1 1 3.014 3.015 1 1 0 0 0-.474 1.68l1.683 1.682a2.414 2.414 0 0 1 0 3.414L19.61 15.39a1 1 0 0 1-1.68-.474 2.5 2.5 0 1 0-3.014 3.015 1 1 0 0 1 .474 1.68l-1.683 1.682a2.414 2.414 0 0 1-3.414 0L8.61 19.61a1 1 0 0 0-1.68.474 2.5 2.5 0 1 1-3.014-3.015 1 1 0 0 0 .474-1.68l-1.683-1.682a2.414 2.414 0 0 1 0-3.414L4.39 8.61a1 1 0 0 1 1.68.474 2.5 2.5 0 1 0 3.014-3.015 1 1 0 0 1-.474-1.68l1.683-1.682a2.414 2.414 0 0 1 3.414 0z"/></symbol>
  <symbol id="globe" viewBox="0 0 24 24"><!-- globe --><circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/></symbol>
  <symbol id="stack" viewBox="0 0 24 24"><!-- server --><rect width="20" height="8" x="2" y="2" rx="2" ry="2"/><rect width="20" height="8" x="2" y="14" rx="2" ry="2"/><line x1="6" x2="6.01" y1="6" y2="6"/><line x1="6" x2="6.01" y1="18" y2="18"/></symbol>
  <symbol id="download" viewBox="0 0 24 24"><!-- download --><path d="M12 15V3"/><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 10 5 5 5-5"/></symbol>
  <symbol id="clock" viewBox="0 0 24 24"><!-- clock --><circle cx="12" cy="12" r="10"/><path d="M12 6v6l4 2"/></symbol>
  <symbol id="x" viewBox="0 0 24 24"><!-- x --><path d="M18 6 6 18"/><path d="m6 6 12 12"/></symbol>
  <symbol id="history" viewBox="0 0 24 24"><!-- history --><path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M12 7v5l4 2"/></symbol>
  <symbol id="branch" viewBox="0 0 24 24"><!-- git-branch --><path d="M15 6a9 9 0 0 0-9 9V3"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/></symbol>
  <symbol id="shared" viewBox="0 0 24 24"><!-- users --><path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><path d="M16 3.128a4 4 0 0 1 0 7.744"/><path d="M22 21v-2a4 4 0 0 0-3-3.87"/><circle cx="9" cy="7" r="4"/></symbol>
  <symbol id="phone" viewBox="0 0 24 24"><!-- smartphone --><rect width="14" height="20" x="5" y="2" rx="2" ry="2"/><path d="M12 18h.01"/></symbol>
  <symbol id="restart" viewBox="0 0 24 24"><!-- rotate-ccw --><path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/></symbol>
  <symbol id="send" viewBox="0 0 24 24"><!-- send --><path d="M14.536 21.686a.5.5 0 0 0 .937-.024l6.5-19a.496.496 0 0 0-.635-.635l-19 6.5a.5.5 0 0 0-.024.937l7.93 3.18a2 2 0 0 1 1.112 1.11z"/><path d="m21.854 2.147-10.94 10.939"/></symbol>
  <symbol id="flag" viewBox="0 0 24 24"><!-- flag --><path d="M4 22V4a1 1 0 0 1 .4-.8A6 6 0 0 1 8 2c3 0 5 2 7.333 2q2 0 3.067-.8A1 1 0 0 1 20 4v10a1 1 0 0 1-.4.8A6 6 0 0 1 16 16c-3 0-5-2-8-2a6 6 0 0 0-4 1.528"/></symbol>
  <symbol id="user" viewBox="0 0 24 24"><!-- user --><path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2"/><circle cx="12" cy="7" r="4"/></symbol>
  <symbol id="server" viewBox="0 0 24 24"><!-- server --><rect width="20" height="8" x="2" y="2" rx="2" ry="2"/><rect width="20" height="8" x="2" y="14" rx="2" ry="2"/><line x1="6" x2="6.01" y1="6" y2="6"/><line x1="6" x2="6.01" y1="18" y2="18"/></symbol>
  <symbol id="laptop" viewBox="0 0 24 24"><!-- laptop --><path d="M18 5a2 2 0 0 1 2 2v8.526a2 2 0 0 0 .212.897l1.068 2.127a1 1 0 0 1-.9 1.45H3.62a1 1 0 0 1-.9-1.45l1.068-2.127A2 2 0 0 0 4 15.526V7a2 2 0 0 1 2-2z"/><path d="M20.054 15.987H3.946"/></symbol>
  <symbol id="cpu" viewBox="0 0 24 24"><!-- cpu --><path d="M12 20v2"/><path d="M12 2v2"/><path d="M17 20v2"/><path d="M17 2v2"/><path d="M2 12h2"/><path d="M2 17h2"/><path d="M2 7h2"/><path d="M20 12h2"/><path d="M20 17h2"/><path d="M20 7h2"/><path d="M7 20v2"/><path d="M7 2v2"/><rect x="4" y="4" width="16" height="16" rx="2"/><rect x="8" y="8" width="8" height="8" rx="1"/></symbol>
  <symbol id="memory" viewBox="0 0 24 24"><!-- memory-stick --><path d="M12 12v-2"/><path d="M12 18v-2"/><path d="M16 12v-2"/><path d="M16 18v-2"/><path d="M2 11h1.5"/><path d="M20 18v-2"/><path d="M20.5 11H22"/><path d="M4 18v-2"/><path d="M8 12v-2"/><path d="M8 18v-2"/><rect x="2" y="6" width="20" height="10" rx="2"/></symbol>
  <symbol id="disk" viewBox="0 0 24 24"><!-- hard-drive --><path d="M10 16h.01"/><path d="M2.212 11.577a2 2 0 0 0-.212.896V18a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-5.527a2 2 0 0 0-.212-.896L18.55 5.11A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/><path d="M21.946 12.013H2.054"/><path d="M6 16h.01"/></symbol>
  <symbol id="network" viewBox="0 0 24 24"><!-- network --><rect x="16" y="16" width="6" height="6" rx="1"/><rect x="2" y="16" width="6" height="6" rx="1"/><rect x="9" y="2" width="6" height="6" rx="1"/><path d="M5 16v-3a1 1 0 0 1 1-1h12a1 1 0 0 1 1 1v3"/><path d="M12 12V8"/></symbol>
  <symbol id="shield" viewBox="0 0 24 24"><!-- shield --><path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/></symbol>
  <symbol id="sync" viewBox="0 0 24 24"><!-- refresh-cw --><path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/></symbol>
  <symbol id="hash" viewBox="0 0 24 24"><!-- hash --><line x1="4" x2="20" y1="9" y2="9"/><line x1="4" x2="20" y1="15" y2="15"/><line x1="10" x2="8" y1="3" y2="21"/><line x1="16" x2="14" y1="3" y2="21"/></symbol>
  <symbol id="archive" viewBox="0 0 24 24"><!-- archive --><rect width="20" height="5" x="2" y="3" rx="1"/><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"/><path d="M10 12h4"/></symbol>
  <symbol id="eye" viewBox="0 0 24 24"><!-- eye --><path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0"/><circle cx="12" cy="12" r="3"/></symbol>
  <symbol id="external" viewBox="0 0 24 24"><!-- external-link --><path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/></symbol>
  <symbol id="pointer" viewBox="0 0 24 24"><!-- mouse-pointer-2 --><path d="M4.037 4.688a.495.495 0 0 1 .651-.651l16 6.5a.5.5 0 0 1-.063.947l-6.124 1.58a2 2 0 0 0-1.438 1.435l-1.579 6.126a.5.5 0 0 1-.947.063z"/></symbol>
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
const actbar = (here) => `<nav class="act" aria-label="Places">${ACT.map(([icon, name, short, n, needs]) => `<a title="${name}" ${name === here ? 'aria-current="page"' : ''}>${I(icon)}<em>${short}</em>${n && !NOCOUNT.has(FRAME) && !(needs && FRAME === 'needsEmpty') ? `<span class="n ${needs ? 'n--needs' : ''}">${n}</span>` : ''}</a>`).join('')}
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
const OFFLINE = new Set(['offline']);
const NOCOUNT = new Set(['homeFirstRun', 'loading']);
const statusbar = () => FRAME === 'homeFirstRun' ? `<footer class="status" aria-label="Now"><a><span class="dot" style="background:var(--state-idle)"></span>No machine yet</a></footer>` : FRAME === 'loading' ? `<footer class="status" aria-label="Now"><a>Connecting to your Agora…</a></footer>` : OFFLINE.has(FRAME) ? `<footer class="status" aria-label="Now"><a><span class="dot" style="background:var(--state-idle)"></span>Reconnecting… since 12:04 · what you see is as of then</a></footer>` : `<footer class="status" aria-label="Now"><a>${'<span class="dot"></span>'}3 of 4 machines online</a><a class="warn" style="font-weight:500">${I('warn')}team-max 84 % · resets 12:08</a>${FRAME === 'board' ? '<a>Handing on “Port the parser”… checking studio-mac</a>' : ''}</footer>`;
const topbar = (here) => `<header class="bar"><span class="mark">A</span>${crumbs(here)}<span class="field search">${I('search')}Search agents, tasks, files, or run a command<kbd>Ctrl K</kbd></span>${OFFLINE.has(FRAME) ? '<span class="chip-off" role="status">Offline</span><span class="btn btn--sm">Retry</span>' : ''}<span class="btn btn--ghost muted">${I('lock')}Lock</span></header>`;
const shell = (here, side, main, extra = '') => `<div class="win ${extra} ${OFFLINE.has(FRAME) ? 'is-offline' : ''}" data-variant="${VARIANT}">${topbar(here)}<div class="body">${actbar(here)}<aside class="side">${side}</aside><main class="main">${main}</main></div>${statusbar()}</div>`;
// The second area's title only where it carries the place's action; the breadcrumb already names the place (agent-191's review).
const sideHead = (title, action = '') => action ? `<header><h3>${title}</h3>${action}</header>` : '';
// Empty-state illustrations: line drawings in the icon set's style, currentColor plus tokens, no raster (agent-191, 2026-12-07).
const ILL = {
  machine: '<svg class="ill" viewBox="0 0 120 90"><rect x="14" y="18" width="52" height="34" rx="4"/><path d="M8 60h64"/><rect class="acc" x="86" y="22" width="24" height="34" rx="3"/><path class="acc" d="M92 32h12M92 40h12"/><path class="soft" d="M68 38h16" stroke-dasharray="3 4"/><circle class="acc" cx="98" cy="49" r="1.5"/></svg>',
  calm: '<svg class="ill" viewBox="0 0 120 90"><circle cx="60" cy="45" r="26"/><path class="acc" d="M48 45l8 8 16-17"/><path class="soft" d="M22 24l4 4M98 24l-4 4M20 66l5-2M100 66l-5-2"/></svg>',
  board: '<svg class="ill" viewBox="0 0 120 90"><rect x="10" y="14" width="30" height="62" rx="4"/><rect x="45" y="14" width="30" height="62" rx="4"/><rect x="80" y="14" width="30" height="62" rx="4"/><rect class="acc" x="15" y="24" width="20" height="12" rx="2" stroke-dasharray="3 3"/></svg>',
  offline: '<svg class="ill" viewBox="0 0 120 90"><rect x="16" y="26" width="34" height="38" rx="4"/><rect x="70" y="26" width="34" height="38" rx="4"/><path class="soft" d="M50 45h6M64 45h6"/><path class="acc" d="M54 54l12-18"/></svg>',
};
const pshell = (title, tab, main, dock = '') => `<div class="phone"><header class="bar"><span class="mark">A</span><b style="font-size:var(--text-16)">${title}</b><span class="btn btn--ghost muted" style="margin-inline-start:auto">${I('search')}</span></header>
  <main class="main">${main}</main>${dock}
  <nav class="ptabs" aria-label="Places">${[['home', 'Home'], ['bell', 'Needs you', '3'], ['agents', 'Agents'], ['board', 'Board'], ['more', 'More']].map(([i, n, c]) => `<a ${n === tab ? 'aria-current="page"' : ''}>${c ? `<span class="dot">${c}</span>` : ''}${I(i)}${n}</a>`).join('')}</nav></div>`;
const setPage = (name, sub, body) => shell('Settings', setSide(name), `<div class="ptitle shead"><h3>${name}</h3><span class="muted small">${sub}</span></div>${body}`);
const SET_GROUPS = [['This window', ['Appearance', 'Notifications', 'Terminal', 'Keyboard']], ['Agents', ['Agents', 'Helpers', 'Shared with agents', 'Plugins']], ['Security', ['Sign-in and lock', 'Devices and trust']], ['', ['Advanced']]];
const setSide = (here) => sideHead('Settings') + `<div class="list">${SET_GROUPS.map(([g, items]) => (g ? `<div class="sgrp">${g}</div>` : '<div class="sgrp"></div>') + items.map((x) => `<div class="li" ${x === here ? 'aria-current="true"' : ''}><span class="two"><b>${x}</b></span>${x === 'Devices and trust' ? '<span class="warn small">1 waiting</span>' : ''}</div>`).join('')).join('')}</div>`;
const grp = (label, count = '', dot = '') => `<div class="grp">${dot}${label}<span class="c">${count}</span></div>`;
const sd = (s) => `<span class="sd sd--${s}"></span>`;
const agentLi = ([k, s, doing, m, p], cur, sub) => `<div class="li" ${cur ? 'aria-current="true"' : ''}>${av(k)}<span class="two"><b>${nm(k)}</b><span>${sub ?? doing}</span></span>${sd(s)}</div>`;

const ask = (k, what, code, where, ago, primary = true) => `<div class="ask"><span class="chip tone-needs">${I(/command/.test(what) ? 'term' : /address/.test(what) ? 'globe' : 'pencil')}</span>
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
    const list = slot.dataset.frame.startsWith('phone') ? ['dark', 'light'] : themes;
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
