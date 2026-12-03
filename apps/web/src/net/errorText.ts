// An error code in words, from the shared error messages (`locales/<lang>/errors.ftl`, key = the code with its dots as dashes;
// docs/specs/error-codes.md). Kept in bundles of their own, apart from the window's words (`web.ftl`), so a key both files have keeps
// each file's meaning. A code with no message is undefined: the caller shows it as it came.
//
// Where the code's parameters are not known (an Activity row keeps the code, not its parameters), what a missing one would have said is
// left out: "Approval { $approval_id } could not be verified." reads "Approval could not be verified.", an empty "( )" goes.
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
    b.addResource(new FluentResource(SOURCES[lang] ?? errorsEn));
    bundles.set(lang, b);
  }
  return b;
}

/** The message key of an error code: `approval.signature_invalid` → `approval-signature_invalid`. */
export const errorKey = (code: string): string => code.replace(/\./g, '-');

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
      for (const n of missing) args[n] = '';
      errors = [];
      text = tidy(b.formatPattern(pattern, args, errors));
      if (!text) continue;
      return text.charAt(0).toLocaleUpperCase(l) + text.slice(1);
    }
    return text;
  }
  return undefined;
}

// What an empty parameter leaves behind: an empty pair of brackets or quotes, two spaces, a space before a stop.
function tidy(s: string): string {
  return s
    .replace(/\(\s*\)|“\s*”|"\s*"|‘\s*’|`\s*`/g, '')
    .replace(/[ \t]{2,}/g, ' ')
    .replace(/ +([.,:;!?)])/g, '$1')
    .trim();
}
