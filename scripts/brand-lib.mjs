// Shared by check-brand.mjs and flip-brand.mjs (ADR-0188).

/**
 * The 1-based lines of a Rust file that belong to an item gated by `#[cfg(test)]` (a `mod tests { ... }`, a test-only fn or impl): they are
 * test code, which may name the product in a fixture or hold the words an older release typed. Braces are counted outside strings and chars.
 */
export function testLines(lines) {
  const skip = new Set();
  const strip = (l) => l.replace(/r(#*)"[^"]*"\1/g, '""').replace(/"(?:[^"\\]|\\.)*"/g, '""').replace(/'(?:[^'\\]|\\.)'/g, "''").replace(/\/\/.*$/, '');
  for (let i = 0; i < lines.length; i++) {
    if (!/^\s*#\[cfg\(test\)\]\s*$/.test(lines[i])) continue;
    let depth = 0, opened = false, j = i;
    for (; j < lines.length; j++) {
      skip.add(j + 1);
      if (j > i && /^\s*#\[/.test(lines[j]) && !opened) continue;
      const code = strip(lines[j]);
      for (const c of code) { if (c === '{') { depth++; opened = true; } else if (c === '}') depth--; }
      if (opened ? depth <= 0 : j > i && /;\s*$/.test(code)) break;
    }
    i = j;
  }
  return skip;
}
