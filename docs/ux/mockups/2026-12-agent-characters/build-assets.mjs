// Rebuild the distributable static and working SVGs; no dependencies.
import './characters.js';
import { mkdirSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const root = new URL('./', import.meta.url);
const palettes = ['#7da7e8', '#e89a79', '#ba9ae7', '#72c5ce', '#8ecbab', '#e4a0ce'];
const motion = '<style>@keyframes work{50%{transform:translateY(-1px)}}.body{animation:work 2.4s ease-in-out infinite}@media(prefers-reduced-motion:reduce){.body{animation:none}}</style>';
mkdirSync(new URL('svg/', root), { recursive: true });
const manifest = globalThis.AgentCharacters.map((character, i) => {
  const body = globalThis.CharacterArt.body(character);
  const open = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" fill="none" color="${palettes[i]}">`;
  writeFileSync(new URL(`svg/${character.id}.svg`, root), `${open}${body}</svg>\n`);
  writeFileSync(new URL(`svg/${character.id}-working.svg`, root), `${open}${motion}<g class="body">${body}</g></svg>\n`);
  return { id: character.id, emoji: character.emoji, svg: `svg/${character.id}.svg`, working: `svg/${character.id}-working.svg` };
});
writeFileSync(new URL('manifest.json', root), `${JSON.stringify({ version: 1, characters: manifest }, null, 2)}\n`);
console.log(`Wrote ${manifest.length * 2} SVGs and manifest in ${fileURLToPath(root)}`);
