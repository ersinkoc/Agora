import { quotePath } from './drop.ts';
import { execFileSync } from 'node:child_process';
const names = ["/tmp/f2425/a’; echo PWNED; ’b", "/tmp/f2425/a'; echo PWNED #", "/tmp/f2425/John’s file.txt", "/tmp/f2425/it's",
  "/tmp/f2425/a‘b", "/tmp/f2425/a‚b", "/tmp/f2425/a‛b", "/tmp/f2425/a,b", "/tmp/f2425/x;y&z|w(v)#u~t=s%r@q*p?o[n]{m}^l",
  "/tmp/f2425/$HOME", "/tmp/f2425/a!b", '/tmp/f2425/a"b', "/tmp/f2425/a\\';echo PWNED #", "/tmp/f2425/a”b"];
let bad = 0;
for (const n of names) {
  const q = quotePath(n, false);
  if (q === undefined) { console.log(`refused   ${JSON.stringify(n)}`); continue; }
  for (const sh of ['/bin/sh', '/bin/bash', '/bin/zsh']) {
    // Interactive-like history for bash and zsh is not on in -c; the refused `!` covers it.
    const out = execFileSync(sh, ['-c', `printf '%s\\n' ${q}`], { encoding: 'utf8' });
    const ok = out === `${n}\n`;
    if (!ok) bad++;
    console.log(`${ok ? 'one word ' : 'MISMATCH '} ${sh.padEnd(9)} ${JSON.stringify(n)} -> ${JSON.stringify(out)}`);
  }
}
console.log(bad ? `FAIL ${bad}` : 'PASS: every pasted name is exactly one word in sh, bash and zsh');
process.exit(bad ? 1 : 0);
