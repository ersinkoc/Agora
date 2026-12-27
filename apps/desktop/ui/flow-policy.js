const { invoke } = window.__TAURI__.core;
const form = document.getElementById('flow-form');
const save = document.getElementById('save');
const result = document.getElementById('result');
const choices = form.elements.namedItem('mode');

invoke('flow_settings_form').then(({ tag, snapshot, machine, text }) => {
  document.documentElement.lang = tag;
  document.title = text.title;
  document.getElementById('machine').textContent = machine;
  for (const element of document.querySelectorAll('[data-flow-text]')) {
    element.textContent = text[element.dataset.flowText];
  }
  if (!snapshot) {
    result.textContent = text.failed;
    return;
  }
  let current = snapshot;
  let saving = false;
  choices.value = current.mode;
  form.hidden = false;
  form.addEventListener('change', () => {
    save.disabled = saving || choices.value === current.mode;
    result.textContent = '';
  });
  form.addEventListener('submit', async (event) => {
    event.preventDefault();
    if (save.disabled) return;
    saving = true;
    save.disabled = true;
    for (const choice of choices) choice.disabled = true;
    try {
      current = await invoke('save_flow_settings', { revision: current.revision, mode: choices.value });
      result.textContent = text.saved;
    } catch (code) {
      if (code === 'changed') {
        result.textContent = text.changed;
        return;
      }
      result.textContent = text.last_confirmed + ' · ' + text[current.mode];
    }
    saving = false;
    for (const choice of choices) choice.disabled = false;
    save.disabled = choices.value === current.mode;
  });
}).catch(() => {
  // The packaged window lost its local machine or hub before it could open.
  // Leave the form closed, with no possible Save.
  window.close();
});
