// t-13602 (agent-305): every refusal a person can meet says what happened and what follows. Each flow that says a refusal is run here
// with every code of docs/specs/error-codes.md and the parameters it documents, and with the window's own `role`. The test fails when a
// code lands on a flow's general "…Try again." without being in STAYS_GENERAL (with its reason), when a protocol identifier or a raw
// placeholder reaches the person, when a flow says something was not done although it may have been, or says "Try again" where it
// cannot help.
import { readFileSync } from 'node:fs';
import { afterEach, describe, expect, it } from 'vitest';
import { languageReady, setLanguage, t } from '../i18n';
import { PROMPT_OUTCOME, promptFailure, TURN_STOP_OUTCOME, turnStopWords } from '../components/chatActions';
import { updateFailureText } from '../components/MachineUpdate';
import { CLOSE_OUTCOME, closeWords, NOT_SENT } from './closeAgent';
import { FORGET_OUTCOME, forgetWords } from './forget';
import { BOARD_OUTCOME, boardProblem, boardText } from './boardEdit';
import { INSTALL_OUTCOME, installProblem, installText } from './agentInstall';
import { SELF_UPDATE_OUTCOME, selfUpdateProblem } from './agentSelfUpdate';
import { TEAM_OUTCOME, teamRefused, teamWords } from './teamActions';
import { RESTART_OUTCOME, restartWords } from './nodeRestart';
import { PREVIEW_CLOSE_OUTCOME, PREVIEW_OUTCOME, previewErrorKey, previewWords } from './preview';
import { UPDATE_OUTCOME, type UpdateOffer } from './nodeUpdate';
import { SIGN_IN_OUTCOME, signInErrorWords } from './signIn';
import { postErrorWords, TEAM_CHAT_OUTCOME } from './teamChatPost';
import { approvalNotice, noticeWords, APPROVAL_OUTCOME } from './approval';
import { mayHaveHappened, refusalSentence, STAYS_GENERAL, UNCERTAIN, type Outcome } from './errorText';
import { ROLE_REFUSAL, START_OUTCOME, startRefusalKey } from './startRefusal';

const table = readFileSync('../../docs/specs/error-codes.md', 'utf8');
const codes = [...table.matchAll(/^\| `([a-z0-9._-]+)` \|([^|]*)\|/gm)].map(([, code, names]) => ({
  code: code!,
  params: Object.fromEntries([...names!.split('(optional')[0]!.matchAll(/`(\w+)`/g)].map(([, n]) => [n!, 'laptop'])) as Record<string, string>,
}));
afterEach(() => setLanguage('en'));

