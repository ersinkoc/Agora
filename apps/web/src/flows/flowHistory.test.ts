import { readFileSync } from 'node:fs';
import { FluentBundle, FluentResource } from '@fluent/bundle';
import { describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { duplicateFlowStop, FLOW_HISTORY_WORDS, flowHistoryLine } from './flowHistory';

const K = agora.v1.TaskHistoryKind;
const row = (text: string, extra = {}) => ({ kind: K.TASK_HISTORY_KIND_FLOW_STEP, text, actorAgentId: 'flow:release', ...extra });
const text = (word: string, count = '2', step = 'check.tests') => `${step} · ${word} · went back ${count}`;

describe('saved flow history', () => {
  it('covers every word the shared writer lists in both locales, including a future not_delivered entry', () => {
    // This file belongs to the Rust writer. Do not copy its list here: adding a writer word must require window/TUI text too.
    const written = readFileSync('../../crates/agora-mesh/src/flow-words.txt', 'utf8').trim().split(/\r?\n/);
    expect(written.length).toBeGreaterThan(0);
    for (const lang of ['en', 'tr']) {
      const bundle = new FluentBundle(lang);
      expect(bundle.addResource(new FluentResource(readFileSync(`../../locales/${lang}/web.ftl`, 'utf8')))).toEqual([]);
      for (const word of [...written, 'not_delivered']) {
        expect(Object.hasOwn(FLOW_HISTORY_WORDS, word), word).toBe(true);
        const line = flowHistoryLine(row(text(word)));
        expect(line?.key, word).toBe(`flow-word-${word}`);
        const message = bundle.getMessage(line!.key);
        expect(message?.value, `${lang}/${word}`).toBeTruthy();
        expect(bundle.formatPattern(message!.value!), `${lang}/${word}`).not.toContain('flow-word-');
      }
      for (const key of ['flow-word-unknown', 'flow-word-step', 'flow-word-went-back']) {
        const message = bundle.getMessage(key);
        expect(message?.value, `${lang}/${key}`).toBeTruthy();
        expect(bundle.formatPattern(message!.value!, { n: 1, step: 'saved-step' })).not.toContain('flow-word-');
      }
    }
  });

  it('uses the literal saved step only when it helps, without consulting a current flow graph', () => {
    expect(flowHistoryLine(row(text('given')))).toEqual({ key: 'flow-word-given', stepId: 'check.tests', wentBack: 2 });
    expect(flowHistoryLine(row(text('taken', '0')))).toEqual({ key: 'flow-word-taken', stepId: undefined, wentBack: 0 });
    expect(flowHistoryLine(row(text('set_aside')))?.key).toBe('flow-word-set_aside');
    expect(flowHistoryLine(row(text('new_word')))).toEqual({ key: 'flow-word-unknown', wentBack: 2 });
    expect(flowHistoryLine(row(text('passed', '4294967295', '0' + 'a'.repeat(63))))?.wentBack).toBe(4294967295);
  });

  it.each(['', 'passed', text('passed') + '\n', '\n' + text('passed'), text('passed', '-1'), text('passed', '01'),
    text('passed', '4294967296'), text('passed', '999999999999999999999999'), text('passed', '1', 'A'),
    text('passed', '1', '<img>'), text('passed', '1', 'a'.repeat(65)), text('passed', '1.5'), 'x · passed · went back 2 trailing'])
  ('keeps a neutral visible sentence for malformed flow data: %j', value => {
    expect(flowHistoryLine(row(value))).toEqual({ key: 'flow-word-unknown', wentBack: 0 });
  });

  it('recognises REOPENED only for a complete flow line with a flow actor; ordinary notes retain their text', () => {
    const kind = K.TASK_HISTORY_KIND_REOPENED;
    expect(flowHistoryLine(row(text('reopened'), { kind }))?.key).toBe('flow-word-reopened');
    expect(flowHistoryLine(row(text('reopened'), { kind, actorAgentId: 'node/agent-1' }))).toBeUndefined();
    expect(flowHistoryLine(row('My next round', { kind }))).toBeUndefined();
    expect(flowHistoryLine(row(text('reopened'), { kind: K.TASK_HISTORY_KIND_EDITED }))).toBeUndefined();
  });

  it('collapses only an immediately adjacent duplicate blocked stop of the same flow, step and back count', () => {
    const blocked = row(text('blocked'));
    expect(duplicateFlowStop(blocked, { ...blocked })).toBe(true);
    for (const other of [undefined, row(text('blocked'), { actorAgentId: 'flow:other' }), row(text('blocked', '3')),
      row(text('blocked', '2', 'other')), row(text('unknown')), row('malformed'), row(text('passed')),
      row(text('blocked'), { kind: K.TASK_HISTORY_KIND_REOPENED }), row(text('blocked'), { actorAgentId: 'node/agent-1' })]) {
      expect(duplicateFlowStop(other, blocked)).toBe(false);
    }
  });
});
