// t-6188: whether a copied text looks like a secret (a key, a token, a password), so the Clipboard tab masks its preview until it is
// hovered or focused and never sends it to the person's other devices by itself. A guess on the text alone, never a guarantee: it errs
// toward masking. Pure, so it is tested without a page.

// Well-known token and key shapes: a provider prefix and a long tail.
const PREFIXED = /\b(?:sk-(?:ant-|proj-)?[A-Za-z0-9_-]{16,}|gh[opsur]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|glpat-[A-Za-z0-9_-]{16,}|xox[abposr]-[A-Za-z0-9-]{10,}|AKIA[0-9A-Z]{16}|AIza[0-9A-Za-z_-]{30,}|npm_[A-Za-z0-9]{30,}|eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,})/;
const PEM = /-----BEGIN [A-Z0-9 ]*(?:PRIVATE KEY|CERTIFICATE|KEY)-----/;
// `password = …`, `API_KEY: …`, `--token …`, `Authorization: Bearer …`.
const ASSIGNED = /(?:pass(?:word|wd|phrase)?|secret|token|api[_-]?key|access[_-]?key|private[_-]?key|auth(?:orization)?|credential)s?["']?\s*(?:[:=]|\s)\s*["']?(?:bearer\s+)?[^\s"']{8,}/i;
const WORD = /[A-Za-z0-9+/_=-]{32,}/g;

/** Whether `text` looks like it holds a secret. */
export function looksSecret(text: string): boolean {
  if (PREFIXED.test(text) || PEM.test(text) || ASSIGNED.test(text)) return true;
  for (const word of text.match(WORD) ?? []) {
    if (randomLooking(word)) return true;
  }
  return false;
}

// A long run of letters and digits that mixes cases and digits and repeats little reads as a generated key rather than a word, a path
// or a hash a person reads (a commit hash is all lowercase hex and stays visible).
function randomLooking(word: string): boolean {
  if (/^[0-9a-f]+$/.test(word)) return false;
  const kinds = [/[a-z]/, /[A-Z]/, /[0-9]/].filter((kind) => kind.test(word)).length;
  if (kinds < 3) return false;
  return new Set(word).size >= Math.min(20, word.length / 2);
}