// A flow as the person meets it: the words it shows for a refusal, and its outcome sentences.
type Flow = { name: string; outcome: Outcome; words: (code: string, params: Record<string, string>) => string };
const flows: Flow[] = [
  { name: 'start an agent', outcome: START_OUTCOME, words: (code, params) => {
    const key = startRefusalKey(code);
    return key === START_OUTCOME.general ? refusalSentence({ code, params }, START_OUTCOME) : t(key);
  } },
  { name: 'answer an approval', outcome: APPROVAL_OUTCOME, words: (code, params) => noticeWords(approvalNotice({ code, params }, false)) },
  { name: 'send a message', outcome: PROMPT_OUTCOME, words: (code, params) => {
    const failure = promptFailure(code);
    return failure === 'failed' ? refusalSentence({ code, params }, PROMPT_OUTCOME)
      : t({ full: 'prompt-queue-full', no_answer: 'prompt-no-answer', exited: 'prompt-agent-exited', unanswered: 'prompt-unanswered' }[failure]);
  } },
  // Rank 2: each flow's own table first, then the shared words.
  { name: 'stop a turn', outcome: TURN_STOP_OUTCOME, words: (code, params) => turnStopWords({ code, params }) },
  { name: 'close an agent', outcome: CLOSE_OUTCOME, words: (code, params) => closeWords({ code, params }, false) },
  { name: 'restart an agent (its stop)', outcome: CLOSE_OUTCOME, words: (code, params) => closeWords({ code, params }, true) },
  { name: 'post in Team chat', outcome: TEAM_CHAT_OUTCOME, words: (code, params) => postErrorWords(code, { node_id: 'laptop', ...params }) },
  { name: 'update a machine', outcome: UPDATE_OUTCOME, words: (code, params) => updateFailureText(code, { version: '9.9.9' } as UpdateOffer, '9.9.9', params) },
  { name: 'sign an agent in', outcome: SIGN_IN_OUTCOME, words: (code, params) => signInErrorWords(code, params) },
  // Rank 3.
  { name: 'restart a machine', outcome: RESTART_OUTCOME, words: (code, params) => restartWords({ code, params }) },
  { name: 'open a preview', outcome: PREVIEW_OUTCOME, words: (code, params) => previewWords({ key: previewErrorKey(code), refusal: { code, params } }, '') },
  { name: 'close a preview', outcome: PREVIEW_CLOSE_OUTCOME, words: (code, params) => previewWords({ key: previewErrorKey(code), refusal: { code, params }, closing: true }, '') },
  { name: 'remove a closed agent', outcome: FORGET_OUTCOME, words: (code, params) => forgetWords({ code, params }) },
  { name: 'change a board task', outcome: BOARD_OUTCOME, words: (code, params) => boardText(boardProblem({ code, params })) },
  { name: 'change the team', outcome: TEAM_OUTCOME, words: (code, params) => teamWords(teamRefused({ code, params })) },
  { name: 'install an agent', outcome: INSTALL_OUTCOME, words: (code, params) => installText(installProblem({ code, params })) },
  { name: 'update an agent', outcome: SELF_UPDATE_OUTCOME, words: (code, params) => {
    const p = selfUpdateProblem({ code, params });
    return typeof p === 'string' ? t(p, { agent: 'claude', package: 'pkg' }) : refusalSentence(p, SELF_UPDATE_OUTCOME);
  } },
];
const all = [...codes, { code: ROLE_REFUSAL, params: {} }];
// A window sentence as the flows here say it: they pass no machine's name, so it is "that machine".
const plain = (key: string) => t(key, { named: 'no', machine: '', kind: '' });

