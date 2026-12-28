// Original, hand-authored vector companions. No runtime package or provider artwork.
// Classic script deliberately supports opening index.html directly from disk.
globalThis.AgentCharacters = [
  { id: 'visor', name: 'Vizör', emoji: '🤖', family: 'Codex', color: '--agent-sky',
    shell: '<path d="M12 25H8v15h4m40-15h4v15h-4"/><rect x="12" y="13" width="40" height="40" rx="10"/>',
    face: '<rect x="16" y="26" width="32" height="22" rx="8"/>' },
  { id: 'pilot', name: 'Pilot', emoji: '🧑‍🚀', family: 'Claude Code', color: '--agent-rose',
    shell: '<rect x="6" y="24" width="10" height="18" rx="5"/><rect x="48" y="24" width="10" height="18" rx="5"/><ellipse cx="32" cy="32" rx="21" ry="23"/>',
    face: '<ellipse cx="32" cy="36" rx="17" ry="13"/>' },
  { id: 'scout', name: 'Keşifçi', emoji: '👾', family: 'WrongStack', color: '--agent-violet',
    shell: '<path d="M30 7h4v12h-4z"/><circle cx="32" cy="7" r="4"/><path d="M15 34a17 17 0 0 1 34 0v15a5 5 0 0 1-5 5H20a5 5 0 0 1-5-5Z"/>',
    face: '<rect x="19" y="28" width="26" height="22" rx="11"/>' },
  { id: 'orb', name: 'Küre', emoji: '🛸', family: 'Antigravity', color: '--agent-teal',
    shell: '<path d="m14 30-9-5v12l10 8m35-15 9-5v12l-10 8"/><circle cx="32" cy="33" r="22"/>',
    face: '<ellipse cx="32" cy="36" rx="17" ry="14"/>' },
  { id: 'console', name: 'Konsol', emoji: '💻', family: 'OpenCode', color: '--agent-slate',
    shell: '<path d="M32 13h16a6 6 0 0 1 6 6v28a7 7 0 0 1-7 7H17a7 7 0 0 1-7-7V28a7 7 0 0 1 7-7h9v-2a6 6 0 0 1 6-6Z"/>',
    face: '<rect x="15" y="28" width="34" height="21" rx="5"/>' },
  { id: 'spark', name: 'Kıvılcım', emoji: '✨', family: 'Diğer ajanlar', color: '--agent-mint',
    shell: '<path d="M32 5c7 0 8 13 13 17s14 4 14 11-10 9-14 13-6 13-13 13-9-10-13-14S5 40 5 33s10-9 14-13S25 5 32 5Z"/>',
    face: '<ellipse cx="32" cy="35" rx="17" ry="12"/>' },
];

globalThis.CharacterArt = {
  // The same shell survives every expression: identity never changes with state.
  body(character, state = 'idle') {
    let eyes = '<path d="M25 33v4m14-4v4"/>';
    if (state === 'done') eyes = '<path d="M22 35q3-5 6 0m8 0q3-5 6 0"/>';
    if (state === 'failed') eyes = '<path d="m23 34 5 2m8 0 5-2"/>';
    if (state === 'blocked') eyes = '<path d="M25 32v6m14-6v6"/>';
    if (character.id === 'scout') eyes = state === 'done'
      ? '<path d="M27 35q5-7 10 0"/>'
      : '<circle cx="32" cy="35" r="4" fill="var(--character-eye,#fff9ee)" stroke="none"/>';
    const mouth = state === 'blocked' ? 'M30 43h4' : state === 'failed' ? 'M28 44h8' : 'M28 42q4 4 8 0';
    return `<g fill="var(--character-shell,currentColor)">${character.shell}</g><g fill="var(--character-ink,#202633)">${character.face}</g><g fill="none" stroke="var(--character-eye,#fff9ee)" stroke-width="3" stroke-linecap="round">${eyes}<path d="${mouth}" stroke-width="2.5"/></g>`;
  },
  svg(character, state = 'idle') {
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" fill="none">${this.body(character, state)}</svg>`;
  },
};
