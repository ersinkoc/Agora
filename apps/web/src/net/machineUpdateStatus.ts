import { t } from '../i18n';
import { refusalSentence, UNCERTAIN } from './errorText';
import { visible } from './hidden';
import { compareVersions, UPDATE_OUTCOME, updateErrorKey, versionShape } from './nodeUpdate';
import type { MachineModel } from './view';

// Match the status bar's limit: a machine that said nothing more has not confirmed that it is still updating.
const UPDATE_FRESH_MS = 15 * 60_000;
const SUCCESS_FRESH_MS = 10 * 60_000;
export interface MachineUpdateLine { kind: 'working' | 'done' | 'failed' | 'unknown'; text: string }

/** Read the machine's held words only; this never starts, polls or retries an update. A reported failure wins over its old build. */
export function machineUpdateLine(m: MachineModel, now: number, live: boolean): MachineUpdateLine | undefined {
  const update = m.update;
  if (!update || !versionShape(update.version)) return;
  const version = visible(update.version);
  const buildOrder = m.build && versionShape(m.build) ? compareVersions(m.build, update.version) : undefined;
  // A later reported build supersedes this old record, including its refusal or put-back.
  if (buildOrder !== undefined && buildOrder > 0) return;
  let line: MachineUpdateLine;
  if (update.stage === 'put_back') {
    line = { kind: 'failed', text: t('machine-update-put-back', { version }) };
  } else if (update.stage === 'refused') {
    const code = update.code || 'update.failed';
    const key = updateErrorKey(code);
    // The held report may belong to another device or an automatic update; do not blame this window's device.
    const reason = code === 'auth.forbidden' ? t('machine-list-update-forbidden')
      : UNCERTAIN.has(code) || key === 'machine-update-err-other'
        ? refusalSentence({ code, params: { version } }, UPDATE_OUTCOME)
        : t(key, { version });
    line = { kind: UNCERTAIN.has(code) ? 'unknown' : 'failed', text: t('machine-list-update-refused', { version, reason }) };
  } else if (m.build && buildOrder === 0) {
    // This is the machine's reported build. Losing a link keeps that fact, explicitly labelled as the last report below.
    if (Math.abs(now - update.atMs) >= SUCCESS_FRESH_MS) return;
    line = { kind: 'done', text: t('machine-update-done', { version: visible(m.build) }) };
  } else if ((update.stage === 'downloading' || update.stage === 'verifying' || update.stage === 'restarting') && Math.abs(now - update.atMs) < UPDATE_FRESH_MS
    && !(update.stage === 'restarting' && update.startedSince)) {
    line = { kind: 'working', text: t(`machine-list-update-${update.stage}`, { version }) };
  } else {
    line = { kind: 'unknown', text: t('machine-list-update-unconfirmed', { version }) };
  }
  return !live || !m.online ? { ...line, text: t('machine-list-update-last', { text: line.text }) } : line;
}
