// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { ClosedSummary } from './ClosedSummary';

// t-13964 (seen in t-13780's walk C pictures): on the phone an ended chat agent's summary said "Resume brings it back … picks up its
// conversation" while its only button said "Start again", and "Its terminal is gone" for an agent that has no terminal.

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const agent = (over: Partial<AgentTileModel>): AgentTileModel => ({ id: 'n/a', machineId: 'n', name: 'one', accent: '#fff', machine: 'm', workspace: '/w', state: 'finished', preview: '', closed: true, ...over });
const note = (a: AgentTileModel, onResume?: () => void) => {
  act(() => root.render(<ClosedSummary agent={a} now={1} onDismiss={() => {}} onResume={onResume} />));
  return host.textContent ?? '';
};

it('names Resume only where its button is', () => {
  const resumable = agent({ terminal: true, restartable: { resumable: true } as AgentTileModel['restartable'] });
  expect(note(resumable, () => {})).toContain('Resume brings it back');
  expect(note(resumable)).not.toContain('Resume brings it back');
  expect(note(resumable)).toContain('Its terminal has closed. This is what it left behind.');
});

it('does not speak of a terminal for an agent that works through requests', () => {
  const chat = note(agent({ terminal: false }));
  expect(chat).toContain('It has ended. This is what it left behind.');
  expect(chat).not.toContain('terminal');
  expect(note(agent({ terminal: true }))).toContain('Its terminal has closed. This is what it left behind.');
});

it('an interrupted agent names Resume, Stop or Start again only where their buttons are', () => {
  const interrupted = agent({ terminal: false, interrupted: { resumable: true, stillRunning: false } as AgentTileModel['interrupted'] });
  expect(note(interrupted, () => {})).toContain('Resume');
  const phone = note(interrupted);
  expect(phone).toContain('It was running when its machine stopped.');
  expect(phone).not.toContain('Resume');
  expect(note(agent({ interrupted: { resumable: false, stillRunning: true } as AgentTileModel['interrupted'] }))).not.toContain('Stop it first');
});

it("a chat agent's Resume note does not speak of a terminal either", () => {
  const chat = note(agent({ terminal: false, restartable: { resumable: true } as AgentTileModel['restartable'] }), () => {});
  expect(chat).toContain('Resume brings it back');
  expect(chat).not.toContain('terminal');
});