describe('every refusal says what happened (t-13602)', () => {
  it('names a reason for each code that stays general, and only codes the spec has', () => {
    for (const [code, why] of Object.entries(STAYS_GENERAL)) {
      expect(codes.some((c) => c.code === code), code).toBe(true);
      expect(why.length, code).toBeGreaterThan(20);
    }
  });
  it.each(['en', 'tr'])('says every code in every flow in %s, never only the general sentence unless named', async (lang) => {
    setLanguage(lang);
    await languageReady();
    for (const f of flows) {
      for (const { code, params } of all) {
        const words = f.words(code, params);
        expect(words, `${f.name}, ${code}`).toBeTruthy();
        expect(words, `${f.name}, ${code}: a placeholder or an undefined value`).not.toMatch(/\{\s*\$|\bundefined\b|\u0001/);
        if (words === t(f.outcome.general)) expect(code in STAYS_GENERAL, `${f.name}, ${code} falls to "${words}"`).toBe(true);
      }
    }
  });
  it('never shows a protocol identifier the machine sent: the general sentence instead', () => {
    const shown = refusalSentence({ code: 'node.policy_denied', params: { node_id: 'laptop', rule: 'registry_off', kind: 'claude' } }, START_OUTCOME);
    expect(shown).not.toContain('registry_off');
    for (const value of ['agent.resume', 'registry_off', 'AgentPrompt'])
      expect(refusalSentence({ code: 'adapter.agent_refused', params: { stage: value } }, PROMPT_OUTCOME), value).toBe(t('prompt-failed'));
  });
});

describe('what follows a refusal (t-13602)', () => {
  it('never says it was not done when the machine may have done it: the link may have ended after the command was sent', () => {
    for (const f of flows) {
      const words = f.words('node.offline', { node_id: 'laptop' });
      expect(words, f.name).toContain(plain('refused-offline'));
      expect(words, f.name).toContain(t(f.outcome.uncertain));
      expect(words, f.name).not.toContain(t(f.outcome.notDone));
    }
  });
  it('says it was not done where the hub says the command never left it, and only there (t-14077)', () => {
    const said = (relayed?: string) => ({ code: 'node.offline', params: { node_id: 'laptop', ...(relayed ? { relayed } : {}) } });
    expect(refusalSentence(said('false'), PROMPT_OUTCOME)).toBe(`${plain('refused-offline')} ${t(PROMPT_OUTCOME.notDone)}`);
    expect(mayHaveHappened(said('false'))).toBe(false);
    for (const other of ['true', undefined]) {
      expect(refusalSentence(said(other), PROMPT_OUTCOME)).toContain(t(PROMPT_OUTCOME.uncertain));
      expect(mayHaveHappened(said(other))).toBe(true);
    }
  });
  it('never says it was not done for any refusal that can come after the effect, in any flow (agent-305)', () => {
    for (const f of flows) {
      for (const code of UNCERTAIN) {
        const params = codes.find((c) => c.code === code)?.params ?? {};
        expect(f.words(code, params), `${f.name}, ${code}`).not.toContain(t(f.outcome.notDone));
      }
    }
  });
  it('ends with the flow\'s own "it may have happened" for every refusal that can come after the effect, its own table included (agent-305)', () => {
    // A flow's own careful words for one code, each with why it is safe without the flow's uncertain sentence.
    const OWN_CAREFUL: Readonly<Record<string, Readonly<Record<string, string>>>> = {
      'send a message': { 'adapter.no_answer': 'its own words say the agent did not confirm it, and to send again only if nothing happens' },
      'change a board task': { 'node.timeout': 'F518994\'s own lost-answer words: "No answer came, so it may have been done. It is not sent again by itself"' },
      'change the team': { 'node.timeout': 'F518996\'s own lost-answer words: "No answer came, so this change may have been made. It is not sent again by itself"' },
      'answer an approval': { 'adapter.no_answer': 'its ran-out words stay (agent-305): the window shows the request only while it is open, so answering again cannot answer it twice' },
    };
    for (const f of flows) {
      for (const code of UNCERTAIN) {
        if (OWN_CAREFUL[f.name]?.[code]) continue;
        const params = codes.find((c) => c.code === code)?.params ?? {};
        expect(f.words(code, params).endsWith(t(f.outcome.uncertain, { named: 'no', machine: '' })), `${f.name}, ${code}: ${f.words(code, params)}`).toBe(true);
      }
    }
  });
  it('says certain words where nothing was sent, and that a lost post is posted once when sent again (agent-305)', () => {
    expect(closeWords(NOT_SENT, false)).toBe(t('close-failed-prefix', { reason: t('close-failed-not-sent') }));
    expect(postErrorWords('node.offline', {})).toBe(t('team-chat-post-link-lost'));
    expect(teamWords(teamRefused({ code: 'rate.limited', params: { limit: '4' } }))).toContain(t('refused-try-again'));
    expect(forgetWords(NOT_SENT)).toBe(t('closed-forget-failed', { reason: t('closed-reason-not-sent') }));
    expect(updateFailureText('update.hub_put_back', { version: '9.9.9' } as UpdateOffer, '9.9.8')).toBe('Your Agora 9.9.9 did not start in time, so the previous version was put back.');
  });
  it('tells this window\'s own link from a machine\'s: not sent when it was closed before, may have been when lost after (net/live.ts)', () => {
    const unsent = refusalSentence({ code: 'node.offline', params: {}, unanswered: false }, PROMPT_OUTCOME, 'laptop');
    expect(unsent).toBe(`${t('refused-window-offline')} ${t('prompt-not-sent')}`);
    const lost = refusalSentence({ code: 'node.offline', params: {}, unanswered: true }, START_OUTCOME, 'laptop');
    expect(lost).toBe(`${t('refused-link-lost')} ${t('start-uncertain')}`);
    expect(refusalSentence({ code: 'node.offline', params: { node_id: 'n1' } }, PROMPT_OUTCOME, 'laptop')).toContain(t('prompt-uncertain'));
    // Without the flag, or without parameters, nothing proves it never left: read as a machine's, carefully (agent-305).
    expect(refusalSentence({ code: 'node.offline', params: {} }, PROMPT_OUTCOME)).toContain(t('prompt-uncertain'));
    expect(refusalSentence({ code: 'node.offline' }, PROMPT_OUTCOME)).toContain(t('prompt-uncertain'));
  });
  it('keeps the sentence of a machine whose name has dots, and still hides a protocol word', () => {
    expect(refusalSentence({ code: 'node.timeout', params: { node_id: 'vps.example.com' } }, START_OUTCOME)).toContain('vps.example.com');
    expect(refusalSentence({ code: 'agent.setting_unknown', params: { kind: 'claude.exe', setting: 'effort' } }, START_OUTCOME)).toContain('claude.exe');
    expect(refusalSentence({ code: 'adapter.agent_refused', params: { stage: 'session_new' } }, START_OUTCOME)).toBe(t('start-failed'));
  });
  it('says it was not done when the refusal came first, and "Try again" only where trying again can work', () => {
    const forbidden = refusalSentence({ code: 'auth.forbidden', params: { action: 'AgentPrompt' } }, PROMPT_OUTCOME);
    expect(forbidden).toBe(`${plain('refused-forbidden')} ${t('prompt-not-sent')}`);
    expect(forbidden).not.toContain('AgentPrompt');
    expect(refusalSentence({ code: 'protocol.capability_missing', params: { capability: 'agent.attach.v1' } }, PROMPT_OUTCOME))
      .toBe(`${plain('refused-old-machine')} ${t('prompt-not-sent')}`);
    expect(refusalSentence({ code: 'node.resource_limit', params: { resource: 'agents', limit: '4' } }, START_OUTCOME))
      .toBe(`${plain('refused-limit')} ${t('start-not-started')} ${t('refused-try-again')}`);
  });
  it('keeps the words of an answer that was lost on the way, or that ran out, as they were', () => {
    expect(noticeWords(approvalNotice({ code: 'node.timeout' }, false, 'req-1'))).toBe(t('approval-unanswered'));
    expect(noticeWords(approvalNotice({ code: 'approval.expired' }, false))).toBe(t('approval-ran-out'));
  });
  it('puts the machine\'s name in front of its own words, which say "this machine", and not where the sentence names a machine', () => {
    const setting = refusalSentence({ code: 'agent.setting_unknown', params: { kind: 'claude', setting: 'effort' } }, START_OUTCOME, 'laptop');
    expect(setting.startsWith('laptop: ')).toBe(true);
    expect(setting, 'the machine\'s words say it was not started; not twice').not.toContain(t('start-not-started'));
    expect(refusalSentence({ code: 'node.offline', params: { node_id: 'n1' } }, START_OUTCOME, 'laptop').startsWith('laptop: ')).toBe(false);
    const late = refusalSentence({ code: 'node.timeout', params: { node_id: 'laptop' } }, START_OUTCOME, 'laptop');
    expect(late.startsWith('laptop: '), 'the sentence names it already').toBe(false);
    expect(late, 'no answer is no "not started"').not.toContain(t('start-not-started'));
    expect(refusalSentence({ code: 'agent.setting_unknown', params: { kind: 'claude', setting: 'effort' } }, START_OUTCOME, 'a\u202Eb')).not.toContain('\u202E');
  });
  it('names the machine in the window\'s own words where it is known, and says the outcome once (agent-305)', () => {
    expect(refusalSentence({ code: 'node.offline', params: { node_id: 'n1' } }, PROMPT_OUTCOME, 'laptop').startsWith('laptop is not connected.')).toBe(true);
    const confined = refusalSentence({ code: 'agent.sandbox_unavailable', params: { kind: 'claude', level: 'strict', reason: 'unsupported' } }, START_OUTCOME, 'laptop');
    expect(confined).toBe(t('refused-confined', { named: 'yes', machine: 'laptop', kind: 'claude' }));
    expect(confined).not.toContain(t('start-not-started'));
    expect(refusalSentence({ code: 'agent.not_found', params: { agent_id: 'agent-3' } }, PROMPT_OUTCOME, 'laptop')).toBe('That agent is no longer on laptop.');
  });
  it('says an unknown code from a newer machine in the flow\'s general sentence, never the code', () => {
    for (const f of flows) expect(f.words('something.new_from_a_newer_hub', {}), f.name).toBe(t(f.outcome.general));
  });
});
