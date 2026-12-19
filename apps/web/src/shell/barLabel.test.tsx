// @vitest-environment jsdom
// t-6672 (the Turkish pass over the window): the icon bar's Needs you label is a short word, because the full name ("Sizi bekleyenler") was
// cut to "Sizi bekle…" in the bar's 76 px; the full name stays the icon's hover name and its accessible name.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { forgetLoaded } from '../layout/store';
import { demoSource } from '../terminal/source';
import { Console } from '../components/Console';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

const agent = (id: string): AgentTileModel =>
  ({ id, name: `claude · ${id}`, accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', state: 'working', preview: '', terminal: true });

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  vi.useFakeTimers();
  localStorage.clear();
  localStorage.setItem('agora.shell.place', 'agents');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  forgetLoaded();
  localStorage.clear();
  vi.useRealTimers();
});

const draw = () => act(() => root.render(<Console agents={[agent('n1/a')]} machines={[]} approvals={[]} messages={[]}
  terminalFor={() => demoSource('x')} onOpen={() => {}} link="live" />));
const needs = () => [...host.querySelectorAll<HTMLButtonElement>('nav.shell-bar button')].find((b) => b.querySelector('svg') && b.title === t('attention-title'));

describe('the icon bar names the Needs you place in a word that fits', () => {
  for (const [lang, full, short] of [['en', 'Needs you', 'Needs you'], ['tr', 'Sizi bekleyenler', 'Bekleyen']] as const) {
    it(`${lang}: "${short}" under the icon, "${full}" as its hover and accessible name`, () => {
      setLanguage(lang);
      draw();
      const b = needs();
      expect(b?.querySelector('em')?.textContent).toBe(short);
      expect(b?.title).toBe(full);
      expect(b?.getAttribute('aria-label')).toBe(full);
    });
  }
});
