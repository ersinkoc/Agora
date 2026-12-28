/* Mockup controls only. All data is local, fictional and never persisted. */
(() => {
  const characters = globalThis.AgentCharacters;
  const states = [['working', 'Çalışıyor'], ['blocked', 'Sizi bekliyor'], ['done', 'Tamamlandı'], ['idle', 'Hazır'], ['failed', 'Hata']];
  const modes = [['character', 'Karakter'], ['emoji', 'Emoji'], ['logo', 'Logo']];
  const providers = { visor: '../../../../manifests/agents/registry/icons/codex-acp.svg', pilot: '../../../../manifests/agents/registry/icons/claude-acp.svg', scout: '../../../../manifests/agents/icons/wrongstack.svg', orb: '../../../../manifests/agents/registry/icons/gemini.svg', console: '../../../../manifests/agents/registry/icons/opencode.svg' };
  const reduce = matchMedia('(prefers-reduced-motion: reduce)');
  const query = new URLSearchParams(location.search);
  let chosen = characters[0];
  let state = 'working';
  let mode = 'character';
  const $ = (id) => document.getElementById(id);

  function art(character, status = 'idle', appearance = 'character', ring = true) {
    const content = appearance === 'emoji' ? `<span class="unicode">${character.emoji}</span>`
      : appearance === 'logo' ? (providers[character.id] ? `<img class="provider" src="${providers[character.id]}" alt="">` : '<span class="unicode">?</span>')
      : `<svg viewBox="0 0 64 64" fill="none" aria-hidden="true"><g class="body">${globalThis.CharacterArt.body(character, status)}</g></svg>`;
    const outside = ring ? `<svg viewBox="0 0 64 64" style="position:absolute;inset:0" aria-hidden="true"><circle class="state-ring" cx="32" cy="32" r="30"/>${status === 'blocked' ? '<circle class="attention-dot" cx="53" cy="11" r="3"/>' : ''}</svg>` : '';
    return `<span class="art" data-state="${status}" style="color:var(${character.color})" aria-hidden="true">${content}${outside}</span>`;
  }

  function draw() {
    $('family').innerHTML = characters.map((c) => `<button class="character" type="button" data-character="${c.id}" aria-pressed="${c.id === chosen.id}">${art(c, 'idle', 'character', false)}<strong>${c.name}</strong><small>${c.family}</small></button>`).join('');
    $('hero').innerHTML = art(chosen, state);
    $('chosen-name').textContent = chosen.name;
    $('chosen-state').textContent = states.find(([id]) => id === state)[1];
    $('states').innerHTML = states.map(([id, name]) => `<button type="button" data-state-choice="${id}" aria-pressed="${id === state}">${name}</button>`).join('');
    $('modes').innerHTML = modes.map(([id, name]) => `<button type="button" data-mode="${id}" aria-pressed="${id === mode}">${name}</button>`).join('');
    $('context-list').innerHTML = [['Ajan listesi', 'Küçük bir kimlik, net bir isim.'], ['Konuşma', 'Yanıtın kimden geldiği hemen belli.'], ['Ekip kartı', 'Karakter ve durum birlikte.']].map(([place, detail], i) => `<div class="context-row">${art(chosen, state, mode, i !== 1)}<div><strong>${chosen.name} · 0${i + 1}</strong><p>${detail}</p></div><span class="place">${place}</span></div>`).join('');
    $('download-static').href = `svg/${chosen.id}.svg`;
    $('download-working').href = `svg/${chosen.id}-working.svg`;
  }

  function choose(selector, fn) {
    const before = document.activeElement?.dataset;
    const focus = before?.character ? ['character', before.character] : before?.stateChoice ? ['state-choice', before.stateChoice] : before?.mode ? ['mode', before.mode] : null;
    fn(selector);
    draw();
    if (focus) document.querySelector(`[data-${focus[0]}="${focus[1]}"]`)?.focus({ preventScroll: true });
  }
  $('family').addEventListener('click', (e) => { const b = e.target.closest('[data-character]'); if (b) choose(b.dataset.character, (id) => { chosen = characters.find((c) => c.id === id); }); });
  $('states').addEventListener('click', (e) => { const b = e.target.closest('[data-state-choice]'); if (b) choose(b.dataset.stateChoice, (id) => { state = id; }); });
  $('modes').addEventListener('click', (e) => { const b = e.target.closest('[data-mode]'); if (b) choose(b.dataset.mode, (id) => { mode = id; }); });

  function setTheme(theme) {
    document.documentElement.dataset.theme = theme;
    $('theme').textContent = theme === 'dark' ? 'Açık tema' : 'Koyu tema';
    $('theme').setAttribute('aria-pressed', String(theme === 'light'));
  }
  $('theme').addEventListener('click', () => setTheme(document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark'));
  function motion() {
    const disabled = reduce.matches || !$('motion').checked;
    document.body.classList.toggle('no-motion', disabled);
    $('motion').disabled = reduce.matches;
    $('motion-note').textContent = reduce.matches ? 'Sistem tercihi: hareket azaltıldı.' : '';
  }
  $('motion').addEventListener('change', motion);
  reduce.addEventListener('change', motion);
  setTheme(query.get('theme') === 'light' ? 'light' : 'dark');
  $('scales').innerHTML = characters.map((c) => `<div class="scale-sample" aria-label="${c.name}: 16, 24 ve 40 piksel">${[16, 24, 40].map((size) => `<span style="--art-size:${size}px">${art(c, 'idle', 'character', false)}</span>`).join('')}</div>`).join('');
  $('fleet').innerHTML = Array.from({ length: 30 }, (_, i) => { const c = characters[i % characters.length]; return `<div class="fleet-agent">${art(c, 'idle', 'character', false)}<span>${c.name} ${String(i + 1).padStart(2, '0')}</span></div>`; }).join('');
  draw();
  motion();
})();
