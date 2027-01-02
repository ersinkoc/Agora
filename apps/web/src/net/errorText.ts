// An error code in words, from the shared error messages (`locales/<lang>/errors.ftl`, key = the code with its dots as dashes;
// docs/specs/error-codes.md). Kept in bundles of their own, apart from the window's words (`web.ftl`), so a key both files have keeps
// each file's meaning. Return undefined for an unknown code or a sentence that needs a missing value. The caller supplies
// a localized fallback. Activity knows only the machine and agent, so an optional parenthesis can be dropped as a whole.
import { FluentBundle, FluentResource, type FluentVariable } from '@fluent/bundle';
import errorsEn from '../../../../locales/en/errors.ftl?raw';
import { errorSource, getLanguage, t } from '../i18n';
import { visible } from './hidden';
import { answerLost } from './requestKey';

// English is here; another language's words come with that language's chunk (i18n.ts, t-12050), which is in before the window
// shows that language.
const bundles = new Map<string, FluentBundle>();

/** The bundle of a language whose words are in, else undefined. */
function bundleOf(lang: string): FluentBundle | undefined {
  let b = bundles.get(lang);
  if (!b) {
    const source = lang === 'en' ? errorsEn : errorSource(lang);
    if (source === undefined) return undefined;
    b = new FluentBundle(lang, { useIsolating: false });
    b.addResource(new FluentResource(source));
    bundles.set(lang, b);
  }
  return b;
}

/** The message key of an error code: `approval.signature_invalid` → `approval-signature_invalid`. */
export const errorKey = (code: string): string => code.replace(/\./g, '-');

/** A refusal brings a time as milliseconds since the epoch (`expires_at`); a sentence shows it as the clock does. */
const clocked = (params: Record<string, FluentVariable>, lang: string): Record<string, FluentVariable> =>
  /^\d{12,14}$/.test(String(params.expires_at))
    ? { ...params, expires_at: new Date(Number(params.expires_at)).toLocaleTimeString(lang, { hour: '2-digit', minute: '2-digit' }) } : params;

// Stands for a parameter the caller does not know while the sentence is put together; taken out again before it is shown.
const GAP = '\u0001';

export function errorText(code: string, params: Record<string, FluentVariable> = {}): string | undefined {
  if (!/^[a-z0-9_.-]{1,96}$/.test(code)) return undefined;
  // t-19464: the refused action is the request's inner name (DirectoryList), not a word for people; its bracket goes with it.
  if (code === 'auth.forbidden') { params = { ...params }; delete params.action; }
  const lang = getLanguage();
  for (const l of lang === 'en' ? ['en'] : [lang, 'en']) {
    const b = bundleOf(l);
    if (!b) continue;
    const pattern = b.getMessage(errorKey(code))?.value;
    if (!pattern) continue;
    const args: Record<string, FluentVariable> = { ...clocked(params, l) };
    let errors: Error[] = [];
    let text = b.formatPattern(pattern, args, errors);
    const missing = errors.map((e) => /Unknown variable: \$([\w-]+)/.exec(e.message)?.[1]).filter((n): n is string => !!n);
    if (missing.length > 0) {
      for (const n of missing) args[n] = GAP;
      errors = [];
      text = b.formatPattern(pattern, args, errors);
      // Drop only a parenthesis containing a missing value and its optional label.
      text = text.replace(new RegExp(`\\(\\s*(?:[\\p{L}_ -]*:\\s*)?${GAP}\\s*\\)`, 'gu'), '');
      // Dropping just the missing word can leave a broken sentence such as "Try again in seconds."
      if (text.includes(GAP)) return undefined;
      text = text.replace(/[ \t]{2,}/g, ' ').replace(/ +([.,:;!?)])/g, '$1').trim();
    }
    if (errors.length || !text.trim()) return undefined;
    return text;
  }
  return undefined;
}

/** t-11979: a refused action in words. `key` is the window's own words for it; when that is only the action's general failure
 *  (`general`), the shared error words say the refusal instead if they have a sentence for its code with the parameters it came with
 *  (a machine that cannot read one of its trust files names itself and the file). Its parameters are the machine's own text, shown
 *  with hidden characters made visible. */
