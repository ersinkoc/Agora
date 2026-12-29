import { createRequire } from 'node:module';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { serveBuild } from './vite-server.mjs';
import { launchWebKit } from './webkit-home.mjs';

// Production components compiled in a private fixture. No hub, real agents or accounts are needed.
// Enter/Space use browser keyboard events; the touch keyboard is simulated visualViewport geometry.
// PW_DIR=<playwright-core parent> CHROME=<chromium> [E2E_ENGINE=webkit] [PHONE_NOTICE_OUT=<new artifact folder>] node scripts/e2e-phone-notices.mjs
const engine = process.env.E2E_ENGINE ?? 'chromium';
if (!['chromium', 'webkit'].includes(engine)) throw Error('Unsupported phone notice browser engine');
const out = process.env.PHONE_NOTICE_OUT ? resolve(process.env.PHONE_NOTICE_OUT) : undefined;
if (out) { if (existsSync(out)) throw Error('Preserve previous notice artifacts'); mkdirSync(out, { recursive: true }); }
const report = { engine, cases: [], errors: [], limits: 'Compiled production components in a fixture. Trusted browser keys, simulated keyboard geometry; safe-area override 34px. Mobile WebKit scrolls its real container programmatically; no native gesture claim.' };
const source = `
import { useState } from 'react';
import { flushSync } from 'react-dom';
import { createRoot } from 'react-dom/client';
import { PhoneNoticesProvider, WindowNotices } from './components/PhoneNotices';
import { PhoneShell } from './phone/PhoneScreen';
import { NeedsDock, PhoneRequest, useAskGuard } from './phone/PhoneRequests';
import { AnswerHoldsProvider } from './components/useAnswerGuard';
import { PromptBox } from './components/PromptBox';
import { CopyRefusedNotice } from './components/CopyRefusedNotice';
import { PasteRefusedNotice } from './components/PasteRefusedNotice';
import { SavedNotice } from './components/SavedNotice';
import { UpdatedNotice } from './components/UpdatedNotice';
import { copyRefused } from './net/copyRefused';
import { pasteRefused } from './net/pasteRefused';
import { savedFile } from './net/desktopSaved';
import { appUpdated } from './net/preloadError';
import { initTheme } from './themes/store';
import { languageReady } from './i18n';
import './design/app.css';
const mode = new URLSearchParams(location.search).get('mode');
const agent = { id: 'n1/a1', name: 'probe', kind: 'probe', accent: 'var(--agent-slate)', machine: 'laptop', workspace: '/w/shop', preview: '', state: 'idle', terminal: false };
const approval = { id: 'n1/p1', node: 'n1', localId: 'p1', agentId: agent.id, agentName: agent.name, machineName: 'laptop', action: 'run_command', detail: 'cargo test', expiresAtMs: Date.now() + 600000 };
const ask = { approval, agent, machine: 'laptop', docked: false };
window.calls = [];
const onResolve = (...args) => { window.calls.push(args); return new Promise(() => {}); };
const lines = Array.from({ length: 60 }, (_, i) => ({ id: i+1, atMs: Date.now() + i*4000, role: i%2 ? 'agent' : 'user', kind: 'text', text: 'Message '+i+'\\nThe basket total and invoice are checked here. This line makes the conversation taller than its visible window.', path: '' }));
const chat = { connect(onLines) { onLines(lines, true); return { close() {} }; }, older: async () => ({ lines: [], more: false }) };
function Request() { const guard = useAskGuard([ask], false, 'same'); return <PhoneRequest ask={ask} guard={guard} onResolve={onResolve} />; }
function Fixture() {
  const [loaded, setLoaded] = useState(mode !== 'fallback');
  const [dockVisible, setDockVisible] = useState(mode === 'dock');
  window.edge = {
    show: () => flushSync(() => savedFile.show({ name: 'file.txt', folder: 'Downloads', ok: true })),
    hide: () => flushSync(() => savedFile.close()),
    copy: () => flushSync(() => copyRefused.show('laptop')),
    load: () => flushSync(() => setLoaded(true)),
    dock: (show) => flushSync(() => setDockVisible(show)),
    multiple: () => flushSync(() => { savedFile.show({ name: 'file.txt', folder: 'Downloads', ok: true }); copyRefused.show('laptop'); pasteRefused.show('field'); appUpdated.mark(); }),
    keyboard: (height, top = 0) => { Object.defineProperties(visualViewport, { height: { configurable: true, value: height }, offsetTop: { configurable: true, value: top } }); visualViewport.dispatchEvent(new Event('resize')); },
  };
  const dock = dockVisible ? <NeedsDock dock={{ kind: 'answer', approval, agent }} count={1} machines={[]} stale={false} onResolve={onResolve} onOpen={() => {}} /> : undefined;
  return <AnswerHoldsProvider listed={[approval.id]}><PhoneNoticesProvider phone>
    {loaded && <PhoneShell label="Notice fixture" top={<h1 className="phone-title">Notice fixture</h1>} dock={dock}>
      {mode === 'chat' ? <div className="phone-pane"><PromptBox agent={agent} source={chat} send={async () => true} usage={false} bar={false} /></div>
        : mode === 'request' ? <Request /> : <p>Phone content without a composer</p>}
    </PhoneShell>}
    <WindowNotices><UpdatedNotice /><CopyRefusedNotice /><PasteRefusedNotice /><SavedNotice /></WindowNotices>
  </PhoneNoticesProvider></AnswerHoldsProvider>;
}
initTheme(); void languageReady().then(() => createRoot(document.getElementById('root')).render(<Fixture />));
`;
const pw = createRequire(join(resolve(process.env.PW_DIR), 'x.js'))('playwright-core');
let server, browser;
const save = () => out && writeFileSync(join(out, 'report.json'), JSON.stringify(report,null,2));
const check = (ok, message, detail) => { if (!ok) throw Error(message + ': ' + JSON.stringify(detail)); };
try {
  server = await serveBuild({ name: 'notice-edges', tsx: true, source });
  browser = engine === 'webkit' ? await launchWebKit(pw) : await pw.chromium.launch({ executablePath: process.env.CHROME, headless: true });
  report.browser = browser.version();
  const open = async (mode, width=320, theme='light') => {
    const context = await browser.newContext({ viewport: { width, height: width===320?640:844 }, isMobile:true, hasTouch:true, colorScheme:theme });
    await context.addInitScript(theme => { localStorage.setItem('ui.language','en');localStorage.setItem('agora.theme',theme); },theme);
    const page = await context.newPage(); page.on('pageerror', e => report.errors.push(e.message));
    await page.goto('http://127.0.0.1:'+server.port+'/__notice-edges.html?mode='+mode);
    await page.waitForFunction(() => !!window.edge); return { page, context };
  };
  const shot = async (page,name) => { if (!out) return; if (engine === 'webkit') { await page.screenshot({path:join(out,name+'.png')}); return; } const cdp=await page.context().newCDPSession(page);const r=await cdp.send('Page.captureScreenshot',{format:'webp',quality:65,captureBeyondViewport:false});await cdp.detach();writeFileSync(join(out,name+'.webp'),Buffer.from(r.data,'base64')); };
  const ready = async button => { await button.evaluate(async el=>{const until=performance.now()+5000;while(el.getAttribute('aria-disabled')==='true'&&performance.now()<until)await new Promise(requestAnimationFrame);if(el.getAttribute('aria-disabled')==='true')throw Error('dwell never ready');}); };
  const widths=[320,390];
  for (const width of widths) for (const theme of ['light','dark']) for (const mode of ['dock','request']) for (const change of ['arrival','removal']) for (const key of ['Enter','Space']) {
    const {page,context}=await open(mode,width,theme);
    try {
      const allow=page.getByRole('button',{name:'Allow',exact:true});await allow.waitFor();
      if(change==='removal'){await page.evaluate(()=>window.edge.show());await page.locator('[data-saved-notice]').waitFor();}
      await ready(allow);await allow.focus();
      const before=await allow.boundingBox();
      await page.evaluate(change=>{window.edgeAt=performance.now();window.expectedFocus=document.activeElement;window.edge[change==='arrival'?'show':'hide']();},change);
      await page.keyboard.press(key);
      const early=await page.evaluate(()=>({calls:window.calls.length,focus:document.activeElement===window.expectedFocus,ms:performance.now()-window.edgeAt}));
      check(early.ms<600,'pre-dwell key arrived too late',early);check(early.calls===0&&early.focus,'pre-dwell answer/focus failed',early);
      await ready(allow);await page.keyboard.press(key);
      const late=await page.evaluate(()=>({calls:window.calls.length,focus:document.activeElement===window.expectedFocus,ms:performance.now()-window.edgeAt}));
      check(late.calls===1,'ready answer count',late);
      report.cases.push({kind:'trusted-keyboard',mode,width,theme,change,key,before,after:await allow.boundingBox(),early,late});save();
    } finally {await context.close();}
  }
  for(const width of widths)for(const theme of ['light','dark']) {
    const {page,context}=await open('chat',width,theme);
    try{
      const log=page.getByRole('log'),input=page.locator('textarea').first(),send=page.getByRole('button',{name:'Send',exact:true});
      await input.fill('unsent draft');await input.focus();await page.waitForTimeout(350);
      const measure=()=>page.evaluate(()=>{const l=document.querySelector('[role=log]'),i=document.querySelector('textarea'),b=[...document.querySelectorAll('button')].find(x=>x.textContent.trim()==='Send'),n=document.querySelector('.window-notices'),s=[...document.querySelectorAll('[data-phone-notice-space]')].map(e=>({rect:e.getBoundingClientRect().toJSON(),height:e.style.getPropertyValue('--phone-notice-height')}));return{gap:l.scrollHeight-l.scrollTop-l.clientHeight,scroll:l.scrollTop,input:i.getBoundingClientRect().toJSON(),send:b?.getBoundingClientRect().toJSON(),notice:n.getBoundingClientRect().toJSON(),slots:s,focus:document.activeElement===i,value:i.value,visibleHeight:visualViewport.height,frame:document.querySelector('.phone').getBoundingClientRect().toJSON()};});
      const baseline=await measure();check(baseline.gap<=1,'chat initial tail',baseline);
      await page.evaluate(()=>window.edge.show());await page.waitForTimeout(250);const arrival=await measure();
      check(arrival.gap<=1&&arrival.focus&&arrival.value==='unsent draft','notice lost tail/draft',arrival);
      check(arrival.slots.filter(s=>parseFloat(s.height)>0).length===1&&parseFloat(arrival.slots[0].height)>0,'composer priority slot',arrival);
      await page.evaluate(()=>window.edge.keyboard(300));await page.waitForTimeout(250);const keyboard=await measure();
      check(keyboard.send&&keyboard.send.bottom<=301&&keyboard.input.bottom<=301&&keyboard.notice.bottom<=keyboard.input.top+1,'keyboard hides controls',keyboard);
      check(keyboard.gap<=1&&keyboard.focus&&keyboard.value==='unsent draft','keyboard lost tail/draft',keyboard);
      await page.evaluate(()=>window.edge.keyboard(innerHeight));await page.waitForTimeout(200);
      if(engine==='webkit')await log.evaluate(el=>el.scrollBy({top:-400,behavior:'instant'}));
      else{await log.hover();await page.mouse.wheel(0,-400);}await page.waitForTimeout(250);
      const up=await measure();check(up.gap>64,'reader did not scroll up',up);
      await page.evaluate(()=>window.edge.hide());await page.waitForTimeout(250);const removal=await measure();
      check(Math.abs(removal.scroll-up.scroll)<2&&removal.gap>64,'removal pulled reader to tail', {up,removal});
      await page.evaluate(()=>window.edge.show());await page.waitForTimeout(200);await page.evaluate(()=>window.edge.keyboard(300));await page.waitForTimeout(200);const upKeyboard=await measure();
      check(Math.abs(upKeyboard.scroll-up.scroll)<2&&upKeyboard.gap>64,'keyboard pulled reader to tail',{up,upKeyboard});
      await shot(page,'chat-'+width+'-'+theme);
      report.cases.push({kind:'composer',width,theme,baseline,arrival,keyboard,up,removal,upKeyboard});save();
    }finally{await context.close();}
  }
  for(const width of widths)for(const theme of ['light','dark']){
    const {page,context}=await open('fallback',width,theme);
    try{
      await page.evaluate(()=>window.edge.copy());await page.locator('[data-copy-refused]').waitFor();
      const before=await page.evaluate(()=>{window.expectedCopy=document.querySelector('[data-copy-refused] code');const n=document.querySelector('.window-notices');return{visibility:getComputedStyle(n).visibility,focus:document.activeElement===window.expectedCopy,selected:getSelection().toString()};});
      check(before.visibility==='visible'&&before.focus&&before.selected==='laptop','no-frame fallback invisible',before);
      await page.evaluate(()=>{document.documentElement.style.setProperty('--phone-notice-safe-bottom','34px');window.edge.load();});await page.waitForTimeout(150);
      const after=await page.evaluate(()=>{const n=document.querySelector('.window-notices'),s=document.querySelector('[data-phone-notice-space]');return{notice:n.getBoundingClientRect().toJSON(),slot:s.getBoundingClientRect().toJSON(),inset:getComputedStyle(s).paddingBottom,focus:document.activeElement===window.expectedCopy,same:document.querySelector('[data-copy-refused] code')===window.expectedCopy,selected:getSelection().toString(),height:innerHeight};});
      check(after.same&&after.focus&&after.selected==='laptop','frame attach lost copy focus',after);check(after.inset==='34px'&&after.height-after.notice.bottom>=33,'no-footer safe bottom failed',after);
      await shot(page,'no-footer-'+width+'-'+theme);
      await page.evaluate(()=>window.edge.multiple());await page.waitForTimeout(200);
      const multiple=await page.evaluate(()=>{const n=document.querySelector('.window-notices'),r=n.getBoundingClientRect();return{height:r.height,maxHeight:parseFloat(getComputedStyle(n).maxHeight),count:n.children.length,scrollHeight:n.scrollHeight,viewport:visualViewport.height,buttons:[...n.querySelectorAll('button')].map(b=>b.getBoundingClientRect().toJSON())};});
      check(multiple.count===4&&multiple.height<=multiple.viewport*.35+1&&multiple.scrollHeight>=multiple.height,'notices not bounded together',multiple);check(multiple.buttons.every(b=>b.width>=44&&b.height>=44),'notice tap target below44',multiple);
      await shot(page,'multiple-'+width+'-'+theme);report.cases.push({kind:'fallback-safe-multiple',width,theme,before,after,multiple});save();
    }finally{await context.close();}
  }
  for(const theme of ['light','dark']) {
    const {page,context}=await open('dynamic',390,theme);
    try{
      await page.evaluate(()=>{document.documentElement.style.setProperty('--phone-notice-safe-bottom','34px');window.edge.show();});await page.waitForTimeout(150);
      const measure=()=>page.evaluate(()=>{const n=document.querySelector('.window-notices'),s=document.querySelector('[data-phone-notice-space]'),f=document.querySelector('.phone__foot');return{notice:n.getBoundingClientRect().toJSON(),slot:s.getBoundingClientRect().toJSON(),inset:getComputedStyle(s).paddingBottom,footer:f?.getBoundingClientRect().toJSON(),height:innerHeight};});
      const absent=await measure();check(absent.inset==='34px'&&absent.height-absent.notice.bottom>=33,'initial no-dock inset',absent);
      await page.evaluate(()=>window.edge.dock(true));await page.getByRole('button',{name:'Allow',exact:true}).waitFor();await page.waitForTimeout(150);
      const arrived=await measure();check(arrived.footer&&arrived.notice.bottom<=arrived.footer.top+1&&arrived.inset==='0px','new dock covered or stale inset',arrived);
      await shot(page,'dynamic-dock-'+theme);
      await page.evaluate(()=>window.edge.dock(false));await page.waitForTimeout(150);const gone=await measure();
      check(gone.inset==='34px'&&Math.abs(gone.notice.top-absent.notice.top)<1,'dock removal stale notice', {absent,gone});
      report.cases.push({kind:'dynamic-dock',theme,absent,arrived,gone});save();
    }finally{await context.close();}
  }
  check(!report.errors.length,'browser errors',report.errors);report.exit=0;
}catch(error){report.exit=1;report.failure=String(error);process.exitCode=1;}
finally{await browser?.close();await server?.close();save();}
console.log(JSON.stringify({exit:report.exit,cases:report.cases.length,errors:report.errors,failure:report.failure}));
