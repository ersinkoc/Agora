// @vitest-environment jsdom
import { Terminal } from '@xterm/xterm';
import { expect, it } from 'vitest';
import { type Drawn, SchemeReport, drawnOf } from './schemeReport';

function terminal() {
  const term = new Terminal({ allowProposedApi: true });
  const said: string[] = [];
  const now = { drawn: 'dark' as Drawn };
  const report = new SchemeReport(() => now.drawn, (d) => said.push(d));
  report.register(term.parser);
  return { term, said, now, report, write: (s: string) => new Promise<void>((done) => term.write(s, done)) };
}

it('a program that asks hears which of the two is drawn', async () => {
  const t = terminal();
  await t.write('\x1b[?996n');
  t.now.drawn = 'light';
  await t.write('\x1b[?996n');
  expect(t.said).toEqual(['\x1b[?997;1n', '\x1b[?997;2n']);
});

it('only a program that asked to be told hears of a change, once, and not of one within the same side', async () => {
  const t = terminal();
  t.now.drawn = 'light';
  t.report.repainted();
  expect(t.said).toEqual([]);
  await t.write('\x1b[?2031h');
  expect(t.said).toEqual([]);
  t.report.repainted();
  t.now.drawn = 'dark';
  t.report.repainted();
  t.report.repainted();
  expect(t.said).toEqual(['\x1b[?997;1n']);
  await t.write('\x1b[?2031l');
  t.now.drawn = 'light';
  t.report.repainted();
  expect(t.said).toHaveLength(1);
});

it('says that it knows the mode, and whether it is on, and leaves the question about another mode to the terminal', async () => {
  const t = terminal();
  const answers: string[] = [];
  t.term.onData((d) => answers.push(d));
  await t.write('\x1b[?2031$p\x1b[?2031h\x1b[?2031$p\x1b[?2004$p');
  expect(t.said).toEqual(['\x1b[?2031;2$y', '\x1b[?2031;1$y']);
  expect(answers).toEqual(['\x1b[?2004;2$y']);
});

it('a full reset ends it, and the other modes and questions of a sequence still reach the terminal', async () => {
  const t = terminal();
  const answers: string[] = [];
  t.term.onData((d) => answers.push(d));
  await t.write('\x1b[?2031;2004h\x1b[?6n\x1b[5n');
  expect(t.term.modes.bracketedPasteMode).toBe(true);
  expect(answers).toEqual(['\x1b[?1;1R', '\x1b[0n']);
  await t.write('\x1bc');
  t.now.drawn = 'light';
  t.report.repainted();
  expect(t.said).toEqual([]);
});

it('takes the middle between black and white', () => {
  expect(['#0b0d16', '#767676', '#8a8a8a', '#f5f6fb', '#ffffff', '#0000ff', '#ffff00', 'none'].map(drawnOf)).toEqual(['dark', 'dark', 'light', 'light', 'light', 'dark', 'light', 'dark']);
});