/** The shared error words (errors.ftl) for a refusal the window has only its general failure for (`key === general`), with the refusal's
 *  string parameters made visible; undefined when the window has words of its own or errors.ftl cannot say the code whole (t-11979). */
export function sharedRefusal(key: string, general: string, refusal: unknown): string | undefined {
  if (key !== general || typeof refusal !== 'object' || refusal === null) return undefined;
  const { code, params } = refusal as { code?: unknown; params?: unknown };
  if (typeof code !== 'string') return undefined;
  const shown: Record<string, string> = {};
  if (typeof params === 'object' && params !== null) {
    for (const [k, v] of Object.entries(params)) if (typeof v === 'string') shown[k] = visible(v);
  }
  return errorText(code, shown);
}

/** A refusal's words: the shared sentence when `sharedRefusal` has one, else the window's own key. */
export function refusalWords(key: string, general: string, refusal: unknown): string {
  return sharedRefusal(key, general, refusal) ?? t(key);
}

// t-13602 (agent-305): a refusal a flow has no words of its own for, said once for every flow.
/** What happened, in this window's own words, for the refusals any command can meet: the shared error words name machines by their id,
 *  say "this machine" for another one, and show protocol names (a capability, a rule, a command's schema name). */
const WINDOW_WORDS: Readonly<Record<string, string>> = {
  'node.offline': 'refused-offline',
  'adapter.no_answer': 'refused-no-answer',
  'node.unknown': 'refused-unknown-machine',
  'hub.unreachable': 'refused-hub-unreachable',
  'auth.forbidden': 'refused-forbidden',
  role: 'refused-role',
  'protocol.capability_missing': 'refused-old-machine',
  'node.policy_denied': 'refused-policy',
  'node.resource_limit': 'refused-limit',
  'node.resource_limit.disk': 'start-disk-full',
  'node.resource_limit.windows_path': 'start-windows-path',
  'approval.signature_invalid': 'approval-not-trusted',
  'approval.expired': 'approval-clock-off',
  'rate.limited': 'refused-rate',
  'agent.sandbox_unavailable': 'refused-confined',
  'agent.not_found': 'refused-agent-gone',
};
/** Window words that say the outcome themselves ("so it was not started", "no longer there"): no second one after them. */
const COMPLETE = new Set(['agent.sandbox_unavailable', 'agent.not_found']);
/** The command may have reached the machine all the same: the hub says `node.offline` both when it could not send it and when the
 *  machine's link ended before its answer (server/commands.rs), and `node.timeout` when no answer came in time, so the flow never says it
 *  was not done, except where the hub itself says that it never sent it (`neverSent`). */
// Read off docs/specs/error-codes.md with one question, "can this come after the effect?" (agent-305): an adapter that did not confirm
// the call (ADR-0110), an input no kept receipt confirms, an adapter that crashed after the text was handed over, a mesh bridge that lost
// the call or its answer (ADR-0075).
export const UNCERTAIN: ReadonlySet<string> = new Set(['node.offline', 'node.timeout', 'hub.unreachable', 'adapter.no_answer', 'agent.input_unknown',
  'adapter.crashed', 'mesh.unavailable']);
/** Trying again can work: the machine comes back, room frees up, the minute passes. Nothing else says "Try again". */
const AGAIN = new Set(['node.resource_limit', 'rate.limited']);
/** Refusals with nothing in them a person can act on: the flow's general sentence, each for its reason. */
export const STAYS_GENERAL: Readonly<Record<string, string>> = {
  internal: 'a failure inside Agora; its reference is in the machine\'s log',
  'protocol.invalid_message': 'this window sent something the machine could not read: a fault of the window, not of the person',
  'auth.unauthenticated': 'the window signs in again by itself',
};
// A protocol identifier as a refusal's parameter: a dotted code or capability (agent.resume), a snake_case word (registry_off), or a
// schema name (AgentPrompt). Only the parameters that carry protocol words are checked: a machine "vps.example.com", a file
// "config.toml" or a program "claude.exe" are names the person knows (agent-305).
const IDENTIFIER = /^[a-z][a-z0-9]*(?:[._][a-z0-9]+)+$|^[A-Z][a-z]+(?:[A-Z][a-z]+)+$/;
const PROTOCOL_PARAMS = new Set(['rule', 'capability', 'action', 'command', 'reason', 'detail', 'call', 'stage', 'domain', 'field']);
/** A refusal as a flow keeps it: the stable code and its parameters (only the string ones). */
export interface Refusal { readonly code: string; readonly params?: Readonly<Record<string, string>>; readonly unanswered?: boolean }
/** The refusal a thrown command error carries, if it has a code. */
export function refusalOf(e: unknown): Refusal | undefined {
  const err = e as { code?: unknown; unanswered?: unknown } | null | undefined;
  const code = err?.code;
  return typeof code === 'string' ? { code, params: stringParams(e), ...(typeof err?.unanswered === 'boolean' ? { unanswered: err.unanswered } : {}) } : undefined;
}

