// An error code in words, from the shared error messages (`locales/<lang>/errors.ftl`, key = the code with its dots as dashes;
// docs/specs/error-codes.md). Kept in bundles of their own, apart from the window's words (`web.ftl`), so a key both files have keeps
// each file's meaning. Return undefined for an unknown code or a sentence that needs a missing value. The caller supplies
// a localized fallback. Activity knows only the machine and agent, so an optional parenthesis can be dropped as a whole.
import { FluentBundle, FluentResource, type FluentVariable } from '@fluent/bundle';
import errorsEn from '../../../../locales/en/errors.ftl?raw';
import errorsTr from '../../../../locales/tr/errors.ftl?raw';
import { getLanguage } from '../i18n';

const SOURCES: Record<string, string> = { en: errorsEn, tr: errorsTr };
const bundles = new Map<string, FluentBundle>();

function bundleOf(lang: string): FluentBundle {
  let b = bundles.get(lang);
  if (!b) {
    b = new FluentBundle(lang, { useIsolating: false });
    b.addResource(new FluentResource(SOURCES[lang] ?? SOURCES.en ?? ''));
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
