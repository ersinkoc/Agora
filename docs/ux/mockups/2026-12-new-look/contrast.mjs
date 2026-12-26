import { createRequire } from 'node:module'; import fs from 'node:fs'; import { deriveColours } from '../../../../apps/web/src/themes/derived.ts';
const { chromium }=createRequire(process.env.PW_DIR+'/x.js')('playwright-core');
const dir='../../../../apps/web/src/themes/starter/';const css=fs.readFileSync('../../../../apps/web/src/design/tokens.css','utf8'),kit=fs.readFileSync('kit.css','utf8').replace(/@font-face\{[^}]*\}/g,'');
const L=[['Nightfall','dark',{}],['Nightfall','light',{}]];
for(const f of fs.readdirSync(dir)){const d=JSON.parse(fs.readFileSync(dir+f));for(const s of ['dark','light'])if(d[s])L.push([d.name,s,d[s].tokens||{}]);}
const tk=fs.readFileSync(dir+'../tokens.ts','utf8');for(const m of tk.matchAll(/builtIn\('([\w-]+)', '(dark|light)', \{([^}]*)\}/g))L.push([m[1],m[2],Object.fromEntries([...m[3].matchAll(/'?([\w-]+)'?: '(#[0-9a-f]{6})'/g)].map(x=>[x[1],x[2]]))]);
const b=await chromium.launch({executablePath:process.env.CHROME});const p=await b.newPage();
// Run in this folder: PW_DIR=<folder with playwright-core> CHROME=<browser> node contrast.mjs
// name, ink, [layers from the bottom up], floor
const need='var(--need)',card='var(--card)',s0='var(--surface-0)',gr='var(--ground)';
const mixI=(h,n)=>`color-mix(in srgb,${h} ${n}%,var(--text))`,tint=(h,n)=>`color-mix(in srgb,${h} ${n}%,transparent)`;
const P=[['text on card','var(--text)',[card],4.5],['muted on card','var(--mut)',[card],4.5],['muted on canvas','var(--mut)',[s0],4.5],['muted in the bar','var(--mut)',[gr],4.5],['muted in a field','var(--mut)',['var(--inset)'],4.5],['muted on a soft chip','var(--mut)',[card,'var(--soft)'],4.5],['muted on the chosen row','var(--mut)',[s0,'var(--pick)'],4.5],['muted on a soft button','var(--mut)',[card,'var(--soft2)'],4.5],
['amber fill, ink','var(--nink)',['var(--nfill)'],4.5],['amber edge beside the card',need,[card],3],['amber edge beside the bar',need,[gr],3],['amber text on card',need,[card],4.5],['amber line round a card',`color-mix(in srgb,${need} 70%,transparent)`,[s0],3],
['working text on card','var(--work)',[card],4.5],['finished text on card','var(--ok)',[card],4.5],['failed text on card','var(--bad)',[card],4.5],['idle ring on card','var(--state-idle)',[card],3],['away ring on card','var(--state-unknown)',[card],3],['red button text','var(--bad)',[card,tint('var(--bad)',13)],4.5],['red notice text',mixI('var(--bad)',80),[card,tint('var(--bad)',10)],4.5],
['main button text, start','var(--on-brand)',['var(--brand-from)'],4.5],['main button text, middle','var(--on-brand)',['color-mix(in srgb,var(--brand-from),var(--brand-to))'],4.5],['main button text, end','var(--on-brand)',['var(--brand-to)'],4.5],['tinted button text',mixI('var(--accent)',72),[card,tint('var(--accent)',17)],4.5],['accent icon on the chosen row','var(--accent)',[gr,'var(--pick)'],3],['unread badge','var(--on-accent)',['var(--accent)'],4.5],
['meter fill on its track','var(--accent)',[card,'var(--soft2)'],3],['amber meter on its track',need,[card,'var(--soft2)'],3],['red meter on its track','var(--bad)',[card,'var(--soft2)'],3],['progress on its track','var(--ok)',[card,'var(--soft2)'],3],['switch off, knob','var(--mut)',[card,'var(--soft2)'],3],
['red button, filled','var(--surface-0)',['var(--bad)'],4.5],['muted on a request card','var(--mut)',[`color-mix(in srgb,${need} 6%,var(--card))`],4.5],['muted in the red question','var(--mut)',[`color-mix(in srgb,var(--bad) 11%,${card})`],4.5],['red bar on its track','var(--bad)',[s0,'var(--soft2)'],3],
...['violet','teal','sky','mint','slate'].map(h=>[`label ${h}`,mixI(`var(--agent-${h})`,70),[card,tint(`var(--agent-${h})`,15)],4.5])];
const res=[];
for(const [name,s,t] of L){const base=Object.fromEntries([...css.matchAll(s==='dark'?/:root[^{]*\{([^}]*)\}/g:/(?::root[^{]*|\[data-theme='light'\])\s*\{([^}]*)\}/g)].flatMap(m=>[...m[1].matchAll(/--([\w-]+):\s*(#[0-9a-f]{6})/g)].map(x=>[x[1],x[2]])));
 const all={...base,...Object.fromEntries(Object.entries(t).filter(([,v])=>/^#/.test(v)))};const d=!t['surface-0']?{}:deriveColours(all,s,name==='high-contrast');const vars=Object.entries({...t,...d}).map(([k,v])=>`--${k}:${v}`).join(';');
 await p.setContent(`<html data-theme="${s}" style="${vars.replace(/"/g,"'")}"><style>${css}</style><style>${kit}</style><body></body></html>`);
 res.push([name,s,await p.evaluate(P=>{const c=document.createElement('canvas');c.width=c.height=1;const x=c.getContext('2d',{willReadFrequently:true});const e=document.createElement('i');document.body.append(e);
  const paint=l=>{x.fillStyle='#000';x.fillRect(0,0,1,1);for(const v of l){e.style.color='';e.style.color=v;x.fillStyle=getComputedStyle(e).color;x.fillRect(0,0,1,1)}return [...x.getImageData(0,0,1,1).data].slice(0,3)};
  const lum=c=>{const [r,g,b]=c.map(v=>(v/=255)<=.04045?v/12.92:((v+.055)/1.055)**2.4);return .2126*r+.7152*g+.0722*b};
  return P.map(([n,ink,l,f])=>{const a=lum(paint([...l,ink])),b=lum(paint(l));return (Math.max(a,b)+.05)/(Math.min(a,b)+.05)})},P)]);}
await b.close();fs.writeFileSync('contrast.json',JSON.stringify({P:P.map(x=>[x[0],x[3]]),res}));
console.log(L.length,'themes');P.forEach(([n,,,f],i)=>{const bad=res.filter(r=>r[2][i]<f);const lo=res.reduce((a,r)=>r[2][i]<a[2][i]?r:a);console.log(n.padEnd(32),f,'lowest',lo[2][i].toFixed(2),lo[0],lo[1],'| under:',bad.length,bad.slice(0,6).map(r=>`${r[0]}/${r[1][0]} ${r[2][i].toFixed(2)}`).join(', '))});