/** A flow's own sentences: `general` (its "did not go through"), `notDone` (certain it was not done: "The message was not sent."), and
 *  `uncertain` (what to do when it may have been done: look before doing it again). */
export interface Outcome { readonly general: string; readonly notDone: string; readonly uncertain: string;
  /** The shared error words for this flow's refusals already say it was not done ("{ $kind } was not started: …"), so `notDone` is not
   *  said again after them; it is still said after this window's own words. */
  readonly sharedSaysIt?: boolean }

/** What happened, as the window can show it: its own words, or the shared words with the machine's name in front; `shared` says which.
 *  Undefined for a code that stays general, an unknown one, or words that cannot be shown (a missing value, a protocol word). */
export function refusalWhat(refusal: unknown, machine?: string): { what: string; shared: boolean } | undefined {
  const { code, params } = (typeof refusal === 'object' && refusal !== null ? refusal : {}) as { code?: unknown; params?: unknown };
  if (typeof code !== 'string' || code in STAYS_GENERAL) return undefined;
  const shown: Record<string, string> = {};
  if (typeof params === 'object' && params !== null) {
    for (const [k, v] of Object.entries(params)) if (typeof v === 'string') shown[k] = visible(v);
  }
  const name = machine ? visible(machine) : '';
  const own = WINDOW_WORDS[code];
  // The machine by its name where it is known (a person often has several), "that machine" where not (agent-305).
  if (own && (own !== 'refused-confined' || shown.kind)) return { what: t(own, { named: name ? 'yes' : 'no', machine: name, kind: shown.kind ?? '' }), shared: false };
  const shared = errorText(code, shown);
  if (!shared || Object.entries(shown).some(([k, v]) => PROTOCOL_PARAMS.has(k) && IDENTIFIER.test(v) && shared.includes(v))) return undefined;
  // The shared words speak from the machine's side ("this machine"): with its name in front they are true in the window too (agent-305).
  // Not where the sentence names it already, nor for a refusal of the hub's, which has no machine.
  const namesIt = shared.includes(name) || (shown.node_id !== undefined && shared.includes(shown.node_id));
  return { what: name && !namesIt ? t('refused-on-machine', { machine: name, sentence: shared }) : shared, shared: true };
}

/** Whether trying again soon can help (AGAIN): the limit or the rate frees up. */
export const retryHelps = (refusal: unknown): boolean => {
  const code = (typeof refusal === 'object' && refusal !== null ? (refusal as { code?: unknown }).code : undefined);
  return typeof code === 'string' && AGAIN.has(code);
};

/** Whether a refusal may have come after the command took effect (UNCERTAIN). */
export const mayHaveHappened = (refusal: unknown): boolean => {
  const code = (typeof refusal === 'object' && refusal !== null ? (refusal as { code?: unknown }).code : undefined);
  return typeof code === 'string' && UNCERTAIN.has(code) && windowLink(refusal) !== 'unsent' && !neverSent(refusal);
};

/** t-18845: whether a command that failed here may have been done all the same: its refusal can come after the effect, or nobody answered. */
export const mayBeDone = (e: unknown): boolean => mayHaveHappened(e) || answerLost((e ?? {}) as { code?: string; unanswered?: boolean });

/** t-18845: the one way a flow with a general "It did not go through. Try again." says that it does not know: what happened, then `look`
 *  (a key that says where to look before doing it again). Undefined when it is certain that nothing was done: the flow's own words hold.
 *  Nothing is sent again by itself. */
export const maybeWords = (e: unknown, look: string): string | undefined =>
  (mayBeDone(e) ? refusalSentence(e, { general: look, notDone: look, uncertain: look }) : undefined);

