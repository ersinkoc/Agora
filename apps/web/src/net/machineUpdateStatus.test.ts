import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { getLanguage, languageReady, setLanguage, t } from '../i18n';
import type { MachineModel } from './view';
import { machineUpdateLine } from './machineUpdateStatus';

const now = 1_700_000_000_000;
const machine: MachineModel = { id: 'm', name: 'Box', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: now, build: '0.3.109' };
const updating = (stage: string, extra: Partial<MachineModel> = {}): MachineModel => ({ ...machine,
  update: { stage, version: '0.3.110', atMs: now - 1000, code: '' }, ...extra });
afterEach(() => setLanguage('en'));

describe.each(['en', 'tr'] as const)('All row update words in %s', language => {
  beforeEach(async () => { setLanguage(language); await languageReady(); expect(getLanguage()).toBe(language); });
  it.each(['downloading', 'verifying', 'restarting'])('names the release while %s, including policy updates', stage => {
    const m = updating(stage);
    const manual = machineUpdateLine(m, now, true);
    expect(manual?.kind).toBe('working');
    expect(manual?.text).toBe(t(`machine-list-update-${stage}`, { version: '0.3.110' }));
    expect(manual?.text).toContain('0.3.110');
    const words = { downloading: ['Downloading', 'indiriliyor'], verifying: ['Checking', 'denetleniyor'], restarting: ['Restarting', 'yeniden başlatılıyor'] };
    expect(manual?.text).toContain(words[stage as keyof typeof words][language === 'tr' ? 1 : 0]);
    expect(machineUpdateLine({ ...m, update: { ...m.update!, byPolicy: true } }, now, true)).toEqual(manual);
  });

  it('only names a running release the machine actually reported, retaining that fact when it goes away', () => {
    expect(machineUpdateLine(updating('done'), now, true)?.kind).toBe('unknown');
    const m = updating('restarting', { build: '0.3.110' });
    expect(machineUpdateLine(m, now, true)).toEqual({ kind: 'done', text: t('machine-update-done', { version: '0.3.110' }) });
    expect(machineUpdateLine({ ...m, online: false }, now, true)).toEqual({ kind: 'done', text: t('machine-list-update-last', { text: t('machine-update-done', { version: '0.3.110' }) }) });
    const confirmedThenAway = { ...m, online: false, update: { ...m.update!, startedSince: true } };
    expect(machineUpdateLine(confirmedThenAway, now, true)).toEqual({ kind: 'done', text: t('machine-list-update-last', { text: t('machine-update-done', { version: '0.3.110' }) }) });
    expect(machineUpdateLine({ ...m, online: false, update: { ...m.update!, stage: 'done' } }, now, true)?.kind).toBe('done');
    const newer = { ...m, build: '0.3.111' };
    expect(machineUpdateLine(newer, now, true)).toBeUndefined();
  });

  it('names a refusal and a put-back even if the old build value looks successful', () => {
    const m = updating('refused', { build: '0.3.110' });
    const refused = machineUpdateLine({ ...m, update: { ...m.update!, code: 'update.holder_incompatible' } }, now, true);
    expect(refused?.kind).toBe('failed');
    expect(refused?.text).toContain(t('machine-update-err-holder-incompatible'));
    expect(refused?.text).toContain('0.3.110');
    const putBack = machineUpdateLine(updating('put_back', { build: '0.3.110' }), now, true);
    expect(putBack).toEqual({ kind: 'failed', text: t('machine-update-put-back', { version: '0.3.110' }) });
  });

  it('removes a superseded record when the machine reports a strictly newer build, even while away', () => {
    for (const stage of ['downloading', 'verifying', 'restarting', 'refused', 'put_back', 'done']) {
      const m = updating(stage, { build: '0.3.111' });
      expect(machineUpdateLine(m, now, true), stage).toBeUndefined();
      expect(machineUpdateLine({ ...m, online: false }, now, false), stage).toBeUndefined();
    }
  });

  it('keeps an unknown outcome uncertain and supplies the release to a known refusal', () => {
    const m = updating('refused');
    const missing = machineUpdateLine({ ...m, update: { ...m.update!, code: 'update.not_available' } }, now, true);
    expect(missing?.text).toContain(t('machine-update-err-not-available', { version: '0.3.110' }));
    const uncertain = machineUpdateLine({ ...m, update: { ...m.update!, code: 'node.timeout' } }, now, true);
    expect(uncertain?.kind).toBe('unknown');
    expect(uncertain?.text).not.toContain(t('machine-update-err-offline'));
  });

  it('labels held data when either connection is lost without calling the update stopped', () => {
    const m = updating('restarting');
    const text = machineUpdateLine(m, now, true)!.text;
    const held = t('machine-list-update-last', { text });
    expect(machineUpdateLine({ ...m, online: false }, now, true)).toEqual({ kind: 'working', text: held });
    expect(machineUpdateLine(m, now, false)).toEqual({ kind: 'working', text: held });
  });

  it('does not attribute another request\'s permission refusal to the current window', () => {
    const m = updating('refused');
    const refused = machineUpdateLine({ ...m, update: { ...m.update!, code: 'auth.forbidden', byPolicy: true } }, now, true);
    expect(refused?.text).toContain(t('machine-list-update-forbidden'));
    expect(refused?.text).not.toContain(t('machine-update-err-limited'));
  });

  it('quietly removes confirmed success ten minutes after the record, including held success', () => {
    const m = updating('restarting', { build: '0.3.110' });
    const at = m.update!.atMs;
    expect(machineUpdateLine(m, at + 10 * 60_000 - 1, true)?.kind).toBe('done');
    expect(machineUpdateLine(m, at + 10 * 60_000, true)).toBeUndefined();
    expect(machineUpdateLine({ ...m, online: false }, at + 10 * 60_000, false)).toBeUndefined();
  });

  it('does not time out a refusal, put-back or unconfirmed result, and follows the next record', () => {
    for (const stage of ['refused', 'put_back', 'restarting']) {
      const m = updating(stage);
      const old = { ...m, update: { ...m.update!, code: 'update.signature', atMs: now - 24 * 60 * 60_000 } };
      expect(machineUpdateLine(old, now, true)?.kind).toBe(stage === 'restarting' ? 'unknown' : 'failed');
      expect(machineUpdateLine({ ...old, update: { ...old.update, stage: 'downloading', atMs: now, code: '' } }, now, true)?.kind).toBe('working');
    }
  });

  it('does not claim an old update still runs, or that a returned old program is the new version', () => {
    const m = updating('restarting');
    const expired = machineUpdateLine(m, now + 15 * 60_000, true);
    expect(expired).toEqual({ kind: 'unknown', text: t('machine-list-update-unconfirmed', { version: '0.3.110' }) });
    expect(machineUpdateLine({ ...m, update: { ...m.update!, startedSince: true } }, now, true)).toEqual(expired);
    expect(machineUpdateLine({ ...m, update: { ...m.update!, atMs: now + 16 * 60_000 } }, now, true)).toEqual(expired);
  });
});

it('adds no result without a held update or a valid reported release', () => {
  expect(machineUpdateLine(machine, now, true)).toBeUndefined();
  const m = updating('downloading');
  expect(machineUpdateLine({ ...m, update: { ...m.update!, version: '' } }, now, true)).toBeUndefined();
});
