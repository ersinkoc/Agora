// t-5518, after t-6280: the window learns what a machine offers only from the words the hub publishes of its link (ADR-0132,
// `PUBLISHED_CAPABILITIES` in agora-hub's projection.rs). A word the window checks on a machine that the hub never publishes hides its
// feature on every real hub, while the gallery's demo machines, which carry the word themselves, look fine. Start grants (t-6280) and
// agents' own updaters (t-5518) were both missed that way. This reads the hub's list and the protocol's words from the Rust sources.
import { readdirSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { applyEvent, emptyView, machines } from './view';

const read = (path: string) => readFileSync(new URL(`../../../../${path}`, import.meta.url), 'utf8');

// The protocol's capability words, by constant name.
const handshake = new Map([...read('crates/agora-protocol/src/handshake.rs').matchAll(/pub const ([A-Z0-9_]+): &str = "([^"]+)";/g)]
  .map(([, name, word]) => [name, word]));

// The hub's published list: its literal words and the protocol's constants it names, comments left out.
const published = (() => {
  const rs = read('crates/agora-hub/src/projection.rs');
  const start = rs.indexOf('pub const PUBLISHED_CAPABILITIES: &[&str] = &[');
  const body = rs.slice(start, rs.indexOf('];', start)).replace(/\/\/[^\n]*/g, '');
  const words = [...body.matchAll(/"([^"]+)"/g)].map(([, w]) => w);
  for (const [, name] of body.matchAll(/handshake::([A-Z0-9_]+)/g)) {
    const word = handshake.get(name);
    if (!word) throw new Error(`projection.rs names handshake::${name}, which handshake.rs does not define`);
    words.push(word);
  }
  return new Set(words);
})();

// Words the window reads only from the hub's own Welcome (what the hub does), never from a machine's published list.
// ADR-0163 Amendment B: `board.finish.signed.v1`, the hub passes a finish's signature on (an older one drops it).
// ADR-0164 Amendment B: `clipboard.remove.v1`, the hub takes one clipboard item off every device (an older one: this window only).
const FROM_WELCOME = new Set([
  'board.edit.v1', 'board.finish.signed.v1', 'board.recover.notice.v1', 'board.recover.v1', 'clipboard.v1', 'clipboard.remove.v1',
  'hub.auto_takeover.v1',
  'hub.releases.check.v1', 'hub.restart.plain.v1', 'hub.restart.v1', 'node.rename.v1', 'quota.share.v1', 'task.review.set.v1',
  'task.transfer.shared.v1', 'task.transfer.v1', 'team.v1',
  'usage.quota_view.v1', 'team.specialists.v1',
]);
// Words the window checks on a machine that no machine offers yet: the hub publishes them in the step that makes a machine offer them.
// An entry left here once its machines offer the word hides the feature on every real hub, as Give on a machine's own board was
// (t-16003): the step that makes a machine offer a word takes it out.
// ADR-0125 Amendment E (t-17355): `board.review_note.v1`, offered once the words have their place (`TaskReview.return_note`).
const NOT_OFFERED_YET = new Set<string>(['board.review_note.v1']);

// Every protocol or published word quoted in the window's own code (tests and generated code left out).
const wordsInWindow = (() => {
  const known = new Set([...handshake.values(), ...published, ...FROM_WELCOME, ...NOT_OFFERED_YET]);
  const found = new Map<string, string>();
  const walk = (dir: URL) => {
    for (const e of readdirSync(dir, { withFileTypes: true })) {
      if (e.isDirectory()) { if (e.name !== 'gen') walk(new URL(`${e.name}/`, dir)); continue; }
      if (!/\.tsx?$/.test(e.name) || /\.test\.tsx?$/.test(e.name)) continue;
      const text = readFileSync(new URL(e.name, dir), 'utf8');
      for (const [, w = ''] of text.matchAll(/'([a-z_]+(?:\.[a-z0-9_]+)+)'/g)) {
        if (known.has(w) && (!found.has(w) || found.get(w) === 'fixtures.ts')) found.set(w, e.name);
      }
    }
  };
  walk(new URL('../', import.meta.url));
  return found;
})();

describe('the capability words the window reads of a machine', () => {
  it('reads the hub and protocol lists it checks against', () => {
    expect(published.size).toBeGreaterThan(20);
    expect(published.has('task.dispatch')).toBe(true);
    expect(wordsInWindow.size).toBeGreaterThan(20);
  });

  it('are each published by the hub, or read from its Welcome, or offered by no machine yet', () => {
    const unpublished = [...wordsInWindow].filter(([w]) => !published.has(w) && !FROM_WELCOME.has(w) && !NOT_OFFERED_YET.has(w))
      .map(([w, file]) => `${w} (${file})`);
    expect(unpublished).toEqual([]);
  });

  it('are not on the Welcome or not-yet lists once the hub publishes them', () => {
    expect([...FROM_WELCOME, ...NOT_OFFERED_YET].filter((w) => published.has(w))).toEqual([]);
  });

  it('survive the window\'s own reading of a machine that offers every published word', () => {
    const v = emptyView();
    applyEvent(v, 1, { producerId: 'hub', seq: 1, body: 'nodeLink', nodeLink: { nodeId: 'n1', up: true, generation: 1, reason: 1 } } as never);
    // As the hub sends them: sorted (`published_capabilities`).
    const names = [...published].sort();
    applyEvent(v, 2, { producerId: 'hub', seq: 2, body: 'nodeCapabilitiesChanged', nodeCapabilitiesChanged: { nodeId: 'n1', generation: 1, capabilities: { names } } } as never);
    const kept = new Set(machines(v).find((m) => m.id === 'n1')?.capabilities ?? []);
    expect([...wordsInWindow.keys()].filter((w) => published.has(w) && !kept.has(w))).toEqual([]);
  });
});
