/** Text as every search in the window compares it: any case, with or without accents, and the same on every computer (F518950). On a Turkish
 *  computer `toLocaleLowerCase` makes "INSTALL" into "ınstall", so "install" did not find it, and `toLowerCase` makes "İstanbul" into an i
 *  with a second dot, so "istanbul" did not find that. The two Turkish i's are one letter here. For comparing only: the length may change. */
const PLAIN = /^[\x00-\x7f]*$/; // eslint-disable-line no-control-regex -- most text: nothing to take apart
export const searchFold = (s: string): string => (PLAIN.test(s) ? s.toLowerCase() : s.normalize('NFKD').replace(/\p{M}/gu, '').toLowerCase().replace(/ı/g, 'i'));
