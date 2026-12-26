// kind|hue|state|name|en|tr|machine|branch|context %|time
const AG=[['checkout-api','violet',[
['codex','violet','need','codex · violet','Wants to change src/orders/write.rs','src/orders/write.rs dosyasını değiştirmek istiyor','build-server-frankfurt','order-keys',71,'2 min',12],
['claude','teal','work','claude · teal','Running the provider timeout tests, 3 of 5 subtasks accepted','Sağlayıcı zaman aşımı testlerini çalıştırıyor, 5 alt görevin 3’ü onaylandı','Laptop','checkout-timeouts',62,'41 min',7],
['opencode','mint','work','opencode · mint','Load test: 1,430 orders a minute so far','Yük testi: şimdilik dakikada 1.430 sipariş','workstation','load-2000',38,'1 h',2]]],
['mobile-app','teal',[
['claude','sky','need','claude · sky','Asks: which of the two date formats should stay?','Soruyor: iki tarih biçiminden hangisi kalsın?','Laptop','date-format',88,'9 min',4],
['gemini','violet','done','gemini · violet','Finished: offline cart survives a restart','Bitti: çevrimdışı sepet yeniden başlatınca duruyor','studio-pc','offline-cart',45,'12 min',9]]],
['storefront-web','sky',[
['claude','rose','work','claude · rose','Writing the size guide for screen readers','Beden kılavuzunu ekran okuyucular için yazıyor','workstation','size-guide',24,'18 min',3],
['codex','sky','done','codex · sky','Finished: images are cached for a day','Bitti: resimler bir gün önbellekte kalıyor','studio-pc','image-cache',54,'26 min',1]]]];
const SN={work:[w('Working','Çalışıyor'),'--work'],need:[w('Needs you','Sizi bekliyor'),'--need'],done:[w('Finished','Bitti'),'--ok'],idle:[w('Idle','Boşta'),'--state-idle'],fail:[w('Failed','Hata'),'--bad']};
const cx=n=>`<span class="cx"><i class="${n>=80?'hi':''}" style="width:${n}%"></i></span>`;
const acard=(a,on)=>{const [k,h,s,n,en,tr,m,b,c,t,f]=a;return `<article class="ac ${s==='need'?'need':''} ${on?'on':''}"><div class="row">${av(k,h,s,30)}<div class="grow"><div class="row" style="gap:6px"><b class="cut">${n}</b><span class="t end">${age(t)}</span></div><div class="t cut"><span style="color:var(${SN[s][1]});font-weight:600">${SN[s][0]}</span> · ${m}</div></div></div><div class="d">${w(en,tr)}</div>${s==='need'?`<div class="row" style="gap:6px">${en.startsWith('Asks')?`<span class="btn s need">${w('Answer','Yanıtla')}</span>`:`<span class="btn s need">${w('Review','İncele')}</span><span class="btn s soft">${w('Deny','Reddet')}</span>`}</div>`:`<div class="f"><span class="grow">${I('branch')}<span class="cut">${b}</span></span><span>${I('diff')}${f}</span><span title="context">${cx(c)}${PC(c)}</span></div>`}</article>`};
const oneline=[['claude','slate','idle','claude · slate','22 min'],['wrongstack','teal','idle','wrongstack · teal','1 h'],['codex','mint','done','codex · mint','2 h']];
const alist=(ph)=>`<div class="alh"><div class="row"><h1 class="grow" style="${ph?'font-size:24px':''}">${w('Agents','Ajanlar')} <span class="mut" style="font-weight:500">30</span></h1><span class="btn main ${ph?'':'s'}">${I('plus')}${w('Start an agent','Ajan başlat')}</span></div>
<div class="stf">${[['need',3],['work',14],['done',5],['idle',8]].map(([s,c])=>`<a style="--h:var(${SN[s][1]})"><b>${c}</b><span class="cut">${s==='need'?w('Needs you','Bekliyor'):SN[s][0]}</span></a>`).join('')}</div>
<div class="field" style="background:var(--card);height:${ph?38:32}px">${I('search')}<span class="cut">${w('Find an agent, branch or machine','Ajan, dal ya da makine bulun')}</span></div>
<div class="vw"><span class="drop"><span>${w('Group','Grup')}</span><b style="font-weight:650">${w('Project','Proje')}</b>${I('chevron','dn')}</span><span class="drop"><span>${w('View','Görünüm')}</span><b style="font-weight:650">${w('Card','Kart')}</b>${I('chevron','dn')}</span></div></div>`;
const groups=(o=AG)=>o.map(([p,h,l],i)=>`<div class="gh ${i===1?'ghc':''}" style="${hue(h)}">${I('chevron','dn2')}<span class="dot"></span><span class="grow cut">${p}</span><span class="count">${[8,5,6][i]}</span><span class="mut">${I('plus')}</span></div>${l.map((a,j)=>acard(a,i===0&&j===1)).join('')}${i===0?oneline.slice(0,2).map(([k,hh,s,n,t])=>`<div class="a1">${av(k,hh,s,24)}<b class="grow cut">${n}</b><span class="t">${SN[s][0]} · ${age(t)}</span></div>`).join(''):''}`).join('');
const phead=(k,h,s,n,t,on,more='')=>`<div class="phd">${av(k,h,s,34)}<div class="grow"><h2 class="cut">${n}</h2><div class="cut" style="font-size:12.5px;color:var(--mut)"><span style="color:var(${SN[s][1]});font-weight:600">${SN[s][0]}</span> · ${t}</div></div><div class="seg">${[['terminal',w('Terminal','Terminal')],['chat',w('Chat','Sohbet')],['folder',w('Files','Dosyalar')],['diff',w('Changes','Değişiklikler')]].map(([i,l],x)=>`<b class="${x===on?'on':''}">${I(i)}${more?(x===on?l:''):l}${x===3&&!more?' <span class="count">7</span>':''}</b>`).join('')}</div>${s==='work'?`<span class="btn plain ${more?'icon':''}"><i class="stp"></i>${more?'':w('Stop','Durdur')}</span>`:''}<span class="btn icon plain">${I('more')}</span></div>`;
const facts=(l)=>`<div class="fct">${l.map(([i,t])=>`<span class="chip">${i==='cx'?cx(parseInt(t.replace(/\D/g,''))):I(i)}${t}</span>`).join('')}</div>`;
const G=s=>`<span style="color:var(--ok)">${s}</span>`,M=s=>`<span class="mut">${s}</span>`;
const term=()=>`<div class="trm"><div>${M('⏺')} <b>Read</b>(src/provider/client.rs)
${M('  ⎿')}  ${M('214 lines')}

${M('⏺')} ${w('The budget is read once at start, so a slow first byte eats all of it. I set one deadline for the whole call.','Süre başta bir kez okunuyor; geç gelen ilk bayt hepsini tüketiyor. Tüm çağrı için tek süre koyuyorum.')}

${M('⏺')} <b>Bash</b>(git log --oneline -3 -- src/provider)
${M('  ⎿')}  8f1c2aa retry: keep the key across attempts
      41d90be provider: name the slow phase in the log
      c07e513 provider: one client per region

${M('⏺')} ${w('The provider stub now answers after 30 s. I run the five timeout cases again.','Sağlayıcı taklidi artık 30 sn sonra yanıt veriyor. Beş zaman aşımı durumunu yeniden çalıştırıyorum.')}

${M('⏺')} <b>Bash</b>(cargo test -p checkout --test provider_timeouts)
${M('  ⎿')}  running 5 tests
      test hangs_before_headers ... ${G('ok')}
      test hangs_mid_body ... ${G('ok')}
      test answers_after_deadline ... ${G('ok')}
      test retry_keeps_the_same_key ... ${M('running')}
      test cart_is_released_once ... ${M('waiting')}

${M('⏺')} <b>Update</b>(src/provider/client.rs)
${M('  ⎿')}  ${G('+ let deadline = Instant::now() + self.budget;')}
      ${G('+ let reply = timeout_at(deadline, self.send(req)).await??;')}
      <span style="color:var(--bad)">- let reply = self.send(req).await?;</span>

${M('⏺')} ${w('Three of five are through. While the retry case runs I read how the cart is released.','Beşte üçü geçti. Yineleme durumu çalışırken sepetin nasıl bırakıldığını okuyorum.')}

<span style="color:var(--accent)">✳</span> ${M(w('Working… (41 min · esc to interrupt)','Working… (41 min · esc to interrupt)'))}

<span style="color:var(--accent)">❯</span> <span style="background:var(--text);color:transparent">_</span></div></div>`;
const chat=()=>`<div class="cht"><div class="me">${w('Give every write to the order service its own key.','Sipariş hizmetine her yazma kendi anahtarını alsın.')}</div><div>${w('Four of six writes have a key. The fifth is in <b>write.rs</b>; I need to change that file.','Altı yazmadan dördünün anahtarı var. Beşincisi <b>write.rs</b> içinde; o dosyayı değiştirmem gerekiyor.')}</div><div class="ask"><div class="row"><span class="tile" style="--h:var(--need)">${I('pencil')}</span><div><b style="font-weight:650">${w('Wants to change a file','Bir dosyayı değiştirmek istiyor')}</b><div class="mut" style="font-size:12.5px">src/orders/write.rs</div></div></div><pre>${G('+ let key = order.write_key(attempt);')}
<span style="color:var(--bad)">- let key = Uuid::new_v4();</span></pre><div class="row"><span class="btn need">${w('Allow','İzin ver')}</span><span class="btn soft">${w('Deny','Reddet')}</span><span class="btn quiet">${w('Whole request','İsteğin tümü')}</span></div></div></div><div class="cmp"><span>${w('Write to codex · violet','codex · violet’e yazın')}</span><div class="row"><span class="btn s icon soft">${I('plus')}</span><span class="btn s soft">gpt-6 · ${w('high','yüksek')}${I('chevron','dn')}</span><span class="btn s icon main end">${I('chevron','up')}</span></div></div>`;
const tabsT=`<div class="tst"><a class="on">${av('claude','teal','work',22)}claude · teal<span class="mut">${I('close')}</span></a><a>${av('codex','violet','need',22)}codex · violet</a><a>${av('gemini','violet','done',22)}gemini · violet</a><span class="btn s quiet">${I('plus')}</span><span class="btn s plain end">${I('split')}${w('Split','Böl')}${I('chevron','dn')}</span></div>`;
function agentsA(f){const one=`<section class="pane">${phead('claude','teal','work','claude · teal',w('41 min · task #1029','41 dk · görev #1029'),0,f?1:'')}${facts(f?[['machine','Laptop'],['branch','checkout-timeouts'],['cx',w('62% context','Bağlam %62')]]:[['folder','checkout-api'],['machine','Laptop'],['branch','checkout-timeouts'],['bolt','opus · '+w('high','yüksek')],['cx',w('62% context','Bağlam %62')],['lock',w('Confined','Sınırlı')]])}${term()}</section>`;
return `<div class="a ${f?'fold':''}">${navA('agents','',f)}<main class="main"><div class="ag"><aside class="al">${alist()}<div class="gl">${groups()}</div></aside><div class="pn1">${tabsT}<div class="panes" style="grid-template-columns:${f?'minmax(0,1.25fr) minmax(0,1fr)':'1fr'}">${one}${f?`<section class="pane">${phead('codex','violet','need','codex · violet',w('2 min','2 dk'),1,1)}${chat()}</section>`:''}</div></div></div></main></div>`}
function agentsP(){return `<div class="ph">${alist(1)}<div class="gl">${groups()}</div>${barP('agents')}</div>`}
