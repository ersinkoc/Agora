import { beforeEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import { noticeKey } from './chat';
import { opensSignInCard } from './signIn';
import { refusalSentence } from './errorText';
import { START_OUTCOME, ROLE_REFUSAL, refusalCode, startRefusalKey } from './startRefusal';
import { resumeReasonKey } from './directory';

describe('a refused start and an adapter that ended (#902, #903)', () => {
  beforeEach(() => setLanguage('en'));
  it('says a missing program in words, and a code it does not know as the general sentence', () => {
    expect(startRefusalKey('agent.program_missing')).toBe('start-program-missing');
    expect(startRefusalKey('agent.node_restart_needed')).toBe('start-node-restart-needed');
    expect(t('start-node-restart-needed')).toContain('Restart Agora there');
    expect(t('start-program-missing')).toContain('cannot find this agent\'s program in its PATH');
    expect(startRefusalKey('agent.kind_unknown')).toBe('start-kind-unknown');
    // t-2937: a folder signature outside the machine's time window, in its own words in both languages.
    expect(startRefusalKey('approval.expired')).toBe('approval-clock-off');
    setLanguage('tr');
    expect(t('approval-clock-off')).toContain('saat');
    setLanguage('en');
    expect(startRefusalKey('internal')).toBe('start-failed');
    expect(startRefusalKey('toString')).toBe('start-failed');
    expect(startRefusalKey(undefined)).toBe('start-failed');
  });
  it('names the Windows path on launch and resume without asking the person to stop an agent', () => {
    const refusal = { code: 'node.resource_limit', params: { resource: 'windows_path', length: '357', limit: '260' } };
    const code = refusalCode(refusal, 'AgentLaunch');
    expect(startRefusalKey(code)).toBe('start-windows-path');
    expect(resumeReasonKey(refusalCode(refusal, 'AgentResume') ?? '')).toBe('start-windows-path');
    expect(refusalCode(refusal, 'DirectoryInspect')).toBe('node.resource_limit');
    for (const [lang, words] of [['en', 'shorter path'], ['tr', 'daha kısa']] as const) {
      setLanguage(lang);
      expect(t('start-windows-path')).toContain(words);
      expect(refusalSentence({ code }, START_OUTCOME)).toContain(words);
    }
  });
  it('says a full disk as one, and any other limit as a limit (t-13332)', () => {
    const why = (resource: string, command = 'AgentLaunch') => startRefusalKey(refusalCode({ code: 'node.resource_limit', params: { resource, limit: '0' } }, command));
    expect([why('disk'), why('free_disk_gb'), why('agents')]).toEqual(['start-disk-full', 'start-disk-full', 'start-limit']);
    expect(refusalCode({ code: 'node.resource_limit' }, 'AgentLaunch')).toBe('node.resource_limit');
    const full = refusalCode({ code: 'node.resource_limit', params: { resource: 'disk' } }, 'AgentResume');
    expect(resumeReasonKey(full ?? '')).toBe('start-disk-full');
    expect(refusalCode({ code: 'node.resource_limit', params: { resource: 'disk' } }, 'DirectoryInspect')).toBe('node.resource_limit');
    expect(t('start-disk-full')).toContain('disk is full');
  });
  it('says the node\'s restart and give-up notices with their numbers, in English and Turkish', () => {
    for (const lang of ['en', 'tr']) {
      setLanguage(lang);
      const restarting = t(noticeKey('adapter.restarting'), { attempt: '2' });
      const gaveUp = t(noticeKey('adapter.gave_up'), { restarts: '5', exit_code: '3' });
      expect(restarting, lang).toContain('2');
      expect(gaveUp, lang).toContain('3');
      expect(restarting).not.toBe(noticeKey('adapter.restarting'));
      expect(gaveUp).not.toBe(noticeKey('adapter.gave_up'));
    }
  });
});

describe('a start the hub refused for the person\'s role, not for a device (#1044)', () => {
  beforeEach(() => setLanguage('en'));
  it('tells the hub\'s refusal for a role (the refused command\'s schema name) from a machine\'s refusal for a limited device', () => {
    const refused = (action: string) => ({ code: 'auth.forbidden', params: { action } });
    // The hub (ADR-0049): a viewer, or a member outside their projects, names the command that was refused.
    expect(refusalCode(refused('AgentLaunch'), 'AgentLaunch')).toBe(ROLE_REFUSAL);
    // A machine that limits this device to other projects names its own action: the device wording stays.
    expect(refusalCode(refused('directory'), 'AgentLaunch')).toBe('auth.forbidden');
    expect(refusalCode(refused('grant.create'), 'AgentLaunch')).toBe('auth.forbidden');
    // Another command's name, no action, or another code: kept as it came.
    expect(refusalCode(refused('AgentStop'), 'AgentLaunch')).toBe('auth.forbidden');
    expect(refusalCode({ code: 'auth.forbidden' }, 'AgentLaunch')).toBe('auth.forbidden');
    expect(refusalCode({ code: 'node.offline', params: { action: 'AgentLaunch' } }, 'AgentLaunch')).toBe('node.offline');
    expect(refusalCode(undefined, 'AgentLaunch')).toBeUndefined();
    expect(refusalCode('boom', 'AgentLaunch')).toBeUndefined();
  });
  it('says the person\'s role in English and Turkish, and the device sentence only for a device', () => {
    expect(startRefusalKey(ROLE_REFUSAL)).toBe('start-role');
    expect(startRefusalKey('auth.forbidden')).toBe('start-directory-forbidden');
    for (const lang of ['en', 'tr']) {
      setLanguage(lang);
      const role = t('start-role');
      expect(role, lang).not.toBe('start-role');
      expect(role, lang).not.toBe(t('start-directory-forbidden'));
    }
    setLanguage('en');
    expect(t('start-role')).toContain('Your role');
    expect(t('start-role')).not.toContain('device');
  });
});

describe('a start refused for a sign-in the confined agent cannot do there (T16, F2460)', () => {
  const machine = { online: true, capabilities: ['agent.sign_in.v1'] };
  const confined = { code: 'agent.sign_in_confined', params: { methods: 'Browser' } };
  it('is worded in the start window, never sent to a card that would not come', () => {
    const code = refusalCode(confined, 'AgentLaunch');
    expect(code).toBe('agent.sign_in_confined');
    expect(opensSignInCard(code, machine, true)).toBe(false);
    expect(startRefusalKey(code)).toBe('start-sign-in-confined');
    for (const lang of ['en', 'tr']) {
      setLanguage(lang);
      expect(t('start-sign-in-confined'), lang).not.toBe('start-sign-in-confined');
    }
  });
  it('is, for a window that does not know the code, a start that failed: never a card', () => {
    // What a window built before the code does with any code it has no key for.
    expect(startRefusalKey('agent.sign_in_some_later_code')).toBe('start-failed');
    expect(opensSignInCard('agent.sign_in_confined', machine, true)).toBe(false);
  });
  it('leaves the sign-in refusal the machine keeps to the card, as before', () => {
    for (const how of ['agent', 'terminal', '']) {
      const code = refusalCode({ code: 'agent.sign_in_required', params: { methods: 'Browser', how, command: '' } }, 'AgentLaunch');
      expect(code).toBe('agent.sign_in_required');
      expect(opensSignInCard(code, machine, true)).toBe(true);
    }
  });
});