/** t-18853: for an action that answers yes or no: `true` once done, `false` when it is certain that it was not, and the failure itself
 *  (thrown) when nobody knows, so the place can say so. */
export async function doneOrThrow(action: () => Promise<unknown>): Promise<boolean> {
  try { await action(); return true; } catch (e) { if (mayBeDone(e)) throw e; return false; }
}

/** t-14077: a machine's `node.offline` whose command never left the hub (`relayed` `false`). Without the parameter (an older hub) nobody
 *  knows. */
function neverSent(refusal: unknown): boolean {
  const { code, params } = (typeof refusal === 'object' && refusal !== null ? refusal : {}) as { code?: unknown; params?: { relayed?: unknown } | null };
  return code === 'node.offline' && params?.relayed === 'false';
}

/** `node.offline` without a machine's id is this window's own link to your Agora, not a machine's (net/live.ts): `unsent` when it was
 *  closed before the command left (`unanswered` false), `lost` when it ended before the answer (`unanswered` true). A refusal without
 *  parameters, or without the flag, says nothing of this and is read as a machine's, carefully. */
export function windowLink(refusal: unknown): 'unsent' | 'lost' | undefined {
  if (typeof refusal !== 'object' || refusal === null) return undefined;
  const { code, params, unanswered } = refusal as { code?: unknown; params?: unknown; unanswered?: unknown };
  if (code !== 'node.offline' || typeof params !== 'object' || params === null || (params as { node_id?: unknown }).node_id) return undefined;
  // Only a flag that is really there decides (agent-305): without it, the careful reading of a machine's refusal.
  return unanswered === true ? 'lost' : unanswered === false ? 'unsent' : undefined;
}

/** t-13602: a refusal the flow has no words of its own for, as one sentence or three: what happened (this window's words for the codes
 *  any command can meet, else the shared error words with the refusal's parameters made visible and, for a command sent to `machine`,
 *  that machine's name in front), then the flow's outcome only where it is certain, then "Try again." only where trying again can work.
 *  An unknown code, one the shared words cannot say whole, or one in `STAYS_GENERAL`: the flow's general sentence. */
export function refusalSentence(refusal: unknown, o: Outcome, machine?: string): string {
  // The window's own link (net/live.ts): `node.offline` with no machine named. Refused before it was sent, it certainly was not done;
  // lost after it was sent (`unanswered`), it may have been.
  const link = windowLink(refusal);
  if (link === 'unsent') return `${t('refused-window-offline')} ${t(o.notDone)}`;
  if (link === 'lost') return `${t('refused-link-lost')} ${t(o.uncertain, { named: 'no', machine: '' })}`;
  const code = (typeof refusal === 'object' && refusal !== null ? (refusal as { code?: unknown }).code : undefined);
  const name = machine ? visible(machine) : '';
  const maybe = typeof code === 'string' && UNCERTAIN.has(code) && !neverSent(refusal);
  const said = refusalWhat(refusal, machine);
  // No words that can be shown (a flow that carries the code alone, or a protocol word): a refusal that can come after the effect still
  // says that it may have happened, never the general "…Try again." (agent-305).
  if (!said) return maybe ? t(o.uncertain, { named: name ? 'yes' : 'no', machine: name }) : t(o.general);
  const { what, shared } = said;
  // An outcome sentence may name the machine too ("look at the agent list once laptop is back").
  if (maybe) return `${what} ${t(o.uncertain, { named: name ? 'yes' : 'no', machine: name })}`;
  const again = AGAIN.has(code as string);
  if (shared && o.sharedSaysIt) return again ? `${what} ${t('refused-try-again')}` : what;
  if (COMPLETE.has(code as string)) return what;
  return [what, t(o.notDone), ...(again ? [t('refused-try-again')] : [])].join(' ');
}

/** t-13602: a refusal's text parameters, as the window keeps them beside its code (numbers and the rest are left out). */
export function stringParams(error: unknown): Record<string, string> | undefined {
  const params = (typeof error === 'object' && error !== null ? (error as { params?: unknown }).params : undefined);
  if (typeof params !== 'object' || params === null) return undefined;
  return Object.fromEntries(Object.entries(params).filter((p): p is [string, string] => typeof p[1] === 'string'));
}
