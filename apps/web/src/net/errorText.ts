// An error code in words, from the shared error messages (`locales/<lang>/errors.ftl`, key = the code with its dots as dashes;
// docs/specs/error-codes.md). Kept in bundles of their own, apart from the window's words (`web.ftl`), so a key both files have keeps
// each file's meaning. Return undefined for an unknown code or a sentence that needs a missing value. The caller supplies
// a localized fallback. Activity knows only the machine and agent, so an optional parenthesis can be dropped as a whole.
import { FluentBundle, FluentResource, type FluentVariable } from '@fluent/bundle';
import errorsEn from '../../../../locales/en/errors.ftl?raw';
import { errorSource, getLanguage, t } from '../i18n';
import { visible } from './hidden';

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

// Stands for a parameter the caller does not know while the sentence is put together; taken out again before it is shown.
const GAP = '\u0001';

export function errorText(code: string, params: Record<string, FluentVariable> = {}): string | undefined {
  if (!/^[a-z0-9_.-]{1,96}$/.test(code)) return undefined;
  const lang = getLanguage();
  for (const l of lang === 'en' ? ['en'] : [lang, 'en']) {
    const b = bundleOf(l);
    if (!b) continue;
    const pattern = b.getMessage(errorKey(code))?.value;
    if (!pattern) continue;
    const args: Record<string, FluentVariable> = { ...params };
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
